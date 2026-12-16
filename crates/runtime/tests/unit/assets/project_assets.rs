use super::migration::migrate_catalog_with_budget;
use super::*;

struct Fixture(PathBuf);

#[test]
fn prefab_variant_inherits_current_base_and_reverts_explicit_properties() {
	use engine_core::{
		EntityKey,
		components::NO_MESH_PATH,
		linked_prefab::{LinkedPrefabOverrideTarget, LinkedPrefabProperty, LinkedPrefabValue},
		scene_data::EntityData,
	};
	let fixture = Fixture::new();
	let root = fixture.root();
	let key = EntityKey::new("prop").unwrap();
	let mut prefab = PrefabData {
		schema_version: PrefabData::SCHEMA_VERSION,
		entities: vec![EntityData::new(key.clone(), "Base", NO_MESH_PATH).with_renderable(false)],
		gameplay: None,
		reference_slots: Default::default(),
		composition: Default::default(),
	};
	let base = prepare_prefab(&root, "base.json", &prefab)
		.unwrap()
		.publish()
		.unwrap();
	let name = LinkedPrefabOverrideTarget {
		source_entity: key.clone(),
		property: LinkedPrefabProperty::Name,
	};
	let position = LinkedPrefabOverrideTarget {
		source_entity: key,
		property: LinkedPrefabProperty::TransformPosition,
	};
	let mut middle = PrefabVariant::new(base.id.clone());
	middle
		.set_override(name.clone(), LinkedPrefabValue::Name("Middle".into()))
		.unwrap();
	let middle_asset = prepare_new_prefab_variant(&root, "middle.json", &middle)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(middle_asset.dependencies, vec![base.id.clone()]);
	let mut leaf = PrefabVariant::new(middle_asset.id.clone());
	leaf.set_override(position, LinkedPrefabValue::Vector([10.0, 0.0, 0.0]))
		.unwrap();
	let leaf_asset = prepare_new_prefab_variant(&root, "leaf.json", &leaf)
		.unwrap()
		.publish()
		.unwrap();
	let original = load_prefab_source(&root, "leaf.json").unwrap();
	assert_eq!(original.prefab.entities[0].name, "Middle");
	assert_eq!(
		original.prefab.entities[0].transform.position,
		[10.0, 0.0, 0.0]
	);
	assert_eq!(
		original.variant.unwrap().inherited.entities[0]
			.transform
			.position,
		[0.0; 3]
	);
	assert!(prepare_new_prefab_variant(&root, "middle.json", &leaf).is_err());
	assert!(prepare_prefab(&root, "middle.json", &prefab).is_err());
	assert!(prepare_prefab_variant(&root, "base.json", &leaf).is_err());

	prefab.entities[0].name = "Updated base".into();
	prefab.entities[0].transform.position = [1.0, 2.0, 3.0];
	prefab.entities[0].transform.scale = [2.0; 3];
	prepare_prefab(&root, "base.json", &prefab)
		.unwrap()
		.publish()
		.unwrap();
	prepare_move(&root, &base.id, "renamed.json")
		.unwrap()
		.publish()
		.unwrap();
	let updated = load_prefab_source(&root, "leaf.json").unwrap();
	assert_eq!(updated.source_id.as_ref(), Some(&leaf_asset.id));
	assert_eq!(updated.file_fingerprint, original.file_fingerprint);
	assert_ne!(updated.fingerprint, original.fingerprint);
	assert_eq!(updated.prefab.entities[0].name, "Middle");
	assert_eq!(updated.prefab.entities[0].transform.scale, [2.0; 3]);
	assert_eq!(
		updated.prefab.entities[0].transform.position,
		[10.0, 0.0, 0.0]
	);
	assert_eq!(
		load_prefab_source(&root, "middle.json")
			.unwrap()
			.variant
			.unwrap()
			.base_path,
		"renamed.json"
	);

	let catalog_before = fs::read(root.join(CATALOG_FILE)).unwrap();
	let middle_before = fs::read(root.join("middle.json")).unwrap();
	let cycle = PrefabVariant::new(leaf_asset.id);
	let error = prepare_prefab_variant(&root, "middle.json", &cycle)
		.err()
		.unwrap();
	assert!(error.contains("Cyclic prefab variant"), "{error}");
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog_before);
	assert_eq!(fs::read(root.join("middle.json")).unwrap(), middle_before);

	assert!(middle.revert_override(&name));
	let saved = prepare_prefab_variant(&root, "middle.json", &middle)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(saved.id, middle_asset.id);
	let reverted = load_prefab_source(&root, "leaf.json").unwrap();
	assert_eq!(reverted.prefab.entities[0].name, "Updated base");
	assert_eq!(
		reverted.prefab.entities[0].transform.position,
		[10.0, 0.0, 0.0]
	);
}

#[test]
fn picker_reimport_reads_only_the_granted_path_and_keeps_the_approved_bytes() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let source = fixture
		.source("picked.glb", "Mesh", 1.0)
		.canonicalize()
		.unwrap();
	let alias = root.join("../picked.glb");
	assert_eq!(fs::canonicalize(&alias).unwrap(), source);
	assert!(prepare_picked_glb_import(&root, &alias, "model.glb").is_err());
	let imported = prepare_picked_glb_import(&root, &source, "model.glb")
		.unwrap()
		.publish()
		.unwrap();
	let catalog = fs::read(root.join(CATALOG_FILE)).unwrap();
	let prepare = |path: &Path| {
		prepare_picked_glb_reimport(
			&root,
			&imported.id,
			path,
			&imported.fingerprint,
			&HashSet::new(),
			&HashSet::new(),
		)
	};
	assert!(prepare(&alias).is_err());
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog);
	let replacement = glb("Mesh", 2.0);
	fs::write(&source, &replacement).unwrap();
	let reviewed = prepare(&source).unwrap();
	reviewed
		.validate_reviewed_glb_source(&source, "model.glb")
		.unwrap();
	fs::write(&source, glb("Mesh", 3.0)).unwrap();
	let updated = reviewed.publish().unwrap();
	assert_eq!(updated.id, imported.id);
	assert_eq!(updated.fingerprint, fingerprint(&replacement));
	assert_eq!(fs::read(root.join("model.glb")).unwrap(), replacement);
}

