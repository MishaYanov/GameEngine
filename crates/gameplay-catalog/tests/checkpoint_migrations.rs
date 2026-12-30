use engine_core::project::ProjectData;
use gameplay_catalog::project_gameplay::{Checkpoint, save_slot};
use serde_json::{Value, json};

fn project() -> ProjectData {
	ProjectData::from_json(
		&json!({
			"schema_version": 1, "name": "Beacon",
			"scenes": [{"id":"yard","asset_path":"scenes/yard.json"}],
			"startup_scene_id": "yard", "gameplay_module": "project",
			"gameplay_settings": {
				"save_id": "route", "save_version": 3,
				"objects": ["actor", "spawn"],
				"entrances": [{"scene":"yard","name":"west","actor":"actor","marker":"spawn"}],
				"runtime": ["clock"],
				"variables": {
					"bag":{"kind":"items","persistent":true},
					"location":{"kind":"position","persistent":true},
					"temporary":{"kind":"flag"}
				},
				"save_migrations": [{
					"from_version":1,
					"rename_values":{"score":"coins"},
					"rename_variables":{"inventory":"bag"}
				}]
			}
		})
		.to_string(),
	)
	.unwrap()
}

fn old_save() -> Value {
	json!({
		"version":1, "scene":"yard", "arrival":{"scene":"yard","name":"west"},
		"values":{"score":41,"level":7},
		"variables":{"inventory":{"items":[3,4]},"location":{"position":[1.0,2.0,3.0]}}
	})
}

fn load(project: &ProjectData, save: &Value) -> Result<Checkpoint, String> {
	Checkpoint::decode_for_project(&serde_json::to_vec(save).unwrap(), project)
}

#[test]
fn only_declared_upgrades_rename_fields_and_preserve_scene_entrance_and_untouched_keys() {
	let project = project();
	let old = old_save();
	assert!(Checkpoint::decode(&serde_json::to_vec(&old).unwrap(), 3).is_err());
	let save = load(&project, &old).unwrap();
	let current: Value = serde_json::from_slice(&save.encode().unwrap()).unwrap();
	assert_eq!(current["version"], 3);
	assert_eq!(current["arrival"], old["arrival"]);
	assert_eq!(current["values"], json!({"coins":41,"level":7}));
	assert_eq!(
		current["variables"],
		json!({"bag":{"items":[3,4]},"location":{"position":[1.0,2.0,3.0]}})
	);
	assert_eq!(load(&project, &current).unwrap(), save);
	assert!(save.into_progress().runtime().is_empty());
	let legacy = json!({"scene":"yard","version":1,"values":{"score":1}});
	let progress = load(&project, &legacy).unwrap().into_progress();
	assert_eq!(progress.values()["coins"], 1);
	assert!(progress.variables().is_empty());
}

#[test]
fn invalid_renames_are_rejected_at_configuration_time() {
	let mut p = project();
	for rules in [
		json!([{"from_version":1}]),
		json!([{"from_version":0,"rename_values":{"score":"coins"}}]),
		json!([{"from_version":3,"rename_values":{"score":"coins"}}]),
		json!([{"from_version":4,"rename_values":{"score":"coins"}}]),
		json!([{"from_version":1,"rename_values":{"score":"coins"}},{"from_version":1,"rename_values":{"x":"y"}}]),
		json!([{"from_version":1,"rename_values":{"score":"coins","points":"coins"}}]),
		json!([{"from_version":1,"rename_values":{"score":"coins","coins":"balance"}}]),
		json!([{"from_version":1,"rename_values":{"score":"clock"}}]),
		json!([{"from_version":1,"rename_values":{"score":"bag"}}]),
		json!([{"from_version":1,"rename_variables":{"inventory":"temporary"}}]),
		json!([{"from_version":1,"rename_variables":{"inventory":"undeclared"}}]),
		json!([{"from_version":1,"rename_values":{"score":"bad id"}}]),
	] {
		p.gameplay_settings.as_mut().unwrap()["save_migrations"] = rules.clone();
		assert!(save_slot(&p).is_err(), "{rules}");
	}
}

#[test]
fn rejects_unknown_versions_conflicts_type_changes_and_repeated_keys() {
	let p = project();
	for version in [0, 2, 4] {
		let mut save = old_save();
		save["version"] = json!(version);
		assert!(load(&p, &save).is_err());
	}
	for (pointer, value) in [
		("/values", json!({"score":2,"coins":3})),
		(
			"/variables",
			json!({"inventory":{"items":[]},"bag":{"items":[9]}}),
		),
		("/variables/inventory", json!({"text":"lost"})),
		("/values", json!({"clock":7})),
		("/arrival/name", json!("east")),
		("/scene", json!("missing")),
	] {
		let mut save = old_save();
		*save.pointer_mut(pointer).unwrap() = value;
		assert!(load(&p, &save).is_err(), "{save}");
	}
	assert!(
		Checkpoint::decode_for_project(
			br#"{"scene":"yard","version":1,"values":{"score":5,"score":1}}"#,
			&p
		)
		.is_err()
	);
}

#[test]
fn upgraded_data_must_still_fit_the_slot() {
	let mut p = project();
	let settings = p.gameplay_settings.as_mut().unwrap();
	let mut save = json!({"scene":"yard","version":1,"values":{},"variables":{}});
	let mut rules = json!({});
	for index in 0..128 {
		let key = format!("k{index}");
		save["values"][&key] = json!(index);
		rules[&key] = json!(format!("{index:064}"));
	}
	settings["save_migrations"] = json!([{"from_version":1,"rename_values":rules}]);
	for index in 0..12 {
		let id = format!("bag{index}");
		settings["variables"][&id] = json!({"kind":"items","persistent":true});
		save["variables"][&id] = json!({"items":vec![i32::MAX;64]});
	}
	assert!(serde_json::to_vec(&save).unwrap().len() < 16384);
	assert!(
		load(&p, &save)
			.unwrap_err()
			.contains("Migrated gameplay save exceeds")
	);
}
