use super::{Fixture, SimulationSession, WorldRegionState, entity, key};
use engine_core::{
	Bounds3, SceneData,
	animation::{
		AnimationAsset, AnimationComponent, AnimationPlayback, AnimationSettings, Clip,
		Interpolation, LocalTrs, PreparedAnimationBindings, RigNode, Skin, Track, TrackValues,
	},
	asset_catalog::AssetId,
	components::ComponentId,
};
use glam::Mat4;
use std::{collections::HashSet, sync::Arc};

struct LoopFixture {
	regions: Fixture,
	asset_id: AssetId,
	asset: Arc<AnimationAsset>,
}

impl LoopFixture {
	fn new() -> Self {
		let mut fixture = Self {
			regions: Fixture::new(),
			asset_id: AssetId::generate(),
			asset: Arc::new(animation_asset()),
		};
		let component = fixture.loop_component();
		let world = Arc::make_mut(&mut fixture.regions.world);
		world.entities.push(entity("world-clock", [0.0; 3]));
		world.entities.last_mut().unwrap().animation = Some(component.clone());
		Arc::make_mut(&mut fixture.regions.regions[2]).entities[0].animation = Some(component);
		fixture
	}

	fn loop_component(&self) -> AnimationComponent {
		AnimationComponent {
			id: ComponentId::new("animation").unwrap(),
			enabled: true,
			settings: AnimationSettings {
				source: self.asset.source_ref(self.asset_id.clone()),
				playback: AnimationPlayback::SingleClip {
					clip_index: 0,
					looping: true,
				},
				speed_numerator: 3,
				speed_denominator: 2,
				environment_time: false,
			},
		}
	}

	fn play(&self) -> SimulationSession {
		let mut simulation = self.regions.play();
		let asset = Arc::clone(&self.asset);
		simulation
			.set_animation_resolver(Arc::new(move |document: &SceneData| {
				Ok(bindings(document, &asset))
			}))
			.unwrap();
		simulation
	}

	fn attach(&self, simulation: &mut SimulationSession) {
		self.regions.attach(simulation, 2);
	}

	fn detach(&self, simulation: &mut SimulationSession) {
		let prepared = simulation
			.prepare_region_detach(&self.regions.ids[2])
			.unwrap();
		let prepared_bank = prepared.animations().unwrap();
		assert!(prepared_bank.pose(&key("gate-2")).is_none());
		assert!(prepared_bank.pose(&key("world-clock")).is_some());
		simulation.commit_region_change(prepared).unwrap();
	}
}

#[test]
fn environment_clip_holds_pose_but_updates_world_placement_and_resumes_from_its_phase() {
	let mut fixture = LoopFixture::new();
	let world = Arc::make_mut(&mut fixture.regions.world);
	let actor = world.entities.last_mut().unwrap();
	actor.animation.as_mut().unwrap().settings.environment_time = true;
	let owner = actor.key.clone();
	let mut transform = actor.transform.clone();
	let mut simulation = fixture.play();
	let mut bank = simulation.animations().clone();
	let mut world = engine_core::world::RuntimeWorld::new(simulation.document()).unwrap();
	let motions = Default::default();
	assert!(bank.step(&world, &motions, 1, 10).unwrap());
	let initial = bank.pose(&owner).unwrap().clone();
	let replay = bank.replay_state();
	for tick in 2..20 {
		assert!(
			!bank
				.step_with_environment(&world, &motions, tick, 10, false)
				.unwrap()
		);
	}
	assert_eq!(bank.replay_state(), replay);
	transform.position[0] += 4.0;
	world.set_transform(&owner, transform).unwrap();
	assert!(
		bank.step_with_environment(&world, &motions, 20, 10, false)
			.unwrap()
	);
	let held = bank.pose(&owner).unwrap();
	assert_eq!(held.elapsed_ticks, 1);
	assert_eq!(held.local, initial.local);
	assert_eq!(held.palette, initial.palette);
	// The conservative bounds padding grows with distance from the origin.
	let center_x = |bounds: &Bounds3| (bounds.min()[0] + bounds.max()[0]) * 0.5;
	assert!((center_x(&held.bounds) - center_x(&initial.bounds) - 4.0).abs() < 1e-5);
	let mut uninterrupted = bank.clone();
	assert!(
		bank.step_with_environment(&world, &motions, 21, 10, true)
			.unwrap()
	);
	uninterrupted.step(&world, &motions, 2, 10).unwrap();
	assert_eq!(bank.replay_state(), uninterrupted.replay_state());

	fixture.attach(&mut simulation);
	let mut mixed = simulation.animations().clone();
	assert!(
		mixed
			.step_with_environment(simulation.world(), &motions, 1, 10, false)
			.unwrap()
	);
	assert_eq!(mixed.pose(&owner).unwrap().elapsed_ticks, 0);
	assert_eq!(mixed.pose(&key("gate-2")).unwrap().elapsed_ticks, 1);
}