#[cfg(unix)]
#[test]
fn picker_reimport_rejects_a_redirected_parent_directory() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let folder = fixture.0.join("picked");
	fs::create_dir(&folder).unwrap();
	let path = fixture
		.source("picked/model.glb", "Mesh", 1.0)
		.canonicalize()
		.unwrap();
	let imported = prepare_picked_glb_import(&root, &path, "model.glb")
		.unwrap()
		.publish()
		.unwrap();
	let catalog = fs::read(root.join(CATALOG_FILE)).unwrap();
	let moved = fixture.0.join("other");
	fs::rename(&folder, &moved).unwrap();
	std::os::unix::fs::symlink(&moved, &folder).unwrap();
	assert!(
		prepare_picked_glb_reimport(
			&root,
			&imported.id,
			&path,
			&imported.fingerprint,
			&HashSet::new(),
			&HashSet::new(),
		)
		.is_err()
	);
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog);
}

#[test]
fn reviewed_reimport_requires_the_same_destination_and_unique_recorded_source() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let source = fixture.source("source.glb", "Mesh", 1.0).canonicalize().unwrap();
	let replacement = fixture.source("replacement.glb", "Mesh", 1.0).canonicalize().unwrap();
	assert_eq!(fs::read(&source).unwrap(), fs::read(&replacement).unwrap());
	let imported = prepare_import(&root, &source, "model.glb").unwrap().publish().unwrap();

	let prepare = || prepare_reimport(&root, &imported.id, Some(&source), &imported.fingerprint, &HashSet::new()).unwrap();
	let approved = prepare();
	assert!(approved.validate_reviewed_glb_source(&source, "model.glb").is_ok());
	drop(approved);

	prepare_move(&root, &imported.id, "moved.glb").unwrap().publish().unwrap();
	let moved = prepare();
	assert!(moved.validate_reviewed_glb_source(&source, "model.glb").unwrap_err().contains("destination changed"));
	assert!(moved.validate_reviewed_glb_source(&source, "moved.glb").is_ok());
	drop(moved);

	prepare_reimport(&root, &imported.id, Some(&replacement), &imported.fingerprint, &HashSet::new())
		.unwrap().publish().unwrap();
	assert!(prepare().validate_reviewed_glb_source(&source, "moved.glb").unwrap_err().contains("source assignment changed"));

	let other = prepare_import(&root, &replacement, "other.glb").unwrap().publish().unwrap();
	assert_ne!(other.id, imported.id);
	let ambiguous = prepare_reimport(&root, &imported.id, Some(&replacement), &imported.fingerprint, &HashSet::new()).unwrap();
	assert!(ambiguous.validate_reviewed_glb_source(&replacement, "moved.glb").unwrap_err().contains("source assignment changed"));
}

#[test]
fn static_glb_pack_review_publishes_all_models_with_their_prepared_ids() {
	let fixture = Fixture::new();
	let root = fixture.root();
	fs::create_dir(root.join("props")).unwrap();
	let first = fixture
		.source("first.glb", "First", 1.0)
		.canonicalize()
		.unwrap();
	let second = fixture
		.source("second.glb", "Second", 2.0)
		.canonicalize()
		.unwrap();
	let existing = prepare_import(&root, &first, "existing.glb")
		.unwrap()
		.publish()
		.unwrap();
	let catalog_before = fs::read(root.join(CATALOG_FILE)).unwrap();
	let preset = StaticGlbPackPreset {
		destination_folder: "props".into(),
		name_prefix: "pack_".into(),
	};
	let review = review_static_glb_pack(&root, &[first.clone(), second.clone()], &preset).unwrap();
	assert_eq!(review.files.len(), 2);
	assert_eq!(review.files[0].source_name, "first.glb");
	assert_eq!(review.files[0].destination_path, "props/pack_first.glb");
	assert!(
		review
			.files
			.iter()
			.all(|row| row.error.is_none() && row.mesh_count == Some(1))
	);
	let prepared = review.plan.unwrap().prepare().unwrap();
	let reviewed_assets: Vec<_> = prepared.entries().cloned().collect();
	assert_eq!(fs::read_dir(root.join("props")).unwrap().count(), 0);
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog_before);
	assert_eq!(prepared.publish().unwrap(), reviewed_assets);
	let catalog = load_catalog(&root).unwrap();
	assert_eq!(catalog.assets.len(), 3);
	assert_eq!(catalog.by_id(&existing.id), Some(&existing));
	for (asset, source) in reviewed_assets.iter().zip([first, second]) {
		assert_eq!(catalog.by_id(&asset.id), Some(asset));
		assert!(asset.meshes[0].identity.is_some());
		assert_eq!(
			fs::read(root.join(&asset.path)).unwrap(),
			fs::read(source).unwrap()
		);
	}
}

