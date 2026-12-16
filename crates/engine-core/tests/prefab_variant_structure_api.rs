use engine_core::{
	EntityKey,
	asset_catalog::AssetId,
	components::{ComponentData, ComponentId, ComponentRecord, LightSettings, NO_MESH_PATH},
	editor::PrefabData,
	linked_prefab::{
		LinkedPrefabOverrideTarget, LinkedPrefabProperty, LinkedPrefabValue, PrefabDocument,
		PrefabVariant, VariantRecoveryTarget,
	},
	scene_data::{EntityData, LightKind},
};

fn key(value: &str) -> EntityKey {
	EntityKey::new(value).unwrap()
}

fn object(id: &str, parent: Option<&str>) -> EntityData {
	EntityData::new(key(id), id, NO_MESH_PATH)
		.with_renderable(false)
		.with_parent(parent.map(key))
}

fn base(entities: Vec<EntityData>) -> PrefabData {
	PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		entities,
		gameplay: None,
		reference_slots: Default::default(),
		composition: Default::default(),
	}
}

fn light(id: &str, intensity: f32) -> ComponentRecord {
	ComponentRecord {
		id: ComponentId::new(id).unwrap(),
		schema_version: 1,
		enabled: true,
		data: ComponentData::Light {
			settings: LightSettings {
				kind: LightKind::Point,
				color: [1.0; 3],
				intensity,
				range: 10.0,
				spot: None,
			},
		},
	}
}

