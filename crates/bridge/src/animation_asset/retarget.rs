//! Add a retargeted clip to a copy of a validated target GLB, retaining its skin.

use super::decode;
use engine_core::animation::{
	Interpolation, MAX_ANIMATION_BYTES, RetargetMap, TrackValues, retarget_clip,
};
use gltf::binary::Glb;
use serde_json::{Value, json};
use std::borrow::Cow;

const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;

/// Return a new GLB only after the existing native animation decoder accepts it.
pub fn retarget_glb(source: &[u8], target: &[u8], map: &RetargetMap) -> Result<Vec<u8>, String> {
	let source_asset = decode(source).map_err(|error| format!("Source GLB: {error}"))?;
	let target_asset = decode(target).map_err(|error| format!("Target GLB: {error}"))?;
	let clip = retarget_clip(&source_asset, &target_asset, map)?;
	let clip_id = match (&target_asset.character, &map.clip_id) {
		(Some(character), Some(id)) if !character.clips.contains(id) => Some(id),
		(Some(_), _) => {
			return Err("Retargeting into a Character GLB requires a new unique clip_id".into());
		}
		(None, Some(_)) => {
			return Err(
				"Use clip_id only when the target GLB has stable Character identities".into(),
			);
		}
		(None, None) => None,
	};
	let target = Glb::from_slice(target).map_err(|error| error.to_string())?;
	let mut document: Value =
		serde_json::from_slice(&target.json).map_err(|error| error.to_string())?;
	let mut binary = target
		.bin
		.ok_or("Target GLB has no BIN chunk")?
		.into_owned();
	let mut channels = Vec::with_capacity(clip.tracks.len());
	let mut samplers = Vec::with_capacity(clip.tracks.len());
	for (index, track) in clip.tracks.iter().enumerate() {
		let node = target_asset.nodes[usize::from(track.node)].source_node;
		if document["nodes"][node as usize].get("matrix").is_some() {
			return Err(format!(
				"Target node {node} uses an authored matrix. Convert it to local TRS before retargeting."
			));
		}
		let count = track.times.len();
		let range = [track.times[0], track.times[count - 1]];
		let input = write_accessor(
			&mut document,
			&mut binary,
			count,
			"SCALAR",
			range.into_iter(),
			track.times.iter().copied(),
		)?;
		let (path, output) = match &track.values {
			TrackValues::Translation(values) => (
				"translation",
				write_accessor(
					&mut document,
					&mut binary,
					count,
					"VEC3",
					std::iter::empty(),
					values.iter().flatten().copied(),
				)?,
			),
			TrackValues::Rotation(values) => (
				"rotation",
				write_accessor(
					&mut document,
					&mut binary,
					count,
					"VEC4",
					std::iter::empty(),
					values.iter().flatten().copied(),
				)?,
			),
			TrackValues::Scale(_) => {
				return Err("Retarget unexpectedly produced a scale channel".into());
			}
		};
		channels.push(json!({"sampler": index, "target": {"node": node, "path": path}}));
		let interpolation = match track.interpolation {
			Interpolation::Step => "STEP",
			Interpolation::Linear => "LINEAR",
		};
		samplers.push(json!({"input":input,"output":output,"interpolation":interpolation}));
	}
	let mut animation = json!({"name":clip.name,"channels":channels,"samplers":samplers});
	if let Some(id) = clip_id {
		animation["extras"] = json!({"game_engine_clip_id":id});
	}
	append(&mut document, "animations", animation)?;
	document["buffers"][0]["byteLength"] = json!(binary.len());
	let json = serde_json::to_vec(&document).map_err(|error| error.to_string())?;
	if json.len() > MAX_JSON_BYTES
		|| binary.len().saturating_add(json.len()).saturating_add(32) > MAX_ANIMATION_BYTES
	{
		return Err("Retargeted GLB exceeds the animation size budget".into());
	}
	let bytes = Glb {
		header: target.header,
		json: Cow::Owned(json),
		bin: Some(Cow::Owned(binary)),
	}
	.to_vec()
	.map_err(|error| error.to_string())?;
	decode(&bytes)
		.map_err(|error| format!("Retargeted GLB failed normal animation validation: {error}"))?;
	Ok(bytes)
}

fn write_accessor(
	document: &mut Value,
	binary: &mut Vec<u8>,
	count: usize,
	dimensions: &str,
	range: impl Iterator<Item = f32>,
	values: impl Iterator<Item = f32>,
) -> Result<usize, String> {
	binary.resize(binary.len().next_multiple_of(4), 0);
	let offset = binary.len();
	for value in values {
		if binary.len() > MAX_ANIMATION_BYTES - 4 {
			return Err("Retargeted GLB exceeds the animation size budget".into());
		}
		binary.extend_from_slice(&value.to_le_bytes());
	}
	let view = append(
		document,
		"bufferViews",
		json!({"buffer":0,"byteOffset":offset,"byteLength":binary.len()-offset}),
	)?;
	let mut accessor =
		json!({"bufferView":view,"componentType":5126,"count":count,"type":dimensions});
	let mut range = range;
	if let (Some(min), Some(max)) = (range.next(), range.next()) {
		accessor["min"] = json!([min]);
		accessor["max"] = json!([max]);
	}
	append(document, "accessors", accessor)
}

fn append(document: &mut Value, key: &str, value: Value) -> Result<usize, String> {
	let array = document
		.get_mut(key)
		.and_then(Value::as_array_mut)
		.ok_or_else(|| format!("Target GLB is missing {key}"))?;
	let index = array.len();
	array.push(value);
	Ok(index)
}
