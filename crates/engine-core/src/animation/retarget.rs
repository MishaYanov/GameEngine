//! Offline transfer of local clip channels between compatible skin hierarchies.

use super::{
	AnimationAsset, AnimationCharacterIdentity, Clip, LocalTrs, MAX_ANIMATION_NODES,
	MAX_SKIN_JOINTS, Track, TrackValues, global_pose, validate_times,
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const MAX_RETARGET_MAP_BYTES: usize = 64 * 1024;
const MAX_TRACKS: usize = 768;
const MAX_KEYS: usize = 262_144;
const REST_TOLERANCE: f32 = 0.00002;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetMap {
	pub schema_version: u32,
	/// GLB node coordinates and clip index are scoped to these exact revisions.
	pub source_sha256: String,
	pub target_sha256: String,
	pub source_clip: u32,
	pub clip_name: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub clip_id: Option<String>,
	/// Rotation that aligns source mesh coordinates with target mesh coordinates.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub source_to_target_rotation_xyzw: Option<[f32; 4]>,
	pub joints: Vec<RetargetJoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetJoint {
	pub source_node: u32,
	pub target_node: u32,
	/// Explicit source-local to target-local translation scale for a single
	/// animated locomotion joint, normally the root or hips.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub translation_scale: Option<f32>,
}

struct JointTransfer {
	target: u16,
	parent_basis: Quat,
	translation_scale: Option<f32>,
}

impl RetargetMap {
	pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
		if bytes.len() > MAX_RETARGET_MAP_BYTES {
			return Err("Retarget map exceeds 64 KiB".into());
		}
		let map: Self = serde_json::from_slice(bytes)
			.map_err(|error| format!("Invalid retarget map: {error}"))?;
		map.validate()?;
		Ok(map)
	}

	pub fn validate(&self) -> Result<(), String> {
		if self.schema_version != 1 {
			return Err("Unsupported retarget map schema. Use schema version 1.".into());
		}
		let valid_digest = |hash: &str| {
			hash.len() == 64
				&& hash
					.bytes()
					.all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
		};
		if !valid_digest(&self.source_sha256) || !valid_digest(&self.target_sha256) {
			return Err("Retarget map requires lowercase SHA-256 hashes for both rigs".into());
		}
		if self.source_clip >= 32
			|| self.clip_name.trim().is_empty()
			|| self.clip_name.len() > 128
			|| self.clip_name.chars().any(char::is_control)
			|| self
				.clip_id
				.as_deref()
				.is_some_and(|id| !AnimationCharacterIdentity::valid_id(id))
		{
			return Err(
				"Retarget map has an invalid source clip index, output name, or clip ID".into(),
			);
		}
		if let Some(rotation) = self.source_to_target_rotation_xyzw {
			checked_quaternion(rotation, "Mesh alignment")?;
		}
		if !(1..=MAX_SKIN_JOINTS).contains(&self.joints.len()) {
			return Err("Retarget map requires 1–128 joint pairs".into());
		}
		let mut sources = HashSet::new();
		let mut targets = HashSet::new();
		let mut translations = 0;
		for joint in &self.joints {
			if !sources.insert(joint.source_node) || !targets.insert(joint.target_node) {
				return Err(
					"Retarget joint pairs must map each source and target node only once".into(),
				);
			}
			if let Some(scale) = joint.translation_scale {
				if !(0.01..=100.0).contains(&scale) || translations == 1 {
					return Err(
						"Use a translation scale from 0.01 to 100 on at most one joint".into(),
					);
				}
				translations += 1;
			}
		}
		Ok(())
	}
}

/// Preserve target rest offsets and transfer animated rotation deltas in the
/// aligned mesh reference frames. The output indices refer to target rig nodes.
pub fn retarget_clip(
	source: &AnimationAsset,
	target: &AnimationAsset,
	map: &RetargetMap,
) -> Result<Clip, String> {
	map.validate()?;
	if map.source_sha256 != source.source_sha256 || map.target_sha256 != target.source_sha256 {
		return Err("Retarget map does not match both input GLB revisions".into());
	}
	let clip = source
		.clips
		.get(map.source_clip as usize)
		.ok_or("Retarget source clip does not exist")?;
	if clip.tracks.is_empty()
		|| clip.tracks.len() > MAX_TRACKS
		|| !(0.0..=600.0).contains(&clip.duration_seconds)
		|| target.clips.len() >= 32
	{
		return Err("Retarget clip or target clip count exceeds animation limits".into());
	}
	let transfers = transfers(source, target, map)?;
	let mut tracks = Vec::new();
	let mut total_keys = 0usize;
	for track in &clip.tracks {
		validate_times(&track.times, track.values.len())?;
		total_keys += track.times.len();
		if total_keys > MAX_KEYS
			|| track
				.times
				.last()
				.is_some_and(|&time| time > clip.duration_seconds)
		{
			return Err("Retarget source clip exceeds its key or duration budget".into());
		}
		let source_node = source
			.nodes
			.get(usize::from(track.node))
			.ok_or("Retarget track node was missing")?;
		let transfer = transfers.get(&track.node);
		if let Some(converted) = convert_track(track, source_node.rest, target, transfer)
			.map_err(|error| format!("Source node {}: {error}", source_node.source_node))?
		{
			tracks.push(converted);
		}
	}
	let duration_preserved = tracks
		.iter()
		.any(|track| track.times.last() == Some(&clip.duration_seconds));
	if !duration_preserved {
		let last = tracks
			.iter_mut()
			.find(|track| track.times.len() < 4096)
			.ok_or("Retarget produced no channels or cannot preserve the clip duration")?;
		last.times.push(clip.duration_seconds);
		match &mut last.values {
			TrackValues::Rotation(values) => {
				values.push(*values.last().ok_or("Missing last rotation")?)
			}
			TrackValues::Translation(values) => {
				values.push(*values.last().ok_or("Missing last translation")?)
			}
			TrackValues::Scale(_) => {
				return Err("Retarget unexpectedly produced a scale channel".into());
			}
		}
	}
	Ok(Clip {
		source_index: target.clips.len() as u32,
		name: map.clip_name.clone(),
		duration_seconds: clip.duration_seconds,
		tracks,
	})
}

fn transfers(
	source: &AnimationAsset,
	target: &AnimationAsset,
	map: &RetargetMap,
) -> Result<HashMap<u16, JointTransfer>, String> {
	let source_basis = parent_bases(source)?;
	let target_basis = parent_bases(target)?;
	let alignment = map
		.source_to_target_rotation_xyzw
		.map(Quat::from_array)
		.unwrap_or(Quat::IDENTITY)
		.normalize();
	let mut mapped = HashMap::new();
	let mut reverse = HashMap::new();
	for joint in &map.joints {
		let from = skin_node(source, joint.source_node)
			.ok_or_else(|| format!("Source node {} is outside the skin", joint.source_node))?;
		let to = skin_node(target, joint.target_node)
			.ok_or_else(|| format!("Target node {} is outside the skin", joint.target_node))?;
		mapped.insert(
			from,
			JointTransfer {
				target: to,
				parent_basis: (target_basis[usize::from(to)].inverse()
					* alignment * source_basis[usize::from(from)])
				.normalize(),
				translation_scale: joint.translation_scale,
			},
		);
		reverse.insert(to, from);
	}
	for (&from, transfer) in &mapped {
		let source_ancestor =
			nearest_mapped_ancestor(source, from, |index| mapped.contains_key(&index));
		let target_ancestor = nearest_mapped_ancestor(target, transfer.target, |index| {
			reverse.contains_key(&index)
		});
		if source_ancestor != target_ancestor.and_then(|index| reverse.get(&index).copied()) {
			return Err(format!(
				"Mapped target node {} has a different mapped ancestor",
				target.nodes[usize::from(transfer.target)].source_node
			));
		}
	}
	Ok(mapped)
}

fn parent_bases(asset: &AnimationAsset) -> Result<Vec<Quat>, String> {
	if asset.nodes.len() > MAX_ANIMATION_NODES || asset.skin.joints.len() > MAX_SKIN_JOINTS {
		return Err("Retarget rig exceeds animation limits".into());
	}
	let rest = asset.nodes.iter().map(|node| node.rest).collect::<Vec<_>>();
	let world = global_pose(asset, &rest)?;
	let rotation = |index: u16| {
		world
			.get(usize::from(index))
			.map(|matrix| matrix.to_scale_rotation_translation().1.normalize())
			.ok_or("Retarget rig references a missing node")
	};
	let mesh_inverse = rotation(asset.skin.mesh_node)?.inverse();
	asset
		.nodes
		.iter()
		.map(|node| {
			Ok((mesh_inverse
				* node
					.parent
					.map(rotation)
					.transpose()?
					.unwrap_or(Quat::IDENTITY))
			.normalize())
		})
		.collect()
}

fn skin_node(asset: &AnimationAsset, source_node: u32) -> Option<u16> {
	asset.skin.joints.iter().copied().find(|&index| {
		asset
			.nodes
			.get(usize::from(index))
			.is_some_and(|node| node.source_node == source_node)
	})
}

fn nearest_mapped_ancestor(
	asset: &AnimationAsset,
	index: u16,
	mapped: impl Fn(u16) -> bool,
) -> Option<u16> {
	let mut parent = asset.nodes[usize::from(index)].parent;
	while let Some(candidate) = parent {
		if mapped(candidate) {
			return parent;
		}
		parent = asset.nodes[usize::from(candidate)].parent;
	}
	None
}

fn convert_track(
	track: &Track,
	source_rest: LocalTrs,
	target: &AnimationAsset,
	transfer: Option<&JointTransfer>,
) -> Result<Option<Track>, String> {
	let Some(transfer) = transfer else {
		return if track_holds_rest(track, source_rest)? {
			Ok(None)
		} else {
			Err("An animated channel is outside the joint mapping".into())
		};
	};
	let target_rest = target.nodes[usize::from(transfer.target)].rest;
	let values = match &track.values {
		TrackValues::Rotation(values) => {
			let source_inverse =
				checked_quaternion(source_rest.rotation_xyzw, "Source rest rotation")?.inverse();
			let target_rotation =
				checked_quaternion(target_rest.rotation_xyzw, "Target rest rotation")?;
			let basis = transfer.parent_basis;
			let basis_inverse = basis.inverse();
			let values = values
				.iter()
				.map(|&value| {
					let animated = checked_quaternion(value, "Source rotation key")?;
					Ok(
						(basis * (animated * source_inverse) * basis_inverse * target_rotation)
							.normalize()
							.to_array(),
					)
				})
				.collect::<Result<_, String>>()?;
			TrackValues::Rotation(values)
		}
		TrackValues::Translation(values) => {
			let Some(scale) = transfer.translation_scale else {
				return if track_holds_rest(track, source_rest)? {
					Ok(None)
				} else {
					Err(
						"Animated translation requires an explicit scale on its mapped joint"
							.into(),
					)
				};
			};
			let source_start = Vec3::from_array(source_rest.translation);
			let target_start = Vec3::from_array(target_rest.translation);
			let values = values
				.iter()
				.map(|&value| {
					let value = target_start
						+ transfer.parent_basis
							* ((Vec3::from_array(value) - source_start) * scale);
					if !value.is_finite() || value.abs().max_element() > 1.0e6 {
						return Err(
							"Retargeted translation exceeds the animation coordinate limits".into(),
						);
					}
					Ok(value.to_array())
				})
				.collect::<Result<_, String>>()?;
			TrackValues::Translation(values)
		}
		TrackValues::Scale(_) => {
			return if track_holds_rest(track, source_rest)? {
				Ok(None)
			} else {
				Err("Animated scale is unsupported in retargeting".into())
			};
		}
	};
	Ok(Some(Track {
		node: transfer.target,
		interpolation: track.interpolation,
		times: track.times.clone(),
		values,
	}))
}

fn track_holds_rest(track: &Track, rest: LocalTrs) -> Result<bool, String> {
	let vector_holds = |keys: &[[f32; 3]], rest: [f32; 3]| {
		keys.iter().all(|&value| {
			(Vec3::from_array(value) - Vec3::from_array(rest))
				.abs()
				.max_element()
				<= REST_TOLERANCE
		})
	};
	Ok(match &track.values {
		TrackValues::Translation(keys) => vector_holds(keys, rest.translation),
		TrackValues::Scale(keys) => vector_holds(keys, rest.scale),
		TrackValues::Rotation(keys) => {
			let rest = checked_quaternion(rest.rotation_xyzw, "Rest rotation")?;
			for &key in keys {
				let mut value = checked_quaternion(key, "Source rotation key")?;
				if rest.dot(value) < 0.0 {
					value = -value;
				}
				if (rest - value).length_squared() > REST_TOLERANCE * REST_TOLERANCE {
					return Ok(false);
				}
			}
			true
		}
	})
}

fn checked_quaternion(value: [f32; 4], label: &str) -> Result<Quat, String> {
	let quat = Quat::from_array(value);
	if !quat.is_finite() || (quat.length_squared() - 1.0).abs() > 1.0e-3 {
		return Err(format!("{label} requires a finite unit XYZW quaternion"));
	}
	Ok(quat.normalize())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::animation::{Interpolation, RigNode, Skin, sample_local};

	fn rig(
		digest: &str,
		root_index: u32,
		child_index: u32,
		rotation: Quat,
		length: f32,
	) -> AnimationAsset {
		let rest = |rotation: Quat, translation: [f32; 3]| LocalTrs {
			rotation_xyzw: rotation.to_array(),
			translation,
			scale: [1.; 3],
		};
		AnimationAsset {
			source_sha256: digest.repeat(64),
			source_scene: 0,
			character: None,
			// Mesh and skeleton need not share a common root. The test compares
			// motion in the identity mesh basis while moving both parent joints.
			nodes: vec![
				RigNode {
					source_node: 0,
					name: None,
					parent: None,
					rest: rest(Quat::IDENTITY, [0.; 3]),
				},
				RigNode {
					source_node: root_index,
					name: None,
					parent: None,
					rest: rest(rotation, [0.; 3]),
				},
				RigNode {
					source_node: child_index,
					name: None,
					parent: Some(1),
					rest: rest(Quat::from_rotation_z(length), [0., length, 0.]),
				},
			],
			skin: Skin {
				mesh_node: 0,
				source_mesh_node: 0,
				source_skin: 0,
				mesh_index: 0,
				joints: vec![1, 2],
				inverse_bind: Vec::new(),
			},
			clips: Vec::new(),
			primitives: Vec::new(),
			envelopes: Vec::new(),
			images: Vec::new(),
		}
	}

	#[test]
	fn animated_parent_and_child_preserve_mesh_space_rotation_deltas() {
		let mut source = rig("a", 5, 7, Quat::from_rotation_x(0.5), 0.7);
		let mut target = rig("b", 10, 11, Quat::from_rotation_y(0.8), 1.3);
		let source_rest = source
			.nodes
			.iter()
			.map(|node| node.rest)
			.collect::<Vec<_>>();
		let target_rest = target
			.nodes
			.iter()
			.map(|node| node.rest)
			.collect::<Vec<_>>();
		let channels = [Quat::from_rotation_y(-0.7), Quat::from_rotation_x(0.9)];
		source.clips.push(Clip {
			source_index: 0,
			name: "Source pair".into(),
			duration_seconds: 1.,
			tracks: channels
				.iter()
				.enumerate()
				.map(|(index, &delta)| {
					let node = index + 1;
					let rest = source_rest[node].rotation_xyzw;
					Track {
						node: node as u16,
						interpolation: Interpolation::Linear,
						times: vec![0., 1.],
						values: TrackValues::Rotation(vec![
							rest,
							(delta * Quat::from_array(rest)).to_array(),
						]),
					}
				})
				.collect(),
		});
		let map = RetargetMap {
			schema_version: 1,
			source_sha256: source.source_sha256.clone(),
			target_sha256: target.source_sha256.clone(),
			source_clip: 0,
			clip_name: "Mapped pair".into(),
			clip_id: None,
			source_to_target_rotation_xyzw: None,
			joints: vec![
				RetargetJoint {
					source_node: 5,
					target_node: 10,
					translation_scale: None,
				},
				RetargetJoint {
					source_node: 7,
					target_node: 11,
					translation_scale: None,
				},
			],
		};
		target
			.clips
			.push(retarget_clip(&source, &target, &map).unwrap());
		let source_rest_global = global_pose(&source, &source_rest).unwrap();
		let target_rest_global = global_pose(&target, &target_rest).unwrap();
		for time in [0.0, 0.3, 0.7, 1.0] {
			let from = global_pose(&source, &sample_local(&source, 0, time).unwrap()).unwrap();
			let local = sample_local(&target, 0, time).unwrap();
			assert_eq!(local[2].translation, [0., 1.3, 0.]);
			let to = global_pose(&target, &local).unwrap();
			for node in [1, 2] {
				let delta = |matrix: glam::Mat4, rest: glam::Mat4| {
					matrix.to_scale_rotation_translation().1
						* rest.to_scale_rotation_translation().1.inverse()
				};
				let expected = delta(from[node], source_rest_global[node]);
				let actual = delta(to[node], target_rest_global[node]);
				assert!(
					expected.dot(actual).abs() > 0.99999,
					"node {node} at {time}"
				);
			}
		}
		target.nodes[2].parent = None;
		assert!(
			retarget_clip(&source, &target, &map)
				.unwrap_err()
				.contains("different mapped ancestor")
		);
	}
}