#[test]
fn environment_time_is_optional_and_requires_a_single_clip_without_an_animator() {
	use engine_core::animation::{AnimatorBinding, AnimatorComponent, AnimatorSettings};

	let mut fixture = LoopFixture::new();
	let mut settings = fixture.loop_component().settings;
	let old = serde_json::to_value(&settings).unwrap();
	assert!(old.get("environment_time").is_none());
	assert_eq!(
		serde_json::from_value::<AnimationSettings>(old).unwrap(),
		settings
	);
	settings.environment_time = true;
	settings.validate().unwrap();
	let authored = serde_json::to_value(&settings).unwrap();
	assert_eq!(authored["environment_time"], true);
	assert_eq!(
		serde_json::from_value::<AnimationSettings>(authored).unwrap(),
		settings
	);
	settings.playback = AnimationPlayback::Locomotion3 {
		idle: 0,
		walk: 0,
		air: 0,
	};
	assert!(settings.validate().unwrap_err().contains("Locomotion"));
	let world = Arc::make_mut(&mut fixture.regions.world);
	let actor = world.entities.last_mut().unwrap();
	let animation = actor.animation.as_mut().unwrap();
	animation.settings.environment_time = true;
	animation.enabled = false;
	actor.animator = Some(Box::new(AnimatorComponent {
		id: ComponentId::new("animator").unwrap(),
		enabled: true,
		settings: AnimatorSettings {
			asset_id: AssetId::generate(),
			binding: AnimatorBinding::Imported {
				source: animation.settings.source.clone(),
			},
			root_motion_source_node: None,
			foot_ik: None,
		},
	}));
	assert!(world.to_json().unwrap_err().contains("Environment time"));
}

struct HalfSpeedEnvironment;

impl super::GameModuleFactory for HalfSpeedEnvironment {
	fn create(
		&self,
		_: &super::ProjectData,
		_: &super::SceneId,
	) -> Result<Box<dyn super::GameModule>, String> {
		Ok(Box::new(Self))
	}
}

impl super::GameModule for HalfSpeedEnvironment {
	fn needs_tick(&self, _: &super::InputFrame) -> bool {
		true
	}

	fn plan(
		&self,
		_: &super::RuntimeWorld,
		_: &super::InputFrame,
		_: f32,
		actions: &mut super::ActionWriter<'_>,
	) -> Result<(), String> {
		actions.set_environment_scale(500)
	}
}

