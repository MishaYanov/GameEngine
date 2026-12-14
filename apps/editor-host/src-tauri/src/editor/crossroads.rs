//! Build an ordinary editable project in a sibling directory. Publish only after
//! the original builder reviews, the module and the authored scene all load.
#[path = "crossroads/actors.rs"]
mod actors;
#[path = "crossroads/route.rs"]
mod route;
pub(super) use route::check_route;

use super::{game_builder::BuilderRequest, world_builder, EditorWorkspace};
use crate::project_location::ProjectLocation;
use gameplay_catalog::expedition::{self, Settings};
use runtime::{
	assets::project_assets::{prepare_primitive, PreparedPrimitive},
	editor::game_builder::GameBuilderDraft,
	input::GameInputBinding,
	Key, PrimitiveKind,
};
use serde_json::{json, Value};
use std::{
	fs,
	path::{Path, PathBuf},
	time::{Duration, Instant},
};

const GAME: &str = "# Crossroads
## Vision
Get the last caravan home before the trail vanishes in the rain.
## Core loop
- [x] Start in the village [[task:spawn]] [[setup:player]] [[setup:camera]] [[setup:spawn]] | Stand at the crossroads with a clear view of the keeper.
- [ ] Test the controls [[task:walk]] [[after:spawn]] [[check:movement]] [[check:jump]] | Walk north and jump.
- [ ] Ask for directions [[task:meet]] [[after:walk]] [[binding:keeper]] | Speak to Mira with E.
- [ ] Recover the supplies [[task:pack]] [[after:meet]] [[binding:timber]] [[binding:oil]] | Open the pack with I to see the timber and oil.
- [ ] Relight the beacon [[task:signal]] [[after:pack]] [[binding:beacon]] [[check:expedition]] | The caravan comes home.
## Optional route
Visit the ranger in the west cottage. Gather herbs by the trail and use H to heal. Rest at camp before continuing. In the exported game use F5 to save and F9 to resume.";

const STORY: &str = "# The last light
## Setting
A river cuts off the southern road. The forest trail is the last way into the valley. Caravans follow the glow above the trees.
## Characters
Mira tends the light. A ranger in the western cottage knows the woods.
- [ ] Follow the keeper's directions [[task:directions]] [[binding:keeper]] | Learn why the caravan is late.
- [ ] Visit the ranger [[task:ranger]] [[after:directions]] [[binding:ranger]] | Find shelter in the village.
- [ ] Guide the travellers home [[task:ending]] [[after:directions]] [[check:expedition]] | The beacon shines again.";

fn open(root: &Path) -> Result<EditorWorkspace, String> {
	let location =
		ProjectLocation::from_manifest(&root.join("project.json")).map_err(|e| e.to_string())?;
	EditorWorkspace::open_project_with_notifier(location, || {})
}

fn request(w: &EditorWorkspace, action: &str, data: Value) -> BuilderRequest {
	BuilderRequest {
		expected_generation: w.generation,
		expected_revision: w.backend.session().revision(),
		action: action.into(),
		data,
	}
}

fn generate(w: &mut EditorWorkspace) -> Result<(), String> {
	let world = json!({"recipe":world_builder::crossroads()});
	let job = w.world_builder(request(w, "preview", world.clone()))?;
	let start = Instant::now();
	loop {
		let value = w.world_builder(request(w, "poll", job.clone()))?;
		match value["state"].as_str() {
			Some("ready") if value["blocked"] == json!([]) => {
				w.world_builder(request(w, "apply", value))?;
				break;
			}
			Some("pending") if start.elapsed() < Duration::from_secs(45) => {
				std::thread::sleep(Duration::from_millis(15))
			}
			Some("pending") => return Err("Crossroads world preview timed out.".into()),
			_ => {
				return Err(format!(
					"Cannot generate Crossroads. {} {}",
					value["error"], value["blocked"]
				))
			}
		}
	}
	w.world_library_action("save_world", world)?;
	let mut draft = GameBuilderDraft::for_profile("survival")?;
	draft
		.steps
		.retain(|s| !matches!(s.as_str(), "supplies" | "map"));
	draft.walk_speed = 4.;
	let review = w.game_builder(request(w, "preview", json!({"draft":draft})))?;
	w.game_builder(request(
		w,
		"apply",
		json!({"draft":draft,"preview_hash":review["preview_hash"]}),
	))?;
	w.save_all(w.backend.session().revision())?;
	Ok(())
}