#[test]
fn static_glb_pack_preview_reports_invalid_and_duplicate_files_without_writes() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let first = fixture
		.source("first.glb", "First", 1.0)
		.canonicalize()
		.unwrap();
	let existing = prepare_import(&root, &first, "reserved.glb")
		.unwrap()
		.publish()
		.unwrap();
	prepare_move(&root, &existing.id, "existing.glb")
		.unwrap()
		.publish()
		.unwrap();
	let catalog_before = fs::read(root.join(CATALOG_FILE)).unwrap();
	let invalid = fixture.0.join("invalid.glb");
	fs::write(&invalid, b"not glb").unwrap();
	let reserved = fixture
		.source("RESERVED.glb", "Alias", 3.0)
		.canonicalize()
		.unwrap();
	fs::create_dir(fixture.0.join("duplicate")).unwrap();
	let duplicate = fixture
		.source("duplicate/FIRST.glb", "Duplicate", 2.0)
		.canonicalize()
		.unwrap();
	let preset = StaticGlbPackPreset {
		destination_folder: String::new(),
		name_prefix: String::new(),
	};
	let review = review_static_glb_pack(
		&root,
		&[first.clone(), invalid.canonicalize().unwrap()],
		&preset,
	)
	.unwrap();
	assert!(review.plan.is_none());
	assert!(review.files[0].error.is_none());
	assert!(
		review.files[1]
			.error
			.as_deref()
			.unwrap()
			.contains("binary .glb")
	);
	let review = review_static_glb_pack(&root, &[first, duplicate, reserved], &preset).unwrap();
	assert!(review.plan.is_none());
	assert!(
		review.files[..2].iter().all(|row| row
			.error
			.as_deref()
			.unwrap()
			.contains("one selected file"))
	);
	assert!(
		review.files[2]
			.error
			.as_deref()
			.unwrap()
			.contains("historical alias")
	);
	assert!(!root.join("first.glb").exists());
	assert!(!root.join("invalid.glb").exists());
	assert!(!root.join("RESERVED.glb").exists());
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog_before);
}

#[test]
fn static_glb_pack_rejects_changed_sources_and_rolls_back_on_late_collision() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let first = fixture
		.source("first.glb", "First", 1.0)
		.canonicalize()
		.unwrap();
	let second = fixture
		.source("second.glb", "Second", 2.0)
		.canonicalize()
		.unwrap();
	let sources = [first.clone(), second.clone()];
	let preset = StaticGlbPackPreset {
		destination_folder: String::new(),
		name_prefix: String::new(),
	};
	let reviewed = review_static_glb_pack(&root, &sources, &preset)
		.unwrap()
		.plan
		.unwrap();
	fixture.source("second.glb", "Second", 4.0);
	assert!(
		reviewed
			.prepare()
			.err()
			.unwrap()
			.contains("source changed after review")
	);
	assert!(!root.join("first.glb").exists());
	assert!(!root.join(CATALOG_FILE).exists());

	let prepared = review_static_glb_pack(&root, &sources, &preset)
		.unwrap()
		.plan
		.unwrap()
		.prepare()
		.unwrap();
	fs::write(root.join("second.glb"), b"occupant").unwrap();
	assert!(prepared.publish().is_err());
	assert!(!root.join("first.glb").exists());
	assert!(!root.join(CATALOG_FILE).exists());
	assert_eq!(fs::read(root.join("second.glb")).unwrap(), b"occupant");
}

#[test]
fn audio_clip_reopens_and_moves_with_its_identity_and_duration() {
	let fixture = Fixture::new();
	let wave = include_bytes!("../../../../../projects/cinder-oath/assets/audio/blade-hit.wav");
	let source = fixture.0.join("bell.WAV");
	fs::write(&source, wave).unwrap();
	let root = fixture.root();
	let pending = prepare_audio_clip_import(&root, &source, "bell.wav").unwrap();
	assert!(!root.join("bell.wav").exists());
	assert!(!root.join(CATALOG_FILE).exists());
	let id = pending.publish().unwrap().id;
	let reloaded = load_catalog(&root).unwrap();
	let audio = reloaded.by_id(&id).unwrap();
	let clip = load_audio_clip(&root, audio).unwrap();
	assert_eq!(audio.kind, AssetKind::AudioClip);
	assert_eq!(clip.info().sample_rate_hz, 16_000);
	assert_eq!(clip.info().channels, 1);
	assert_eq!(clip.info().frames, (wave.len() as u32 - 44) / 2);
	assert_eq!(clip.pcm_bytes(), &wave[44..]);
	assert!(prepare_move(&root, &id, "bell.mp3").is_err());
	let moved = prepare_move(&root, &id, "door-bell.wav")
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(moved.id, id);
	assert_eq!(moved.revision, 2);
	assert_eq!(moved.aliases, vec!["bell.wav"]);
	assert!(!root.join("bell.wav").exists());
	assert_eq!(
		load_catalog(&root).unwrap().by_id(&id).unwrap().path,
		"door-bell.wav"
	);
	let after_move = load_audio_clip(&root, &moved).unwrap();
	assert_eq!(after_move.info(), clip.info());
	assert_eq!(after_move.wav_bytes(), wave);
	let mut modified = wave.to_vec();
	modified[44] ^= 1;
	fs::write(root.join("door-bell.wav"), modified).unwrap();
	assert!(
		load_audio_clip(&root, &moved)
			.unwrap_err()
			.contains("changed outside")
	);
	assert!(prepare_move(&root, &id, "changed.wav").is_err());
}