#[test]
fn gameplay_and_environment_particles_and_clips_agree_across_catch_up() {
	use engine_core::components::{ParticleEmitterComponent, ParticleEmitterSettings};

	let mut fixture = LoopFixture::new();
	fixture.regions.project.fixed_hz = 20;
	let world = Arc::make_mut(&mut fixture.regions.world);
	let actor = world.entities.last_mut().unwrap();
	actor.animation.as_mut().unwrap().settings.environment_time = true;
	for (name, environment_time) in [("snow", true), ("spell", false)] {
		let mut effect = entity(name, [0.0; 3]);
		effect.particle_emitter = Some(ParticleEmitterComponent {
			id: ComponentId::new("effect").unwrap(),
			enabled: true,
			settings: ParticleEmitterSettings {
				environment_time,
				rate_per_second: 20.0,
				..Default::default()
			},
		});
		world.entities.push(effect);
	}
	let start = || {
		let mut game = SimulationSession::with_factory(
			fixture.regions.project.clone(),
			Arc::clone(&fixture.regions.world),
			&HalfSpeedEnvironment,
		)
		.unwrap();
		let asset = Arc::clone(&fixture.asset);
		game.set_animation_resolver(Arc::new(move |document| Ok(bindings(document, &asset))))
			.unwrap();
		fixture.attach(&mut game);
		game
	};
	let mut single = start();
	for _ in 0..4 {
		single.tick(0.05).unwrap();
	}
	let mut batched = start();
	assert_eq!(batched.tick(0.2).unwrap().steps, 4);
	assert_eq!(batched.environment_clock().ticks(), 2);
	assert_eq!(
		batched
			.animations()
			.pose(&key("world-clock"))
			.unwrap()
			.elapsed_ticks,
		2
	);
	assert_eq!(
		batched
			.animations()
			.pose(&key("gate-2"))
			.unwrap()
			.elapsed_ticks,
		4
	);
	assert_eq!(batched.particles().count(), 6);
	assert!(batched.particles().eq(single.particles()));
	assert_eq!(
		batched.animations().replay_state(),
		single.animations().replay_state()
	);
}

#[test]
fn region_loop_first_pose_resumes_exactly_after_unload_and_save_reload() {
	let fixture = LoopFixture::new();
	let mut simulation = fixture.play();
	let loop_key = key("gate-2");
	let world_key = key("world-clock");
	fixture.attach(&mut simulation);
	let previous_handle = simulation.runtime_handle(&loop_key).unwrap();
	for _ in 0..5 {
		simulation.tick(0.1).unwrap();
	}
	let previous = simulation.animations().pose(&loop_key).unwrap().clone();
	assert_eq!(previous.elapsed_ticks, 5);
	assert_eq!(previous.local[0].translation, [0.75, 0.0, 0.0]);
	let replacement = bindings(simulation.world().data(), &fixture.asset);
	assert!(
		simulation
			.install_animation_bindings(replacement)
			.unwrap_err()
			.contains("streamed animation loops")
	);
	assert_eq!(
		simulation
			.animations()
			.pose(&loop_key)
			.unwrap()
			.elapsed_ticks,
		5
	);
	let active_archive = simulation
		.capture_region_state()
		.unwrap()
		.to_json()
		.unwrap();
	fixture.detach(&mut simulation);
	for _ in 0..3 {
		simulation.tick(0.1).unwrap();
	}
	let archive = simulation
		.capture_region_state()
		.unwrap()
		.to_json()
		.unwrap();
	assert!(archive.starts_with("{\"version\":2,"));
	assert_eq!(archive, active_archive);
	assert_eq!(
		simulation
			.animations()
			.pose(&world_key)
			.unwrap()
			.elapsed_ticks,
		8
	);
	assert!(simulation.animations().pose(&loop_key).is_none());
	let region = &fixture.regions.ids[2];
	let document = &fixture.regions.regions[2];
	let prepared = simulation
		.prepare_region_attach(region, Arc::clone(document))
		.unwrap();
	assert!(prepared.animation_phase_restarts().is_empty());
	let first = prepared.animations().unwrap().pose(&loop_key).unwrap();
	assert_eq!(first.elapsed_ticks, previous.elapsed_ticks);
	assert_eq!(first.local, previous.local);
	assert_eq!(first.palette, previous.palette);
	assert_eq!(first.bounds, previous.bounds);
	assert!(simulation.animations().pose(&loop_key).is_none());
	simulation.commit_region_change(prepared).unwrap();
	assert_ne!(
		simulation.runtime_handle(&loop_key).unwrap(),
		previous_handle
	);
	assert_eq!(
		simulation
			.animations()
			.pose(&world_key)
			.unwrap()
			.elapsed_ticks,
		8
	);
	simulation.tick(0.1).unwrap();
	assert_eq!(
		simulation
			.animations()
			.pose(&loop_key)
			.unwrap()
			.elapsed_ticks,
		6
	);

	let mut fresh = fixture.play();
	fresh
		.restore_region_state(WorldRegionState::from_json(&archive).unwrap())
		.unwrap();
	fixture.attach(&mut fresh);
	assert_eq!(
		fresh.animations().pose(&loop_key).unwrap().local,
		previous.local
	);
	assert_eq!(
		fresh.animations().pose(&world_key).unwrap().elapsed_ticks,
		0
	);
	assert_eq!(fresh.tick_index(), 0);
}

