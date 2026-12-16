use super::Fixture;
use bridge::animation_asset::{decode, prepare_scene};
use engine_core::{
	EntityKey,
	animation::{
		AnimationComponent, AnimationPlayback, AnimationSettings, RetargetJoint, RetargetMap,
		global_pose, mesh_local_palette, sample_local,
	},
	asset_catalog::{AssetCatalog, AssetId, AssetKind, MeshSignature, PersistentAsset},
	command::{EditorCommandDto, EditorCommandRequest},
	components::ComponentId,
	editor::EditorSession,
	game_session::GameSession,
	project::ProjectData,
	scene_data::{EntityData, SceneData},
	simulation_session::ConfiguredBehaviorFactory,
};
use std::{fs, sync::Arc};

const KNIGHT: &[u8] = include_bytes!("../../../projects/cinder-oath/assets/actors/knight.glb");
const WARDEN: &[u8] = include_bytes!("../../../projects/cinder-oath/assets/actors/warden.glb");
const LEG: &[u8] = include_bytes!("../fixtures/foot-ik/character-fixture.glb");
const LEG_REVISED: &[u8] = include_bytes!("../fixtures/foot-ik/character-fixture-revised.glb");
const STEP: f64 = 1.0 / 60.0;

#[test]
fn retarget_cli_bakes_a_second_character_rig_and_plays_the_staged_clip() {
	let fixture = Fixture::new();
	let knight = decode(KNIGHT).unwrap();
	let warden = decode(WARDEN).unwrap();
	let attack = knight
		.clips
		.iter()
		.find(|clip| clip.name == "attack")
		.unwrap();
	let map = RetargetMap {
		schema_version: 1,
		source_sha256: knight.source_sha256.clone(),
		target_sha256: warden.source_sha256.clone(),
		source_clip: attack.source_index,
		clip_name: "Knight attack on Warden".into(),
		clip_id: None,
		source_to_target_rotation_xyzw: None,
		joints: knight
			.skin
			.joints
			.iter()
			.map(|&dense| {
				let joint = &knight.nodes[usize::from(dense)];
				let matching = warden
					.nodes
					.iter()
					.find(|node| node.name == joint.name)
					.unwrap();
				RetargetJoint {
					source_node: joint.source_node,
					target_node: matching.source_node,
					translation_scale: None,
				}
			})
			.collect(),
	};
	fs::write(fixture.0.join("source.glb"), KNIGHT).unwrap();
	fs::write(fixture.0.join("target.glb"), WARDEN).unwrap();
	fs::write(
		fixture.0.join("mapping.json"),
		serde_json::to_vec(&map).unwrap(),
	)
	.unwrap();
	let invoke = || {
		fixture
			.command()
			.args([
				"--retarget-animation",
				"source.glb",
				"target.glb",
				"mapping.json",
				"retargeted.glb",
			])
			.output()
			.unwrap()
	};
	let successful = invoke();
	assert!(
		successful.status.success(),
		"{}",
		String::from_utf8_lossy(&successful.stderr)
	);
	let baked_path = fixture.0.join("retargeted.glb");
	let baked_bytes = fs::read(&baked_path).unwrap();
	let baked = decode(&baked_bytes).unwrap();
	let index = warden.clips.len();
	assert_eq!(baked.clips.len(), index + 1);
	assert_eq!(baked.clips[index].name, map.clip_name);
	assert_eq!(baked.clips[index].duration_seconds, attack.duration_seconds);
	assert_eq!(baked.nodes[2].rest, warden.nodes[2].rest);
	assert_eq!(baked.skin.inverse_bind, warden.skin.inverse_bind);
	let source_pose = sample_local(&knight, attack.source_index as usize, 0.3).unwrap();
	let target_pose = sample_local(&baked, index, 0.3).unwrap();
	assert_ne!(source_pose[2].translation, target_pose[2].translation);
	assert!(
		mesh_local_palette(&baked, &global_pose(&baked, &target_pose).unwrap())
			.unwrap()
			.iter()
			.all(|matrix| matrix.is_finite())
	);
	let rejected = invoke();
	assert_eq!(rejected.status.code(), Some(1));
	assert!(String::from_utf8_lossy(&rejected.stderr).contains("Cannot publish a new"));
	assert_eq!(fs::read(&baked_path).unwrap(), baked_bytes);
	assert_eq!(fs::read(fixture.0.join("target.glb")).unwrap(), WARDEN);

	let assets = fixture.0.join("assets");
	fs::create_dir_all(assets.join("scenes")).unwrap();
	let model_id = AssetId::generate();
	fs::write(assets.join("retargeted.glb"), &baked_bytes).unwrap();
	let catalog = AssetCatalog {
		assets: vec![PersistentAsset {
			id: model_id.clone(),
			path: "retargeted.glb".into(),
			kind: AssetKind::Model,
			fingerprint: baked.source_sha256.clone(),
			bytes: baked_bytes.len() as u64,
			revision: 1,
			aliases: Vec::new(),
			source_path: None,
			dependencies: Vec::new(),
			meshes: vec![MeshSignature {
				index: baked.skin.mesh_index as usize,
				name: "Retargeted Character".into(),
				primitives: baked.primitives.len(),
				identity: None,
			}],
		}],
		..Default::default()
	};
	fs::write(
		assets.join("asset-catalog.json"),
		catalog.to_json().unwrap(),
	)
	.unwrap();
	let mut scene = SceneData::from_json(
		r#"{"schema_version":1,"entities":[],"bindings":{},"lights":[],
		"camera":{"position":[0,0,5],"yaw":0,"pitch":0,"vertical_fov":1,"near":0.1,"far":100}}"#,
	)
	.unwrap();
	let key = EntityKey::new("retargeted-actor").unwrap();
	let mut actor = EntityData::new(key.clone(), "Retargeted Actor", "retargeted.glb")
		.with_asset_id(Some(model_id.clone()));
	actor.mesh_index = Some(baked.skin.mesh_index as usize);
	actor.animation = Some(AnimationComponent {
		id: ComponentId::new("animation").unwrap(),
		enabled: true,
		settings: AnimationSettings {
			source: baked.source_ref(model_id),
			playback: AnimationPlayback::SingleClip {
				clip_index: index as u32,
				looping: false,
			},
			speed_numerator: 1,
			speed_denominator: 1,
			environment_time: false,
		},
	});
	scene.entities.push(actor);
	fs::write(assets.join("scenes/main.json"), scene.to_json().unwrap()).unwrap();
	let project = ProjectData::for_scene("Retarget Fixture", "scenes/main.json", &scene).unwrap();
	let editor_assets = assets.clone();
	let mut editor = EditorSession::for_project(scene.clone(), project.clone()).unwrap();
	editor
		.set_animation_resolver(Arc::new(move |scene| prepare_scene(&editor_assets, scene)))
		.unwrap();
	editor
		.execute_command(EditorCommandRequest {
			expected_revision: editor.revision(),
			command: EditorCommandDto::StartPlay,
		})
		.unwrap();
	let prepared = compiler::prepare_project(&project, &assets).unwrap();
	let staged = compiler::stage_prepared_project(&prepared, fixture.0.to_str().unwrap()).unwrap();
	let built_assets = staged.path().join("assets");
	assert_eq!(
		fs::read(built_assets.join("retargeted.glb")).unwrap(),
		baked_bytes
	);
	let staged_scene =
		SceneData::from_json(&fs::read_to_string(built_assets.join("scenes/main.json")).unwrap())
			.unwrap();
	let mut player = GameSession::with_factory_for_scene(
		Arc::new(project.clone()),
		project.startup_scene_id,
		Arc::new(staged_scene),
		Arc::new(ConfiguredBehaviorFactory),
	)
	.unwrap();
	player
		.set_animation_resolver(Arc::new(move |scene| prepare_scene(&built_assets, scene)))
		.unwrap();
	for _ in 0..30 {
		editor.tick(STEP).unwrap();
		player.tick(STEP).unwrap();
		assert_eq!(
			editor.animations().unwrap().pose(&key).unwrap().palette,
			player.active().animations().pose(&key).unwrap().palette
		);
	}
}

#[test]
fn retarget_keeps_character_joint_and_clip_identities_on_reimport() {
	let source = decode(LEG).unwrap();
	let target = decode(LEG_REVISED).unwrap();
	let mut map = RetargetMap {
		schema_version: 1,
		source_sha256: source.source_sha256,
		target_sha256: target.source_sha256.clone(),
		source_clip: 1,
		clip_name: "New leg action".into(),
		clip_id: Some("retargeted-leg-action".into()),
		source_to_target_rotation_xyzw: None,
		joints: (0..3)
			.map(|node| RetargetJoint {
				source_node: node,
				target_node: node,
				translation_scale: None,
			})
			.collect(),
	};
	let baked =
		decode(&bridge::animation_asset::retarget_glb(LEG, LEG_REVISED, &map).unwrap()).unwrap();
	baked.require_compatible_character(&target).unwrap();
	assert_eq!(
		baked.character.unwrap().clips.last().unwrap(),
		"retargeted-leg-action"
	);
	map.clip_id = target.character.unwrap().clips.first().cloned();
	assert!(
		bridge::animation_asset::retarget_glb(LEG, LEG_REVISED, &map)
			.unwrap_err()
			.contains("unique clip_id")
	);
}