#[test]
fn invalid_audio_clip_import_does_not_publish_files_or_catalog() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let valid = include_bytes!("../../../../../projects/cinder-oath/assets/audio/blade-hit.wav");
	let source = fixture.0.join("source.wav");
	let wrong_extension = fixture.0.join("source.mp3");
	fs::write(&source, valid).unwrap();
	fs::write(&wrong_extension, valid).unwrap();
	assert!(prepare_audio_clip_import(&root, &source, "../escaped.wav").is_err());
	assert!(prepare_audio_clip_import(&root, &source, "bad.mp3").is_err());
	assert!(prepare_audio_clip_import(&root, &wrong_extension, "clip.wav").is_err());
	fs::write(&source, &valid[..valid.len() - 1]).unwrap();
	assert!(prepare_audio_clip_import(&root, &source, "clip.wav").is_err());
	let large = fs::File::create(&source).unwrap();
	large
		.set_len(engine_core::audio_clip::MAX_AUDIO_CLIP_WAV_BYTES as u64 + 1)
		.unwrap();
	drop(large);
	assert!(prepare_audio_clip_import(&root, &source, "clip.wav").is_err());
	assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}
impl Fixture {
	fn new() -> Self {
		let path = std::env::temp_dir().join(format!(
			"engine-asset-tests-{}",
			AssetId::generate().as_str()
		));
		fs::create_dir(&path).unwrap();
		fs::create_dir(path.join("assets")).unwrap();
		Self(path)
	}
	fn root(&self) -> PathBuf {
		self.0.join("assets")
	}
	fn source(&self, name: &str, mesh_name: &str, extent: f32) -> PathBuf {
		let path = self.0.join(name);
		fs::write(&path, glb(mesh_name, extent)).unwrap();
		path
	}
}
impl Drop for Fixture {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}
fn glb(name: &str, extent: f32) -> Vec<u8> {
	let json = serde_json::json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":42}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[extent,extent,0]},{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}],"meshes":[{"name":name,"primitives":[{"attributes":{"POSITION":0},"indices":1,"mode":4}]}],"nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0});
	let mut json = json.to_string().into_bytes();
	while !json.len().is_multiple_of(4) {
		json.push(b' ');
	}
	let mut data = Vec::new();
	for value in [0f32, 0., 0., extent, 0., 0., 0., extent, 0.] {
		data.extend_from_slice(&value.to_le_bytes());
	}
	for index in [0u16, 1, 2] {
		data.extend_from_slice(&index.to_le_bytes());
	}
	while !data.len().is_multiple_of(4) {
		data.push(0);
	}
	let mut bytes = b"glTF".to_vec();
	bytes.extend_from_slice(&2u32.to_le_bytes());
	bytes.extend_from_slice(&((28 + json.len() + data.len()) as u32).to_le_bytes());
	bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
	bytes.extend_from_slice(b"JSON");
	bytes.extend_from_slice(&json);
	bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
	bytes.extend_from_slice(b"BIN\0");
	bytes.extend_from_slice(&data);
	bytes
}
fn changed_json(bytes: &[u8], change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
	let size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
	let mut value = serde_json::from_slice(&bytes[20..20 + size]).unwrap();
	change(&mut value);
	let mut json = serde_json::to_vec(&value).unwrap();
	while !json.len().is_multiple_of(4) {
		json.push(b' ');
	}
	let tail = &bytes[20 + size..];
	let mut result = bytes[..8].to_vec();
	result.extend_from_slice(&((20 + json.len() + tail.len()) as u32).to_le_bytes());
	result.extend_from_slice(&(json.len() as u32).to_le_bytes());
	result.extend_from_slice(b"JSON");
	result.extend_from_slice(&json);
	result.extend_from_slice(tail);
	result
}
#[test]
fn exclusive_publication_never_overwrites_an_occupied_target() {
	let f = Fixture::new();
	let source = f.0.join("source");
	let target = f.0.join("target");
	fs::write(&source, b"new").unwrap();
	fs::write(&target, b"original").unwrap();
	assert!(install_new(&source, &target).is_err());
	assert_eq!(fs::read(&target).unwrap(), b"original");
	assert_eq!(fs::read(&source).unwrap(), b"new");
}
#[test]
fn import_move_and_reopen_preserve_identity_and_legacy_aliases() {
	let f = Fixture::new();
	let source = f.source("source.glb", "Triangle", 1.);
	let root = f.root();
	let prepared = prepare_import(&root, &source, "Ä.glb").unwrap();
	let temp = prepared.candidate_path().to_path_buf();
	assert!(!root.join("Ä.glb").exists());
	let imported = prepared.publish().unwrap();
	assert!(!temp.exists());
	assert_eq!(
		fs::read(root.join("Ä.glb")).unwrap(),
		fs::read(&source).unwrap()
	);
	let moved = prepare_move(&root, &imported.id, "moved.glb")
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(moved.id, imported.id);
	assert!(!root.join("Ä.glb").exists());
	assert!(root.join("moved.glb").exists());
	assert_eq!(
		load_catalog(&root).unwrap().by_path("ä.glb").unwrap().id,
		imported.id
	);
	let reference = AssetRef::new("ä.glb", Some(0)).unwrap();
	let resolved = resolve_asset(&root, &reference).unwrap();
	assert_eq!(resolved.path, "moved.glb");
	assert_eq!(resolved.asset_id, Some(imported.id.clone()));
	assert!(prepare_import(&root, &source, "ä.glb").is_err());
}
#[test]
fn reimport_is_compatible_and_rolls_back_asset_and_catalog_on_publication_failure() {
	let f = Fixture::new();
	let source = f.source("source.glb", "Triangle", 1.);
	let root = f.root();
	let old = prepare_import(&root, &source, "model.glb")
		.unwrap()
		.publish()
		.unwrap();
	let before = fs::read(root.join("model.glb")).unwrap();
	let catalog_before = fs::read(root.join(CATALOG_FILE)).unwrap();
	assert_eq!(old.source_path.as_deref(), source.to_str());
	assert!(prepare_reimport(&root, &old.id, None, &old.fingerprint, &HashSet::new()).is_err());
	let incompatible = f.source("incompatible.glb", "Renamed", 2.);
	let used = HashSet::from([0]);
	assert!(
		prepare_reimport(&root, &old.id, Some(&incompatible), &old.fingerprint, &used).is_err()
	);
	assert_eq!(fs::read(root.join("model.glb")).unwrap(), before);
	let replacement = f.source("replacement.glb", "Triangle", 2.);
	let candidate =
		prepare_reimport(&root, &old.id, Some(&replacement), &old.fingerprint, &used).unwrap();
	let mut calls = 0;
	let error = candidate
		.publish_with(|source, target| {
			calls += 1;
			if calls == 2 {
				Err("injected catalog publication failure".into())
			} else {
				install_new(source, target)
			}
		})
		.unwrap_err();
	assert!(error.contains("injected"));
	assert_eq!(fs::read(root.join("model.glb")).unwrap(), before);
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog_before);
	let next = prepare_reimport(&root, &old.id, Some(&replacement), &old.fingerprint, &used)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(next.id, old.id);
	assert_eq!(next.revision, 2);
	assert_ne!(next.fingerprint, old.fingerprint);
	assert_eq!(
		fs::read(root.join("model.glb")).unwrap(),
		fs::read(replacement).unwrap()
	);
}
#[test]
fn stable_mesh_reimport_follows_ids_and_rejects_retargeting_legacy_slots() {
	let f = Fixture::new();
	let root = f.root();
	let source = f.0.join("first.glb");
	let replacement = f.0.join("second.glb");
	let assign_stable_keys = |value: &mut serde_json::Value, keys: [&str; 2]| {
		let mesh = value["meshes"][0].clone();
		value["meshes"] = serde_json::Value::Array(
			keys.into_iter()
				.map(|key| {
					let mut mesh = mesh.clone();
					mesh["extras"]["game_engine_mesh_id"] = serde_json::json!(key);
					mesh
				})
				.collect(),
		);
	};
	fs::write(
		&source,
		changed_json(&glb("Piece", 1.), |value| {
			assign_stable_keys(value, ["hull", "cap"]);
		}),
	)
	.unwrap();
	let first = prepare_import(&root, &source, "model.glb")
		.unwrap()
		.publish()
		.unwrap();
	let hull = &first.meshes[0].identity.as_ref().unwrap().id;
	let cap = &first.meshes[1].identity.as_ref().unwrap().id;

	fs::write(
		&replacement,
		changed_json(&glb("Renamed", 2.), |value| {
			assign_stable_keys(value, ["hull", "cap"]);
		}),
	)
	.unwrap();
	let edited = prepare_reimport(
		&root,
		&first.id,
		Some(&replacement),
		&first.fingerprint,
		&HashSet::from([0, 1]),
	)
	.unwrap()
	.publish()
	.unwrap();
	assert_eq!(edited.mesh_by_id(hull).unwrap().index, 0);
	assert_eq!(edited.mesh_by_id(cap).unwrap().index, 1);
	let before = fs::read(root.join("model.glb")).unwrap();
	let catalog_before = fs::read(root.join(CATALOG_FILE)).unwrap();

	fs::write(
		&replacement,
		changed_json(&glb("Reordered", 3.), |value| {
			assign_stable_keys(value, ["cap", "hull"]);
		}),
	)
	.unwrap();
	let rejected = prepare_reimport(
		&root,
		&first.id,
		Some(&replacement),
		&edited.fingerprint,
		&HashSet::from([0]),
	);
	assert!(rejected.err().unwrap().contains("referenced mesh 0"));
	assert_eq!(fs::read(root.join("model.glb")).unwrap(), before);
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog_before);

	let stable_usage = HashSet::from([hull.clone()]);
	let reordered = prepare_reimport_with_references(
		&root,
		&first.id,
		Some(&replacement),
		&edited.fingerprint,
		&HashSet::new(),
		&stable_usage,
	)
	.unwrap()
	.publish()
	.unwrap();
	let current = load_catalog(&root).unwrap();
	assert_eq!(current.by_id(&first.id), Some(&reordered));
	assert_eq!(reordered.mesh_by_id(hull).unwrap().index, 1);
	assert_eq!(reordered.mesh_by_id(cap).unwrap().index, 0);
	let legacy = AssetRef::new("model.glb", Some(0)).unwrap();
	let stable = AssetRef::new("old-path.glb", Some(0))
		.unwrap()
		.with_asset_id(Some(first.id.clone()))
		.with_mesh_id(Some(hull.clone()));
	assert_eq!(resolve_asset(&root, &legacy).unwrap().mesh_index, Some(0));
	let resolved = resolve_asset(&root, &stable).unwrap();
	assert_eq!(resolved.mesh_index, Some(1));
	assert_eq!(resolved.mesh_id.as_ref(), Some(hull));
	assert_eq!(resolved.path, "model.glb");

	let before = fs::read(root.join("model.glb")).unwrap();
	let catalog_before = fs::read(root.join(CATALOG_FILE)).unwrap();
	fs::write(
		&replacement,
		changed_json(&glb("Only cap", 3.), |value| {
			value["meshes"][0]["extras"]["game_engine_mesh_id"] = serde_json::json!("cap");
		}),
	)
	.unwrap();
	let rejected = prepare_reimport_with_references(
		&root,
		&first.id,
		Some(&replacement),
		&reordered.fingerprint,
		&HashSet::new(),
		&stable_usage,
	);
	assert!(rejected.err().unwrap().contains("referenced mesh identity"));
	assert_eq!(fs::read(root.join("model.glb")).unwrap(), before);
	assert_eq!(fs::read(root.join(CATALOG_FILE)).unwrap(), catalog_before);
}