#[test]
fn animated_archive_survives_scene_switch_and_fresh_run_rejects_old_tokens() {
	let mut fixture = LoopFixture::new();
	let (interlude, interlude_document) = fixture.regions.interlude();
	let home = fixture.regions.project.startup_scene_id.clone();
	let world = &fixture.regions.world;
	let region = &fixture.regions.ids[2];
	let loop_key = key("gate-2");
	let mut game = fixture.regions.game();
	let asset = Arc::clone(&fixture.asset);
	game.set_animation_resolver(Arc::new(move |document| Ok(bindings(document, &asset))))
		.unwrap();
	fixture.attach(game.active_mut());
	for _ in 0..3 {
		game.tick(0.1).unwrap();
	}
	let phase = game
		.active()
		.animations()
		.pose(&loop_key)
		.unwrap()
		.elapsed_ticks;
	assert_eq!(phase, 3);
	let stale = game.active().prepare_region_detach(region).unwrap();
	let other = game
		.prepare_scene(interlude.clone(), Arc::clone(&interlude_document))
		.unwrap();
	game.commit_scene(other).unwrap();
	let returning = game.prepare_scene(home.clone(), Arc::clone(world)).unwrap();
	game.commit_scene(returning).unwrap();
	fixture.attach(game.active_mut());
	assert_eq!(
		game.active()
			.animations()
			.pose(&loop_key)
			.unwrap()
			.elapsed_ticks,
		phase
	);
	assert!(
		game.active_mut()
			.commit_region_change(stale)
			.unwrap_err()
			.contains("stale")
	);
	assert_eq!(
		game.active()
			.animations()
			.pose(&loop_key)
			.unwrap()
			.elapsed_ticks,
		phase
	);

	let other = game.prepare_scene(interlude, interlude_document).unwrap();
	game.commit_scene(other).unwrap();
	let fresh = game.prepare_new_game(home, Arc::clone(world)).unwrap();
	game.commit_scene(fresh).unwrap();
	fixture.attach(game.active_mut());
	assert_eq!(
		game.active()
			.animations()
			.pose(&loop_key)
			.unwrap()
			.elapsed_ticks,
		0
	);
}

#[test]
fn stale_and_unrenderable_candidates_leave_phase_and_live_state_unchanged() {
	let fixture = LoopFixture::new();
	let mut simulation = fixture.play();
	let world_objects = HashSet::from([key("world-clock"), key("player")]);
	simulation
		.set_visibility_capabilities(world_objects)
		.unwrap();
	let region = &fixture.regions.ids[2];
	let document = &fixture.regions.regions[2];
	let prepared = simulation
		.prepare_region_attach(region, Arc::clone(document))
		.unwrap();
	let source = simulation.document();
	assert!(
		simulation
			.commit_region_change(prepared)
			.unwrap_err()
			.contains("render resources")
	);
	assert!(Arc::ptr_eq(&source, &simulation.document()));
	assert!(simulation.resident_regions().is_empty());
	let mut prepared = simulation
		.prepare_region_attach(region, Arc::clone(document))
		.unwrap();
	prepared
		.set_visibility_capabilities(HashSet::from([key("gate-2")]))
		.unwrap();
	simulation.tick(0.1).unwrap();
	let live = simulation.animations().replay_state();
	assert!(
		simulation
			.commit_region_change(prepared)
			.unwrap_err()
			.contains("stale")
	);
	assert_eq!(simulation.animations().replay_state(), live);
	assert!(simulation.resident_regions().is_empty());
	assert!(simulation.runtime_handle(&key("gate-2")).is_none());
}

