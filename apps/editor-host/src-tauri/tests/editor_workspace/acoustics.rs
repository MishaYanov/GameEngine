use super::*;
use runtime::{
	assets::project_assets::{load_catalog, prepare_audio_clip_import},
	audio_clip::AudioClipRef,
	components::{
		AcousticZone, AudioSourceSettings, AudioSourceSpatial, ComponentData, ComponentId,
		ComponentRecord, RoomAcoustics, SceneAcoustics,
	},
	project::RegionBounds,
};

#[test]
fn acoustics_survive_revision_checks_history_save_reopen_and_player_staging() {
	let fixture = Fixture::new();
	let mut workspace = fixture.open();
	let path = fixture.0.join("scenes/main.json");
	let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
		.join("../../../projects/cinder-oath/assets/audio/blade-hit.wav");
	let clip = prepare_audio_clip_import(&fixture.0, &source, "room.wav")
		.unwrap()
		.publish()
		.unwrap();
	let acoustics = SceneAcoustics {
		zones: vec![AcousticZone {
			id: EntityKey::new("hall").unwrap(),
			bounds: RegionBounds {
				min: [-6.0, -1.0, -6.0],
				max: [6.0, 4.0, 6.0],
			},
			priority: 2,
			room: RoomAcoustics {
				dry_gain: 1.0,
				wet_gain: 0.5,
				decay_seconds: 1.4,
				damping: 0.6,
			},
		}],
	};
	let original = fs::read(&path).unwrap();
	let revision = workspace.backend.session().revision();
	let settings = Command::SetSceneAcoustics {
		acoustics: Some(acoustics.clone()),
	};
	assert!(
		workspace
			.execute(EditorCommandRequest {
				expected_revision: revision + 1,
				command: settings.clone(),
			})
			.is_err()
	);
	let mut invalid = acoustics.clone();
	invalid.zones[0].room.decay_seconds = 9.0;
	assert!(
		workspace
			.execute(EditorCommandRequest {
				expected_revision: revision,
				command: Command::SetSceneAcoustics {
					acoustics: Some(invalid)
				},
			})
			.is_err()
	);
	assert_eq!(workspace.backend.session().revision(), revision);
	let before = workspace.backend.snapshot().unwrap();
	let update = incremental(&mut workspace, settings);
	let update = serde_json::from_slice(&serde_json::to_vec(&update).unwrap()).unwrap();
	assert_eq!(
		apply_incremental(before, &update)
			.document
			.environment
			.acoustics,
		Some(acoustics.clone())
	);
	run(&mut workspace, Command::Undo);
	assert!(
		workspace
			.backend
			.session()
			.authored_document()
			.environment
			.acoustics
			.is_none()
	);
	run(&mut workspace, Command::Redo);
	assert_eq!(
		workspace
			.backend
			.session()
			.authored_document()
			.environment
			.acoustics
			.as_ref(),
		Some(&acoustics)
	);
	run(
		&mut workspace,
		Command::AddComponent {
			key: "a".into(),
			component: ComponentRecord {
				id: ComponentId::new("spatial-audio").unwrap(),
				enabled: true,
				schema_version: 1,
				data: ComponentData::AudioSource {
					settings: AudioSourceSettings {
						clip: Some(AudioClipRef {
							asset: clip.id.clone(),
						}),
						spatial: AudioSourceSpatial::Spatial {
							near: 1.0,
							far: 10.0,
						},
						occlusion: true,
						..AudioSourceSettings::default()
					},
				},
			},
		},
	);
	assert_eq!(fs::read(&path).unwrap(), original);
	workspace
		.save_all(workspace.backend.session().revision())
		.unwrap();
	let reopened = fixture.open();
	let authored = reopened.backend.session().authored_document();
	assert_eq!(authored.environment.acoustics.as_ref(), Some(&acoustics));
	assert!(
		authored.entities[0]
			.audio_source
			.as_ref()
			.unwrap()
			.settings
			.occlusion
	);
	let prepared = reopened
		.prepare_build(reopened.backend.session().revision())
		.unwrap();
	let output = fixture.0.parent().unwrap().join("compiled-acoustics");
	fs::create_dir(&output).unwrap();
	let staged = compiler::stage_prepared_project(&prepared, output.to_str().unwrap()).unwrap();
	let assets = staged.path().join("assets");
	let scene = runtime::scene_io::load_data(&assets.join("scenes/main.json"))
		.unwrap()
		.data;
	assert_eq!(scene.environment.acoustics, Some(acoustics));
	assert!(
		scene.entities[0]
			.audio_source
			.as_ref()
			.unwrap()
			.settings
			.occlusion
	);
	assert!(load_catalog(&assets).unwrap().by_id(&clip.id).is_some());
	assert!(assets.join(&clip.path).is_file());
}
