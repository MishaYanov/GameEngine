use super::*;
use std::io::Write;

#[test]
fn counting_and_buffered_writers_reserve_the_same_newline_byte() {
	let mut count = SceneJsonWriter::new(std::io::sink());
	let mut buffered = SceneJsonWriter::new(Vec::new());
	count.bytes = MAX_SCENE_BYTES - 2;
	buffered.bytes = MAX_SCENE_BYTES - 2;
	for writer in [&mut count as &mut dyn Write, &mut buffered] {
		writer.write_all(b"a").unwrap();
		assert_eq!(
			writer.write_all(b"b").unwrap_err().to_string(),
			"Scene JSON exceeds the 32 MiB size limit"
		);
	}
	assert_eq!(count.bytes, MAX_SCENE_BYTES - 1);
	assert_eq!(buffered.bytes, count.bytes);
	assert_eq!(buffered.output, b"a");
}

#[test]
fn pretty_writes_enforce_their_budget_and_reject_invalid_content_before_output() {
	let mut scene = SceneData {
		schema_version: CURRENT_SCHEMA_VERSION,
		bindings: BTreeMap::new(),
		entities: vec![],
		camera: CameraData::default(),
		default_game_camera: None,
		environment: SceneEnvironment::default(),
		navigation: None,
		lights: vec![],
		organization: SceneOrganization::default(),
	};
	let size = scene.serialized_size().unwrap();
	assert_eq!(size, scene.to_json().unwrap().len());

	// Leave one byte too little for pretty output once the newline is reserved.
	let mut limited = SceneJsonWriter::new(std::io::sink());
	limited.bytes = MAX_SCENE_BYTES - size;
	assert_eq!(
		scene.write_json(limited).err().as_deref(),
		Some("Failed to serialize scene: Scene JSON exceeds the 32 MiB size limit")
	);

	scene.default_game_camera = Some(EntityKey::new("missing").unwrap());
	let expected = scene.validate().unwrap_err();
	let mut output = Vec::new();
	assert_eq!(scene.write_json(&mut output).err(), Some(expected.clone()));
	assert!(output.is_empty());
	assert_eq!(scene.serialized_size().unwrap_err(), expected);
}