#[test]
fn valid_archived_phase_with_changed_source_speed_or_clock_restarts_at_zero() {
	let fixture = LoopFixture::new();
	let mut simulation = fixture.play();
	fixture.attach(&mut simulation);
	simulation.tick(0.1).unwrap();
	fixture.detach(&mut simulation);
	let region = &fixture.regions.ids[2];
	let loop_key = key("gate-2");
	let mut changed_clock = (*fixture.regions.regions[2]).clone();
	changed_clock.entities[0]
		.animation
		.as_mut()
		.unwrap()
		.settings
		.environment_time = true;
	let prepared = simulation
		.prepare_region_attach(region, Arc::new(changed_clock))
		.unwrap();
	assert_eq!(
		prepared.animation_phase_restarts(),
		std::slice::from_ref(&loop_key)
	);
	let mut document = (*fixture.regions.regions[2]).clone();
	document.entities[0]
		.animation
		.as_mut()
		.unwrap()
		.settings
		.speed_numerator = 1;
	let prepared = simulation
		.prepare_region_attach(region, Arc::new(document))
		.unwrap();
	assert_eq!(prepared.animation_phase_restarts(), &[loop_key.clone()]);
	assert_eq!(
		prepared
			.animations()
			.unwrap()
			.pose(&loop_key)
			.unwrap()
			.elapsed_ticks,
		0
	);

	let mut document = (*fixture.regions.regions[2]).clone();
	let mut new_asset = (*fixture.asset).clone();
	new_asset.source_sha256 = "b".repeat(64);
	let component = document.entities[0].animation.as_mut().unwrap();
	component.settings.source = new_asset.source_ref(fixture.asset_id.clone());
	let assets = bindings(&document, &Arc::new(new_asset));
	let prepared = simulation
		.prepare_region_attach_with_animation_bindings(region, Arc::new(document), assets)
		.unwrap();
	assert_eq!(prepared.animation_phase_restarts(), &[loop_key.clone()]);
	assert_eq!(
		prepared
			.animations()
			.unwrap()
			.pose(&loop_key)
			.unwrap()
			.elapsed_ticks,
		0
	);
	assert!(simulation.animations().pose(&loop_key).is_none());
	simulation.commit_region_change(prepared).unwrap();
	assert_eq!(
		simulation
			.animations()
			.pose(&loop_key)
			.unwrap()
			.asset
			.source_sha256,
		"b".repeat(64)
	);
}

#[test]
fn region_loop_rejects_wrong_bindings_and_over_budget_animation() {
	let fixture = LoopFixture::new();
	let simulation = fixture.play();
	let region = &fixture.regions.ids[2];
	let document = &fixture.regions.regions[2];
	let mut foreign = bindings(document, &fixture.asset);
	foreign.insert(key("foreign"), Arc::clone(&fixture.asset));
	for (bad, expected) in [
		(
			PreparedAnimationBindings::new(),
			"Prepare the region's animation",
		),
		(foreign, "foreign bindings"),
	] {
		let error = simulation
			.prepare_region_attach_with_animation_bindings(region, Arc::clone(document), bad)
			.err()
			.unwrap();
		assert!(error.contains(expected), "{error}");
	}
	let mut large = (**document).clone();
	large.entities = (0..64)
		.map(|index| {
			let mut prop = entity(&format!("prop-{index}"), [16.0, 0.0, 0.0]);
			prop.animation = Some(fixture.loop_component());
			prop
		})
		.collect();
	let error = simulation
		.prepare_region_attach(region, Arc::new(large))
		.err()
		.unwrap();
	assert!(error.contains("64 animated instances"), "{error}");
	assert!(simulation.resident_regions().is_empty());
	assert!(simulation.animations().pose(&key("world-clock")).is_some());

	let mut bad_placement = (**document).clone();
	bad_placement.entities[0].transform.scale[1] = 2.0;
	let source = simulation.document();
	assert!(
		simulation
			.prepare_region_attach(region, Arc::new(bad_placement))
			.is_err()
	);
	assert!(Arc::ptr_eq(&simulation.document(), &source));
}

