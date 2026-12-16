use std::path::Path;

use bridge::material_asset::validate_replacement;
use engine_core::{
	EntityKey,
	asset_catalog::{AssetCatalog, AssetId},
	material::definition::{MaterialBinding, MaterialDefinition, MaterialValue},
	scene_data::{EntityData, MaterialOverrideData},
};

#[test]
fn distinct_bound_program_limit_is_checked_before_publication_per_document() {
	let id = AssetId::generate();
	let make = |i: usize| {
		EntityData::new(EntityKey::new(format!("object{i}")).unwrap(), "Plate", "plate.glb")
			.with_material(Some(MaterialOverrideData {
				base_color_factor: [1.; 4],
				binding: Some(MaterialBinding {
					asset_id: id.clone(),
					overrides: [("gain".into(), MaterialValue::Float(i as f32))].into(),
				}),
				pbr: None,
				saturation: None,
				source_graph: None,
			}))
	};
	let mut entities: Vec<_> = (0..9).map(make).collect();
	let proposed = MaterialDefinition::from_json(r#"{"schema_version":1,
		"parameters":{"gain":{"type":"float","value":0.1}},
		"effect":{"version":1,"expressions":[{"op":"base"},{"op":"parameter","name":"gain"},
			{"op":"multiply","a":0,"b":1}],"emission":2}}"#).unwrap();
	let catalog = AssetCatalog::default();
	let validate = |owners: &[EntityData]| {
		validate_replacement(Path::new("."), &catalog, owners, &id, &proposed)
	};
	validate(&entities[..8]).unwrap();
	validate(&entities[8..]).unwrap();
	assert!(validate(&entities).unwrap_err().contains("eight distinct"));
	entities[8].material = entities[0].material.clone();
	validate(&entities).unwrap();
	assert!(catalog.assets.is_empty());
}