fn configure(root: &Path) -> Result<(), String> {
	let mut w = open(root)?;
	generate(&mut w)?;
	let mut scene = (*w.backend.session().authored_document()).clone();
	let mut project = w.backend.session().project().clone();
	let cube = match prepare_primitive(
		&w.asset_root,
		PrimitiveKind::Cube,
		include_bytes!("../../assets/primitives/cube.glb"),
	)? {
		PreparedPrimitive::Existing(asset) => asset.id,
		PreparedPrimitive::New(change) => change.publish_new_with(|asset| Ok(asset.id.clone()))?,
	};
	let scene_path = w.scene_path.clone();
	let project_path = w.project_path.clone();
	drop(w);
	actors::populate(&mut scene, cube)?;
	project.gameplay_module = Some(expedition::ID.into());
	project.gameplay_settings = Some(json!(Settings::default()));
	let bindings = &mut project
		.input_profile
		.get_or_insert_with(Default::default)
		.actions;
	for (name, key) in [
		("interact", Key::E),
		("inventory", Key::I),
		("heal", Key::H),
	] {
		bindings.retain(|binding| binding.id != name && binding.key != key);
		bindings.push(GameInputBinding {
			id: name.into(),
			key,
			animation_parameter: None,
		});
	}
	fs::write(project_path, project.to_json()?).map_err(|e| e.to_string())?;
	fs::write(scene_path, scene.to_json()?).map_err(|e| e.to_string())?;
	let w = open(root)?;
	for (kind, id, markdown) in [("game", "crossroads", GAME), ("story", "story", STORY)] {
		w.builder_design(
			json!({"action":"save","kind":kind,"id":id,"markdown":markdown}),
			false,
		)?;
	}
	Ok(())
}

pub(crate) fn create(name: &str, destination: &str) -> Result<PathBuf, String> {
	let target = compiler::project_path(name, destination)?;
	let temp = tempfile::Builder::new()
		.prefix(".crossroads-")
		.tempdir_in(destination.trim())
		.map_err(|e| e.to_string())?;
	let root = compiler::create_blank_project(
		name,
		temp.path()
			.to_str()
			.ok_or("Choose a Unicode project folder.")?,
	)?;
	configure(&root)?;
	compiler::project_path(name, destination)?;
	fs::rename(root, &target).map_err(|e| format!("Cannot publish Crossroads. {e}"))?;
	Ok(target)
}

#[test]
fn crossroads_opens_runs_the_quest_and_preserves_authored_documents() {
	let dir = tempfile::tempdir().unwrap();
	let folder = create("Crossroads", dir.path().to_str().unwrap()).unwrap();
	let w = open(&folder).unwrap();
	assert_route(&w);
	assert!(create("Crossroads", dir.path().to_str().unwrap()).is_err());
}

#[test]
fn crossroads_check_accepts_oil_first_and_either_supply_when_only_one_is_required() {
	let dir = tempfile::tempdir().unwrap();
	let folder = create("Crossroads", dir.path().to_str().unwrap()).unwrap();
	let w = open(&folder).unwrap();
	let mut scene = (*w.backend.session().authored_document()).clone();
	let mut project = w.backend.session().project().clone();
	let scene_path = w.scene_path.clone();
	let project_path = w.project_path.clone();
	drop(w);
	let timber = scene.bindings["timber"].clone();
	let oil = scene.bindings["oil"].clone();
	scene.bindings.insert("timber".into(), oil.clone());
	scene.bindings.insert("oil".into(), timber);
	fs::write(&scene_path, scene.to_json().unwrap()).unwrap();
	assert_route(&open(&folder).unwrap());

	// With a one-supply objective, a player can walk past an unreachable
	// first pickup and still complete the quest with the second.
	let first = scene.bindings["oil"].clone();
	scene
		.entities
		.iter_mut()
		.find(|e| e.key == first)
		.unwrap()
		.transform
		.position[0] = 12.;
	project.gameplay_settings = Some(json!({"resource_target":1}));
	fs::write(project_path, project.to_json().unwrap()).unwrap();
	fs::write(scene_path, scene.to_json().unwrap()).unwrap();
	assert_route(&open(&folder).unwrap());
}