#[test]
fn region_animation_requires_enabled_single_clip_and_a_matching_source_mesh() {
	let fixture = LoopFixture::new();
	let mut document = (*fixture.regions.regions[2]).clone();
	let authored = document.entities[0].animation.clone().unwrap();
	let spec = &fixture.regions.project.world_regions[2];
	assert!(spec.validate_content(&document).is_ok());
	let mut disabled = authored.clone();
	disabled.enabled = false;
	let mut once = authored.clone();
	once.settings.playback = AnimationPlayback::SingleClip {
		clip_index: 0,
		looping: false,
	};
	let mut locomotion = authored.clone();
	locomotion.settings.playback = AnimationPlayback::Locomotion3 {
		idle: 0,
		walk: 0,
		air: 0,
	};
	for component in [disabled, once, locomotion] {
		document.entities[0].animation = Some(component);
		assert!(
			spec.validate_content(&document)
				.unwrap_err()
				.contains("enabled single-clip")
		);
	}
	document.entities[0].animation = Some(authored);
	document.entities[0].asset_id = Some(AssetId::generate());
	assert!(
		spec.validate_content(&document)
			.unwrap_err()
			.contains("source mesh")
	);
}

#[test]
fn region_save_rejects_duplicate_keys_and_invalid_phases() {
	let fixture = LoopFixture::new();
	let mut simulation = fixture.play();
	fixture.attach(&mut simulation);
	simulation.tick(0.1).unwrap();
	let archive = simulation
		.capture_region_state()
		.unwrap()
		.to_json()
		.unwrap();
	let value: serde_json::Value = serde_json::from_str(&archive).unwrap();
	let phase = &value["regions"][0]["loop_phases"]["gate-2"];
	let duplicate = r#"{"version":2,"world":WORLD,"regions":[{"scene":SCENE,"objects":{},"loop_phases":{"gate-2":PHASE,"gate-2":PHASE}}]}"#
		.replace("WORLD", &value["world"].to_string())
		.replace("SCENE", &value["regions"][0]["scene"].to_string())
		.replace("PHASE", &phase.to_string());
	assert!(
		WorldRegionState::from_json(&duplicate)
			.unwrap_err()
			.contains("repeats an entity key")
	);
	assert!(
		WorldRegionState::from_json(&archive.replace("\"version\":2", "\"version\":1"))
			.unwrap_err()
			.contains("require version 2")
	);
	let invalid = archive.replace("\"speed_denominator\":2", "\"speed_denominator\":0");
	assert!(
		WorldRegionState::from_json(&invalid)
			.unwrap_err()
			.contains("invalid speed ratio")
	);
}

#[test]
fn authored_inactive_region_loop_cannot_be_reactivated_by_saved_state() {
	let fixture = LoopFixture::new();
	let region = &fixture.regions.ids[2];
	let mut original = fixture.play();
	fixture.attach(&mut original);
	original.tick(0.1).unwrap();
	let mut archive: serde_json::Value =
		serde_json::from_str(&original.capture_region_state().unwrap().to_json().unwrap()).unwrap();
	archive["regions"][0]["objects"]["gate-2"] = serde_json::json!({
		"transform": fixture.regions.regions[2].entities[0].transform,
		"renderable": true,
		"collision_enabled": true,
	});

	let mut document = (*fixture.regions.regions[2]).clone();
	document.entities[0].active = false;
	let staged_assets = bindings(&document, &fixture.asset);
	let mut simulation = fixture.play();
	simulation
		.restore_region_state(WorldRegionState::from_json(&archive.to_string()).unwrap())
		.unwrap();
	let prepared = simulation
		.prepare_region_attach_with_animation_bindings(region, Arc::new(document), staged_assets)
		.unwrap();
	assert_eq!(prepared.animation_phase_restarts(), &[key("gate-2")]);
	assert!(prepared.animations().is_none());
	assert!(!prepared.added_entities()[0].renderable);
	assert!(!prepared.added_entities()[0].collision_enabled);
	simulation.commit_region_change(prepared).unwrap();
	assert!(simulation.animations().pose(&key("gate-2")).is_none());
}