#[test]
fn document_kind_uses_exclusive_fields_and_rejects_old_or_ambiguous_shapes() {
	let prefab = base(vec![object("root", None)]);
	let variant = PrefabVariant::new(AssetId::generate());
	let source = prefab.to_json().unwrap();
	let derived = variant.to_json().unwrap();
	assert!(matches!(
		PrefabDocument::from_json(&source).unwrap(),
		PrefabDocument::Prefab(data) if data == prefab
	));
	assert!(matches!(
		PrefabDocument::from_json(&derived).unwrap(),
		PrefabDocument::Variant(data) if data == variant
	));

	for (document, field) in [(&source, "entities"), (&derived, "base_asset_id")] {
		let values: serde_json::Value = serde_json::from_str(document).unwrap();
		let extra = &values[field];
		let duplicate = document.replacen('{', &format!(r#"{{"{field}":{extra},"#), 1);
		assert!(PrefabDocument::is_candidate_json(&duplicate));
		assert!(PrefabDocument::from_json(&duplicate).is_err());
	}

	for document in [source, derived] {
		let mut fields: serde_json::Value = serde_json::from_str(&document).unwrap();
		assert_eq!(fields["schema_version"], 1);
		for version in [0, 2, 3, 4, 5, 6] {
			fields["schema_version"] = version.into();
			assert!(PrefabDocument::from_json(&fields.to_string()).is_err());
		}
	}
	let mut mixed = serde_json::to_value(&variant).unwrap();
	mixed["entities"] = serde_json::to_value(&prefab.entities).unwrap();
	assert!(PrefabDocument::from_json(&mixed.to_string()).is_err());
	assert!(PrefabDocument::from_json(r#"{"schema_version":1}"#).is_err());
	let mut flat = serde_json::to_value(&prefab).unwrap();
	flat["entities"][0]
		.as_object_mut()
		.unwrap()
		.remove("components");
	flat["entities"][0]["model_path"] = "robot.glb".into();
	assert!(PrefabDocument::from_json(&flat.to_string()).is_err());
}

#[test]
fn removed_inherited_component_requires_recovery_while_local_additions_still_inherit() {
	let original_light = light("lamp", 1.0);
	let mut root = object("root", None);
	root.put_component(original_light.clone(), false).unwrap();
	let original = base(vec![root]);
	let mut variant = PrefabVariant::new(AssetId::generate());
	variant
		.put_component_over_base(&original, key("root"), light("lamp", 3.0))
		.unwrap();
	let saved = variant.to_json().unwrap();
	let mut variant = PrefabVariant::from_json(&saved).unwrap();
	assert!(variant.structure.components[0].target_was_inherited);
	let updated = base(vec![object("root", None)]);
	let (_, conflict) = variant.review_recovery(&updated).unwrap();
	let conflict = conflict.unwrap();
	assert_eq!(
		conflict.target,
		VariantRecoveryTarget::Component {
			source_entity: key("root"),
			component_id: original_light.id
		}
	);
	assert!(conflict.reason.contains("removed or replaced"));
	assert!(conflict.choices.is_empty());
	assert!(variant.apply(&updated).is_err());
	variant
		.resolve_conflict(&updated, &conflict.target, None)
		.unwrap();
	assert_eq!(variant.apply(&updated).unwrap(), updated);

	variant
		.put_component(key("root"), light("local", 2.0))
		.unwrap();
	let saved = variant.to_json().unwrap();
	assert!(!saved.contains("target_was_inherited"));
	let reopened = PrefabVariant::from_json(&saved).unwrap();
	assert_eq!(
		reopened.apply(&updated).unwrap().entities[0]
			.light
			.as_ref()
			.unwrap()
			.id
			.as_str(),
		"local"
	);
}

#[test]
fn variant_children_are_sparse_editable_and_inherit_through_a_chain() {
	let mut original = base(vec![
		object("root", None),
		object("base-child", Some("root")),
	]);
	let mut middle = PrefabVariant::new(AssetId::generate());
	let empty_variant = middle.to_json().unwrap();
	assert!(!empty_variant.contains("structure"));
	assert!(
		PrefabVariant::from_json(&empty_variant)
			.unwrap()
			.structure
			.is_empty()
	);
	middle
		.add_child(object("local", Some("base-child")))
		.unwrap();
	middle
		.add_child(object("local-child", Some("local")))
		.unwrap();
	middle
		.set_override(
			LinkedPrefabOverrideTarget {
				source_entity: key("local"),
				property: LinkedPrefabProperty::Name,
			},
			LinkedPrefabValue::Name("Local group".into()),
		)
		.unwrap();
	middle
		.set_override(
			LinkedPrefabOverrideTarget {
				source_entity: key("local"),
				property: LinkedPrefabProperty::TransformPosition,
			},
			LinkedPrefabValue::Vector([2.0, 3.0, 4.0]),
		)
		.unwrap();
	middle
		.put_component(key("local-child"), light("lamp", 1.0))
		.unwrap();
	let saved = middle.to_json().unwrap();
	assert!(saved.contains("\"schema_version\": 1"));
	let middle = PrefabVariant::from_json(&saved).unwrap();
	assert_eq!(middle.to_json().unwrap(), saved);
	original
		.entities
		.push(object("new-base-child", Some("root")));
	let inherited = middle.apply(&original).unwrap();
	assert_eq!(inherited.entities.len(), 5);
	let local = inherited
		.entities
		.iter()
		.find(|entity| entity.key == key("local"))
		.unwrap();
	assert_eq!(local.name, "Local group");
	assert_eq!(local.transform.position, [2.0, 3.0, 4.0]);
	assert_eq!(local.parent, Some(key("base-child")));

	let mut leaf = PrefabVariant::new(AssetId::generate());
	leaf.remove_subtree(&inherited, &key("base-child")).unwrap();
	let masked = leaf.apply(&inherited).unwrap();
	assert_eq!(
		masked
			.entities
			.iter()
			.map(|entity| entity.key.as_str())
			.collect::<Vec<_>>(),
		["root", "new-base-child"]
	);
	assert!(leaf.restore_subtree(&key("base-child")));
	assert_eq!(leaf.apply(&inherited).unwrap(), inherited);
	assert!(leaf.remove_subtree(&inherited, &key("root")).is_err());

	let mut middle = middle;
	middle
		.remove_subtree(&original, &key("base-child"))
		.unwrap();
	assert_eq!(middle.apply(&original).unwrap().entities.len(), 2);
	assert!(middle.restore_subtree(&key("base-child")));
	assert_eq!(middle.apply(&original).unwrap(), inherited);
	middle.remove_subtree(&original, &key("local")).unwrap();
	assert_eq!(middle.apply(&original).unwrap(), original);
	assert!(middle.overrides.is_empty());
	assert!(middle.structure.is_empty());
}

#[test]
fn structural_components_keep_exact_ids_and_revert_a_legacy_property_override() {
	let mut root = object("root", None);
	let inherited = light("inherited-lamp", 1.0);
	root.put_component(inherited.clone(), false).unwrap();
	let original = base(vec![root]);
	let mut variant = PrefabVariant::new(AssetId::generate());
	let legacy = light("inherited-lamp", 2.0);
	variant
		.set_override(
			LinkedPrefabOverrideTarget {
				source_entity: key("root"),
				property: LinkedPrefabProperty::Light,
			},
			LinkedPrefabValue::Component(Some(legacy.clone())),
		)
		.unwrap();
	let local = light("inherited-lamp", 3.0);
	variant.put_component(key("root"), local.clone()).unwrap();
	assert_eq!(
		variant.apply(&original).unwrap().entities[0].component_records(),
		[local]
	);
	assert!(variant.revert_component(&key("root"), &inherited.id));
	assert_eq!(
		variant.apply(&original).unwrap().entities[0].component_records(),
		[legacy.clone()]
	);
	assert!(
		variant
			.remove_component(
				&original,
				&key("root"),
				&ComponentId::new("transform").unwrap()
			)
			.is_err()
	);
	variant
		.remove_component(&original, &key("root"), &inherited.id)
		.unwrap();
	assert!(
		variant.apply(&original).unwrap().entities[0]
			.component_records()
			.is_empty()
	);
	let replacement = light("local-lamp", 4.0);
	variant
		.put_component(key("root"), replacement.clone())
		.unwrap();
	assert_eq!(
		variant.apply(&original).unwrap().entities[0].component_records(),
		[replacement.clone()]
	);
	let mut conflicting = variant.clone();
	assert!(conflicting.revert_component(&key("root"), &inherited.id));
	assert!(
		conflicting
			.apply(&original)
			.unwrap_err()
			.contains("one attachment")
	);
	variant
		.remove_component(&original, &key("root"), &replacement.id)
		.unwrap();
	assert_eq!(variant.structure.components.len(), 1);
	assert!(variant.revert_component(&key("root"), &inherited.id));
	assert_eq!(
		variant.apply(&original).unwrap().entities[0].component_records(),
		[legacy]
	);
	assert_eq!(original.entities[0].component_records(), [inherited]);
}

#[test]
fn invalid_added_identity_or_hierarchy_fails_without_retargeting_base_objects() {
	let original = base(vec![object("root", None), object("child", Some("root"))]);
	let mut conflict = PrefabVariant::new(AssetId::generate());
	conflict.add_child(object("child", Some("root"))).unwrap();
	assert!(
		conflict
			.apply(&original)
			.unwrap_err()
			.contains("conflicts with an inherited object")
	);
	let mut missing = PrefabVariant::new(AssetId::generate());
	missing.add_child(object("local", Some("missing"))).unwrap();
	assert!(
		missing
			.apply(&original)
			.unwrap_err()
			.contains("missing parent")
	);
	let mut cycle = PrefabVariant::new(AssetId::generate());
	cycle.add_child(object("local-a", Some("local-b"))).unwrap();
	cycle.add_child(object("local-b", Some("local-a"))).unwrap();
	assert!(cycle.apply(&original).is_err());
	assert_eq!(original.entities[1].parent, Some(key("root")));
}