#[test]
fn crossroads_walks_an_offset_map_with_a_wall_and_reports_an_unreachable_goal() {
	use runtime::{
		components::NO_MESH_PATH,
		game_camera::CameraRig,
		input::MovementBindings,
		scene_data::{ColliderData, EntityData},
		EntityKey,
	};
	let dir = tempfile::tempdir().unwrap();
	let folder = create("Detour", dir.path().to_str().unwrap()).unwrap();
	let w = open(&folder).unwrap();
	let mut scene = (*w.backend.session().authored_document()).clone();
	let mut project = w.backend.session().project().clone();
	let scene_path = w.scene_path.clone();
	let project_path = w.project_path.clone();
	drop(w);

	// Move the course to a platform beyond the original terrain. No navigation
	// bake or hard-coded world axis can describe this hand-made route.
	scene.navigation = None;
	let player = scene
		.entities
		.iter_mut()
		.find(|e| e.is_local_player())
		.unwrap();
	player.transform.position = [35., 10.9, 12.];
	for (role, at) in [
		("keeper", [35., 11., 9.]),
		("timber", [45., 10.5, 13.]),
		("oil", [36., 10.5, 0.]),
		("beacon", [48., 11.4, 2.]),
	] {
		scene
			.entities
			.iter_mut()
			.find(|e| e.key == scene.bindings[role])
			.unwrap()
			.transform
			.position = at;
	}
	let camera = scene
		.entities
		.iter_mut()
		.find(|e| Some(&e.key) == scene.default_game_camera.as_ref())
		.unwrap();
	let CameraRig::FirstPerson(rig) = &mut camera.camera.as_mut().unwrap().settings.rig else {
		panic!("Expected FPS camera")
	};
	rig.initial_yaw = 1.1;
	let profile = project.input_profile.as_mut().unwrap();
	profile.movement = MovementBindings::ARROWS;
	profile
		.actions
		.iter_mut()
		.find(|a| a.id == "interact")
		.unwrap()
		.key = Key::Q;
	fs::write(&project_path, project.to_json().unwrap()).unwrap();
	for (name, at, half_extents) in [
		("platform", [42., 9.5, 7.], [10., 0.5, 11.]),
		("divider", [40., 12., 8.], [0.35, 2., 6.]),
	] {
		let mut block = EntityData::new(EntityKey::new(name).unwrap(), name, NO_MESH_PATH)
			.with_renderable(false);
		block.transform.position = at;
		block.collider = Some(ColliderData::Box {
			half_extents,
			offset: [0.; 3],
			interaction: Default::default(),
		});
		scene.entities.push(block);
	}
	fs::write(&scene_path, scene.to_json().unwrap()).unwrap();
	assert_route(&open(&folder).unwrap());

	// Block both ends. The runner must not cross the wall, bypass the real
	// controller, or accept a pickup through a wall.
	let divider = scene.entities.last_mut().unwrap();
	divider.collider = Some(ColliderData::Box {
		half_extents: [0.35, 2., 14.],
		offset: [0.; 3],
		interaction: Default::default(),
	});
	fs::write(&scene_path, scene.to_json().unwrap()).unwrap();
	let w = open(&folder).unwrap();
	let session = w.backend.session();
	let before = session.authored_document();
	let result = session.capture_gameplay_checks_with(check_route).unwrap()(
		&std::sync::atomic::AtomicBool::new(false),
	)
	.unwrap();
	let check = result
		.checks
		.iter()
		.find(|c| c.name == "Expedition")
		.unwrap();
	assert!(
		!check.passed && check.detail.contains("timber"),
		"{result:?}"
	);
	assert_eq!(before, session.authored_document());
	assert!(!session.is_playing());
	drop(w);

	// Only oil is reachable. Leave the nearer timber across the barrier and
	// require a return trip in world space despite the rotated camera.
	project.gameplay_settings = Some(json!({"resource_target": 1}));
	for entity in &mut scene.entities {
		if entity.key == scene.bindings["timber"] {
			entity.transform.position = [41., 10.5, 12.];
		}
		if entity.key == scene.bindings["beacon"] {
			entity.transform.position = [34., 11.4, 16.];
		}
		if entity.is_local_player() {
			entity.player_controller.as_mut().unwrap().settings.space =
				runtime::components::PlayerMovementSpace::World;
		}
	}
	fs::write(&project_path, project.to_json().unwrap()).unwrap();
	fs::write(&scene_path, scene.to_json().unwrap()).unwrap();
	assert_route(&open(&folder).unwrap());
}

#[cfg(test)]
fn assert_route(w: &EditorWorkspace) {
	let session = w.backend.session();
	let before = session.authored_document();
	let result = session.capture_gameplay_checks_with(check_route).unwrap()(
		&std::sync::atomic::AtomicBool::new(false),
	)
	.unwrap();
	assert!(
		result.checks.iter().any(|c| c.name == "Expedition")
			&& result.checks.iter().all(|c| c.passed),
		"{result:?}"
	);
	assert_eq!(before, session.authored_document());
	assert!(!session.is_playing());
}