#[test]
fn changed_multimesh_reimport_rejects_duplicate_untagged_meshes_and_exporter_keys() {
	let f = Fixture::new();
	let root = f.root();
	let source = f.0.join("first.glb");
	let replacement = f.0.join("second.glb");
	let glb_mesh = || serde_json::json!({"name":"Piece","primitives":[{"attributes":{"POSITION":0},"indices":1,"mode":4}]});
	let anonymous = |version: &str| {
		changed_json(&glb("Piece", 1.), |value| {
			value["asset"]["generator"] = serde_json::json!(version);
			value["meshes"].as_array_mut().unwrap().push(glb_mesh());
		})
	};
	fs::write(&source, anonymous("one")).unwrap();
	let first = prepare_import(&root, &source, "model.glb")
		.unwrap()
		.publish()
		.unwrap();
	fs::write(&replacement, anonymous("two")).unwrap();
	let used = HashSet::from([0]);
	assert!(
		prepare_reimport(
			&root,
			&first.id,
			Some(&replacement),
			&first.fingerprint,
			&used
		)
		.is_err()
	);
	assert_eq!(
		fs::read(root.join("model.glb")).unwrap(),
		fs::read(&source).unwrap()
	);
	fs::write(
		&replacement,
		changed_json(&anonymous("duplicate"), |value| {
			for model in value["meshes"].as_array_mut().unwrap() {
				model["extras"]["game_engine_mesh_id"] = serde_json::json!("duplicate");
			}
		}),
	)
	.unwrap();
	let rejected = prepare_reimport(
		&root,
		&first.id,
		Some(&replacement),
		&first.fingerprint,
		&HashSet::new(),
	);
	assert!(
		rejected
			.err()
			.unwrap()
			.contains("duplicates extras.game_engine_mesh_id")
	);
}