#[test]
#[ignore = "opt-in CPU timing for matched streamed-region animation arms"]
fn region_loop_preparation_performance() {
	use std::time::Instant;

	let fixture = LoopFixture::new();
	let region = &fixture.regions.ids[2];
	let mut base = (*fixture.regions.regions[2]).clone();
	base.entities = (0..256)
		.map(|index| entity(&format!("cell-prop-{index}"), [16.0, 0.0, 0.0]))
		.collect();
	let mut animated = base.clone();
	for prop in animated.entities.iter_mut().take(32) {
		prop.animation = Some(fixture.loop_component());
	}
	let cases = [Arc::new(base), Arc::new(animated)];
	let mut attach = [Vec::new(), Vec::new()];
	let mut detach = [Vec::new(), Vec::new()];
	let mut simulations = [fixture.play(), fixture.play()];
	for trial in 0..96 {
		for case in [trial % 2, (trial + 1) % 2] {
			let simulation = &mut simulations[case];
			let start = Instant::now();
			let prepared = simulation
				.prepare_region_attach(region, Arc::clone(&cases[case]))
				.unwrap();
			simulation.commit_region_change(prepared).unwrap();
			let attach_us = start.elapsed().as_secs_f64() * 1e6;
			simulation.tick(0.1).unwrap();
			let start = Instant::now();
			let prepared = simulation.prepare_region_detach(region).unwrap();
			simulation.commit_region_change(prepared).unwrap();
			let detach_us = start.elapsed().as_secs_f64() * 1e6;
			if trial >= 16 {
				attach[case].push(attach_us);
				detach[case].push(detach_us);
			}
		}
	}
	for case in 0..2 {
		attach[case].sort_by(f64::total_cmp);
		detach[case].sort_by(f64::total_cmp);
		eprintln!(
			"region_animation_prepare case={case} cell_objects=256 measured=80 attach_p50_us={:.3} attach_p95_us={:.3} detach_p50_us={:.3} detach_p95_us={:.3}",
			attach[case][39], attach[case][75], detach[case][39], detach[case][75],
		);
	}
}

fn bindings(document: &SceneData, asset: &Arc<AnimationAsset>) -> PreparedAnimationBindings {
	document
		.entities
		.iter()
		.filter(|entity| entity.animation.is_some())
		.map(|entity| (entity.key.clone(), Arc::clone(asset)))
		.collect()
}

fn animation_asset() -> AnimationAsset {
	let rest = LocalTrs {
		translation: [0.0; 3],
		rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
		scale: [1.0; 3],
	};
	AnimationAsset {
		source_sha256: "a".repeat(64),
		source_scene: 0,
		character: None,
		nodes: vec![RigNode {
			source_node: 0,
			name: None,
			parent: None,
			rest,
		}],
		skin: Skin {
			mesh_node: 0,
			source_mesh_node: 0,
			source_skin: 0,
			mesh_index: 0,
			joints: vec![0],
			inverse_bind: vec![Mat4::IDENTITY],
		},
		clips: vec![Clip {
			source_index: 0,
			name: "Turn".into(),
			duration_seconds: 1.0,
			tracks: vec![Track {
				node: 0,
				interpolation: Interpolation::Linear,
				times: vec![0.0, 1.0],
				values: TrackValues::Translation(vec![[0.0; 3], [1.0, 0.0, 0.0]]),
			}],
		}],
		primitives: Vec::new(),
		envelopes: vec![Some(Bounds3::new([-0.5; 3], [0.5; 3]).unwrap())],
		images: Vec::new(),
	}
}
