//! Bake a bounded copy of the bucket's PNG into the self-contained trail GLB.
//! Preserve its editable trail recipe and the metre-based UV coordinates.
use super::*;
use runtime::editor::trail::{read_trail_recipe, MAX_TRAIL_BYTES};

pub(super) fn texture(
	root: &Path,
	assets: &WorldAssets,
	id: &AssetId,
	name: &str,
) -> Result<Vec<u8>, String> {
	let bytes = if let Some(name) = name.strip_prefix("starter:") {
		starter::layer(name)?
	} else {
		let a = assets.catalog().by_id(id).ok_or("Missing path material")?;
		bridge::terrain_asset::read_layer_revision(root, a)?.0
	};
	let source = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
		.map_err(|e| e.to_string())?;
	if source.width() <= 192 && source.height() <= 192 {
		return Ok(bytes);
	}
	let mut png = std::io::Cursor::new(Vec::new());
	source
		.thumbnail(192, 192)
		.write_to(&mut png, image::ImageFormat::Png)
		.map_err(|e| e.to_string())?;
	Ok(png.into_inner())
}

pub(super) fn bake(glb: &[u8], png: &[u8]) -> Result<Vec<u8>, String> {
	read_trail_recipe(glb)?;
	let offset = 20 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
	let mut doc: Value = serde_json::from_slice(&glb[20..offset]).map_err(|e| e.to_string())?;
	let mut bin = glb
		.get(offset + 8..)
		.ok_or("Missing trail vertices")?
		.to_vec();
	let views = doc["bufferViews"]
		.as_array_mut()
		.ok_or("Missing trail buffer")?;
	let index = views.len();
	views.push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":png.len()}));
	bin.extend(png);
	doc["buffers"][0]["byteLength"] = json!(bin.len());
	doc["images"] = json!([{"bufferView":index,"mimeType":"image/png"}]);
	doc["textures"] = json!([{"source":0}]);
	doc["materials"][0]["pbrMetallicRoughness"] =
		json!({"baseColorTexture":{"index":0},"roughnessFactor":0.94,"metallicFactor":0.0});
	let mut header = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
	header.resize(header.len().next_multiple_of(4), b' ');
	bin.resize(bin.len().next_multiple_of(4), 0);
	let len = 28 + header.len() + bin.len();
	if len > MAX_TRAIL_BYTES {
		return Err("Split this path into shorter segments to fit its texture".into());
	}
	let mut bytes = b"glTF".to_vec();
	for value in [2, len as u32, header.len() as u32, 0x4e4f534a] {
		bytes.extend_from_slice(&value.to_le_bytes());
	}
	bytes.extend(header);
	bytes.extend_from_slice(&(bin.len() as u32).to_le_bytes());
	bytes.extend_from_slice(b"BIN\0");
	bytes.extend(bin);
	Ok(bytes)
}