#[test]
fn legacy_catalog_reopen_keeps_numeric_meshes_until_explicit_reimport() {
	let f = Fixture::new();
	let root = f.root();
	let source = f.source("source.glb", "Legacy", 1.);
	let original = prepare_import(&root, &source, "legacy.glb")
		.unwrap()
		.publish()
		.unwrap();
	let mut old_catalog = load_catalog(&root).unwrap();
	old_catalog.assets[0].meshes[0].identity = None;
	fs::write(root.join(CATALOG_FILE), old_catalog.to_json().unwrap()).unwrap();
	assert!(
		load_catalog(&root).unwrap().assets[0].meshes[0]
			.identity
			.is_none()
	);

	assert_eq!(migrate_catalog(&root).unwrap(), old_catalog);
	let reimported = prepare_reimport(
		&root,
		&original.id,
		Some(&source),
		&original.fingerprint,
		&HashSet::from([0]),
	)
	.unwrap()
	.publish()
	.unwrap();
	let mesh = reimported.meshes[0].identity.as_ref().unwrap();
	assert_eq!(
		mesh.geometry_sha256,
		original.meshes[0]
			.identity
			.as_ref()
			.unwrap()
			.geometry_sha256
	);
	assert_eq!(
		migrate_catalog(&root).unwrap().by_id(&original.id),
		Some(&reimported)
	);
	assert_eq!(
		fs::read(root.join("legacy.glb")).unwrap(),
		fs::read(&source).unwrap()
	);
	assert_eq!(
		resolve_asset(&root, &AssetRef::new("legacy.glb", Some(0)).unwrap())
			.unwrap()
			.mesh_index,
		Some(0)
	);
}

#[test]
fn stale_candidate_conflicts_and_invalid_source_leave_authored_assets_untouched() {
	let f = Fixture::new();
	let source = f.source("source.glb", "Triangle", 1.);
	let root = f.root();
	let pending = prepare_import(&root, &source, "model.glb").unwrap();
	fs::write(root.join("model.glb"), b"concurrent writer").unwrap();
	assert!(pending.publish().is_err());
	assert_eq!(
		fs::read(root.join("model.glb")).unwrap(),
		b"concurrent writer"
	);
	assert!(!root.join(CATALOG_FILE).exists());
	fs::remove_file(root.join("model.glb")).unwrap();
	fs::write(&source, b"not a GLB").unwrap();
	assert!(prepare_import(&root, &source, "model.glb").is_err());
	let files = fs::read_dir(&root)
		.unwrap()
		.map(|entry| entry.unwrap().file_name())
		.collect::<Vec<_>>();
	assert_eq!(files, [catalog_lock::CATALOG_LOCK]);
	let source = f.source("valid.glb", "Triangle", 1.);
	let first = prepare_import(&root, &source, "one.glb").unwrap();
	let abandoned = first.candidate_path().to_owned();
	drop(first);
	assert!(!abandoned.exists());
	let stale = prepare_import(&root, &source, "one.glb").unwrap();
	prepare_import(&root, &source, "two.glb")
		.unwrap()
		.publish()
		.unwrap();
	assert!(stale.publish().is_err());
	assert!(!root.join("one.glb").exists());
	assert!(root.join("two.glb").exists());
}
#[test]
fn migration_ignores_registered_scenes_and_camera_component_scene_files() {
	use engine_core::scene_catalog::{SceneCatalog, SceneDescriptor, SceneId};

	let f = Fixture::new();
	let root = f.root();
	let component_scene = r#"{"schema_version":1,"bindings":{},"entities":[],"default_game_camera":"camera","lights":[]}"#;
	fs::write(root.join("component-camera.json"), component_scene).unwrap();
	fs::write(
		root.join("registered-scene.json"),
		r#"{"schema_version":1,"bindings":{},"entities":[]}"#,
	)
	.unwrap();
	let mut scenes = SceneCatalog::default();
	scenes
		.insert(
			SceneDescriptor::new(SceneId::new("main").unwrap(), "registered-scene.json").unwrap(),
		)
		.unwrap();

	let catalog = migrate_project_catalog(&root, &scenes).unwrap();
	assert!(catalog.assets.is_empty());
	assert!(!root.join(CATALOG_FILE).exists());

	fs::write(
		root.join("malformed-prefab.json"),
		r#"{"schema_version":1,"entities":[],"unexpected":true}"#,
	)
	.unwrap();
	assert!(
		migrate_project_catalog(&root, &scenes)
			.unwrap_err()
			.contains("unknown field")
	);
}

#[test]
fn migration_is_repeatable_and_prefab_catalog_retains_dependencies() {
	let f = Fixture::new();
	let root = f.root();
	fs::write(root.join("legacy.glb"), glb("Triangle", 1.)).unwrap();
	let first = migrate_catalog(&root).unwrap();
	let id = first.by_path("legacy.glb").unwrap().id.clone();
	assert_eq!(migrate_catalog(&root).unwrap(), first);
	let prefab = engine_core::editor::PrefabData {
		composition: Default::default(),
		reference_slots: Default::default(),
		schema_version: engine_core::editor::PrefabData::SCHEMA_VERSION,
		entities: vec![
			engine_core::scene_data::EntityData::new(
				engine_core::EntityKey::new("prefab-root").unwrap(),
				"Triangle",
				"legacy.glb",
			)
			.with_asset_id(Some(id.clone())),
		],
		gameplay: None,
	};
	let record = prepare_prefab(&root, "assembly.json", &prefab)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(record.kind, AssetKind::Prefab);
	assert_eq!(record.dependencies, vec![id]);
	assert_eq!(
		migrate_catalog(&root)
			.unwrap()
			.by_path("assembly.json")
			.unwrap(),
		&record
	);
	let moved = prepare_move(&root, &record.id, "renamed-assembly.json")
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(moved.id, record.id);
	assert_eq!(moved.kind, AssetKind::Prefab);
	assert_eq!(moved.dependencies, record.dependencies);
	assert_eq!(moved.aliases, vec!["assembly.json"]);
	assert!(!root.join("assembly.json").exists());
	let reopened = load_catalog(&root).unwrap();
	assert_eq!(
		reopened.by_path("assembly.json").unwrap().path,
		"renamed-assembly.json"
	);
}
#[test]
fn external_glb_validation_checks_unused_images_geometry_dependencies_and_destination_without_publication()
 {
	let f = Fixture::new();
	let root = f.root();
	let valid = glb("Triangle", 1.);
	let external = changed_json(&valid, |value| {
		value["buffers"][0]["uri"] = serde_json::json!("../outside.bin")
	});
	let unused_bad_image = changed_json(&valid, |value| {
		value["images"] = serde_json::json!([{"bufferView":0,"mimeType":"image/png"}]);
	});
	let mut nonfinite = valid.clone();
	let json_size = u32::from_le_bytes(nonfinite[12..16].try_into().unwrap()) as usize;
	nonfinite[28 + json_size..32 + json_size].copy_from_slice(&f32::NAN.to_le_bytes());
	for (name, bytes) in [
		("external.glb", external),
		("image.glb", unused_bad_image),
		("geometry.glb", nonfinite),
	] {
		let source = f.0.join(name);
		fs::write(&source, bytes).unwrap();
		assert!(
			prepare_import(&root, &source, "model.glb").is_err(),
			"accepted {name}"
		);
		assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
	}
	let source = f.source("valid.glb", "Triangle", 1.);
	for destination in [
		"../outside.glb",
		"/absolute.glb",
		"wrong.json",
		"missing/model.glb",
	] {
		assert!(prepare_import(&root, &source, destination).is_err());
	}
	assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn migration_charges_unrecognized_and_malformed_json_before_skipping_it() {
	let f = Fixture::new();
	let root = f.root();
	for (name, bytes) in [
		("ordinary.json", b"{}".as_slice()),
		("malformed.json", b"no".as_slice()),
		("other.json", b"[]".as_slice()),
	] {
		fs::write(root.join(name), bytes).unwrap();
	}
	let error = migrate_catalog_with_budget(&root, 5, None).unwrap_err();
	assert!(error.contains("source budget"));
	assert!(!root.join(CATALOG_FILE).exists());
	assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
	assert_eq!(
		migrate_catalog_with_budget(&root, 6, None).unwrap(),
		AssetCatalog::default()
	);
}
#[test]
fn authored_input_actions_keep_identity_and_guard_disk_changes() {
	use engine_core::input::InputActionMap;
	let f = Fixture::new();
	let root = f.root();
	let map = InputActionMap::starter();
	let path = "controls.input-actions.json";
	let created = prepare_input_actions(&root, path, None, &map)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(load_input_actions(&root, &created).unwrap(), map);
	assert!(prepare_input_actions(&root, path, None, &map).is_err());
	let mut edited = map.clone();
	edited.actions[2].label = "Leap".into();
	let saved = prepare_input_actions(
		&root,
		path,
		Some((&created.id, &created.fingerprint)),
		&edited,
	)
	.unwrap()
	.publish()
	.unwrap();
	assert_eq!(saved.id, created.id);
	assert!(
		prepare_input_actions(
			&root,
			path,
			Some((&created.id, &created.fingerprint)),
			&edited
		)
		.is_err()
	);
	let moved = prepare_move(&root, &created.id, "movement.input-actions.json")
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(moved.id, created.id);
	assert_eq!(load_input_actions(&root, &moved).unwrap(), edited);
	assert_eq!(
		load_catalog(&root).unwrap().by_path(path).unwrap().id,
		created.id
	);
	assert!(!root.join(path).exists());
	fs::write(root.join(&moved.path), "[malformed").unwrap();
	assert!(load_input_actions(&root, &moved).is_err());
	assert!(prepare_move(&root, &moved.id, "other.input-actions.json").is_err());
}

#[test]
fn controls_graph_asset_rejects_wrong_kind_invalid_replacements_and_changed_disk_bytes() {
	use engine_core::input::ControlGraph;
	let fixture = Fixture::new();
	let root = fixture.root();
	let path = "player.controls.json";
	let mut graph = ControlGraph::from_json(
		br#"{
		"schema_version":1,
		"nodes":[
			{"id":"walk","data":{"kind":"action","action":"move","value":"vector2"}},
			{"id":"move","data":{"kind":"move","input":"walk"}}
		]
	}"#,
	)
	.unwrap();
	let original = prepare_control_graph(&root, path, None, &graph)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(original.kind, AssetKind::ControlsGraph);
	assert_eq!(
		bridge::controls_graph::load(&root, &original).unwrap(),
		graph
	);
	assert!(prepare_control_graph(&root, path, None, &graph).is_err());
	let capture = Some((&original.id, original.fingerprint.as_str()));
	graph.schema_version = 2;
	assert!(prepare_control_graph(&root, path, capture, &graph).is_err());
	graph.schema_version = 1;
	graph.nodes.reverse();
	let updated = prepare_control_graph(&root, path, capture, &graph)
		.unwrap()
		.publish()
		.unwrap();
	assert_eq!(updated.id, original.id);
	assert_eq!(updated.revision, original.revision + 1);
	assert!(prepare_control_graph(&root, path, capture, &graph).is_err());
	assert_eq!(
		bridge::controls_graph::load(&root, &updated).unwrap(),
		graph
	);
	fs::write(root.join(path), b"{}").unwrap();
	assert!(bridge::controls_graph::load(&root, &updated).is_err());
	assert!(
		prepare_control_graph(
			&root,
			path,
			Some((&updated.id, &updated.fingerprint)),
			&graph
		)
		.is_err()
	);
}

#[test]
fn concurrent_embedded_primitive_preparations_publish_one_catalog_identity() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let bytes = glb("Built-in cube", 1.0);
	let prepare =
		|| match prepare_primitive(&root, engine_core::PrimitiveKind::Cube, &bytes).unwrap() {
			PreparedPrimitive::New(change) => *change,
			PreparedPrimitive::Existing(_) => panic!("fixture has no published primitive yet"),
		};
	let (first, second) = std::thread::scope(|scope| {
		let first = scope.spawn(prepare);
		let second = scope.spawn(prepare);
		(first.join().unwrap(), second.join().unwrap())
	});
	let candidate = second.candidate_path().to_owned();
	let destination = root.join("models/primitives/v1/cube.glb");
	assert!(!destination.exists() && !root.join(CATALOG_FILE).exists());

	let first = first.publish().unwrap();
	assert!(second.publish().unwrap_err().contains("catalog changed"));
	assert!(!candidate.exists());
	let PreparedPrimitive::Existing(reused) =
		prepare_primitive(&root, engine_core::PrimitiveKind::Cube, &bytes).unwrap()
	else {
		panic!("repeat must reuse the published primitive");
	};
	assert_eq!(first.id, reused.id);
	assert_eq!(reused.revision, 1);
	assert_eq!(reused.meshes[0].name, "Built-in cube");
	assert!(reused.source_path.is_none());
	assert_eq!(load_catalog(&root).unwrap().assets.len(), 1);
	assert_eq!(fs::read(destination).unwrap(), bytes);
}

#[test]
fn embedded_primitives_respect_user_files_and_reject_invalid_models() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let bytes = glb("Built-in cube", 1.0);
	let kind = engine_core::PrimitiveKind::Cube;
	assert!(prepare_primitive(&root, kind, b"glTF truncated").is_err());
	assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
	let destination = root.join("models/primitives/v1/cube.glb");
	fs::create_dir_all(destination.parent().unwrap()).unwrap();
	let user_bytes = glb("User cube", 3.0);
	fs::write(&destination, &user_bytes).unwrap();
	let error = prepare_primitive(&root, kind, &bytes).err().unwrap();
	assert!(error.contains("already exists"));
	assert!(!root.join(CATALOG_FILE).exists());
	assert_eq!(fs::read(&destination).unwrap(), user_bytes);

	fs::remove_file(&destination).unwrap();
	let PreparedPrimitive::New(change) = prepare_primitive(&root, kind, &bytes).unwrap() else {
		panic!("primitive must use the unoccupied destination");
	};
	let asset = change.publish().unwrap();
	let mut changed = bytes.clone();
	*changed.last_mut().unwrap() ^= 1;
	fs::write(&destination, &changed).unwrap();
	assert!(prepare_primitive(&root, kind, &bytes).is_err());
	assert_eq!(fs::read(&destination).unwrap(), changed);
	assert_eq!(
		load_catalog(&root)
			.unwrap()
			.by_path(&asset.path)
			.unwrap()
			.id,
		asset.id
	);
}

#[cfg(unix)]
#[test]
fn embedded_primitive_does_not_follow_a_linked_parent() {
	let fixture = Fixture::new();
	let root = fixture.root();
	let outside = fixture.0.join("outside");
	fs::create_dir(&outside).unwrap();
	std::os::unix::fs::symlink(&outside, root.join("models")).unwrap();
	let bytes = glb("Built-in cube", 1.0);
	assert!(prepare_primitive(&root, engine_core::PrimitiveKind::Cube, &bytes).is_err());
	assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
	assert!(!root.join(CATALOG_FILE).exists());
}
