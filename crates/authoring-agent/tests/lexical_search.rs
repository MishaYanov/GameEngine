use authoring_agent::{
	CorpusId,
	knowledge::{
		ApprovedSource, Compatibility, CorpusManifest, ExactAsset, ExactAssetLookup,
		KnowledgeIndex, SearchScope, lexical_search, search_with_exact_asset,
	},
};
use std::{
	fs,
	path::{Path, PathBuf},
	sync::atomic::{AtomicU64, Ordering},
};
const CUBE: &str = "95000000-0000-4000-8000-000000000001";
static NEXT_SCRATCH: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);
impl Scratch {
	fn new() -> Self {
		let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
			"agent-lexical-{}-{}",
			std::process::id(),
			NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed)
		));
		fs::create_dir(&path).unwrap();
		Self(path)
	}
}
impl Drop for Scratch {
	fn drop(&mut self) {
		if self
			.0
			.canonicalize()
			.is_ok_and(|resolved| resolved == self.0)
		{
			let _ = fs::remove_dir_all(&self.0);
		}
	}
}

struct Assets;
impl ExactAssetLookup for Assets {
	fn find_exact(&self, project_id: &str, id: &str) -> Option<ExactAsset> {
		(project_id == "alpha" && id == CUBE).then(|| ExactAsset {
			project_id: project_id.into(),
			id: id.into(),
			label: "Workshop Cube".into(),
			relative_path: "models/cube.glb".into(),
		})
	}
}

#[test]
fn exact_ids_and_ranked_current_citations_stay_distinct() {
	let root = Scratch::new();
	let engine = root.0.join("engine");
	let alpha = root.0.join("alpha");
	let beta = root.0.join("beta");
	for path in [&engine, &alpha, &beta] {
		fs::create_dir(path).unwrap();
	}
	fs::write(
		engine.join("physics.md"),
		"# Enable Gravity\nAdd a Box Collider and enable gravity in Physics.\n",
	)
	.unwrap();
	fs::write(
		engine.join("overview.md"),
		"# Editor Overview\nThe workspace includes gravity configuration.\n",
	)
	.unwrap();
	fs::write(
		alpha.join("props.json"),
		format!("Workshop Cube catalog identifier {CUBE}."),
	)
	.unwrap();
	fs::write(
		beta.join("props.json"),
		"Foreign project enables gravity on Ocean props.",
	)
	.unwrap();
	let manifest = |version, id, path| {
		CorpusManifest::new(
			Compatibility::new(version, 1),
			&engine,
			Some((id, path)),
			vec![
				ApprovedSource::new(CorpusId::EngineHelp, "physics", "physics.md").unwrap(),
				ApprovedSource::new(CorpusId::EngineHelp, "overview", "overview.md").unwrap(),
				ApprovedSource::new(CorpusId::ActiveProject, "props", "props.json").unwrap(),
			],
		)
		.unwrap()
	};
	let mut index = KnowledgeIndex::default();
	// Pin a separate engine version before refreshing the current sources.
	let outdated = manifest("0.0.9", "alpha", &alpha);
	index.refresh(&outdated).unwrap();
	let current = manifest("0.1.0", "alpha", &alpha);
	let foreign = manifest("0.1.0", "beta", &beta);
	index.refresh(&current).unwrap();
	index.refresh(&foreign).unwrap();

	let results = search_with_exact_asset(&index, current.scope(), CUBE, 8, &Assets);
	assert_eq!(results.exact_asset.unwrap().label, "Workshop Cube");
	assert_eq!(results.reference_hits[0].citation.source_id, "props");
	assert!(
		search_with_exact_asset(&index, current.scope(), "cube-unknown", 4, &Assets)
			.exact_asset
			.is_none()
	);
	assert!(
		search_with_exact_asset(&index, foreign.scope(), CUBE, 4, &Assets)
			.exact_asset
			.is_none()
	);

	let query = "how to enable gravity";
	let hits = lexical_search(&index, current.scope(), query, 8);
	assert_eq!(hits[0].citation.source_id, "physics");
	assert_eq!(hits[0].citation.heading, "Enable Gravity");
	assert!(
		hits.iter()
			.all(|hit| hit.citation.compatibility.engine_version == "0.1.0")
	);
	assert!(!hits.iter().any(|hit| hit.excerpt.contains("Ocean")));
	let revision = hits[0].citation.source_revision;
	assert_eq!(
		lexical_search(&index, current.scope(), "enable grav", 1)[0]
			.citation
			.source_id,
		"physics"
	);
	assert_eq!(lexical_search(&index, current.scope(), query, 8), hits);

	fs::write(
		engine.join("physics.md"),
		"# Box Colliders\nSet a supported collider shape.\n",
	)
	.unwrap();
	index.refresh(&current).unwrap();
	assert!(
		lexical_search(&index, current.scope(), "enable gravity", 8)
			.iter()
			.all(|hit| hit.citation.source_id != "physics"
				&& hit.citation.source_revision != revision)
	);
	assert!(!lexical_search(&index, outdated.scope(), "enable gravity", 8).is_empty());
	let other_schema = SearchScope::new(Compatibility::new("0.1.0", 2), Some("alpha".into()));
	assert!(lexical_search(&index, &other_schema, "gravity", 8).is_empty());
}

#[test]
fn natural_questions_prioritize_controls_and_return_distinct_passages() {
	let root = Scratch::new();
	fs::write(
		root.0.join("generic.md"),
		"# How and where do I set the ground?\nThe editor shows the floor grid.\n",
	)
	.unwrap();
	fs::write(
		root.0.join("snapping.md"),
		concat!(
			"# Surface Snap\nDrag an object onto an existing surface.\n",
			"# Surface work\nThe work plane is a reference. Snap and Surface Snap are separate controls.\n",
			"# What is Surface Snap?\nDrag an object onto an existing surface.\n",
		),
	)
	.unwrap();
	fs::write(
		root.0.join("startup.md"),
		"# Startup scene\nChoose the default scene the game opens first.\n",
	)
	.unwrap();
	let manifest = CorpusManifest::new(
		Compatibility::new("0.1.0", 1),
		&root.0,
		None,
		["generic", "snapping", "startup"]
			.into_iter()
			.map(|id| ApprovedSource::new(CorpusId::EngineHelp, id, format!("{id}.md")).unwrap())
			.collect(),
	)
	.unwrap();
	let mut index = KnowledgeIndex::default();
	index.refresh(&manifest).unwrap();
	let search = |query, limit| lexical_search(&index, manifest.scope(), query, limit);

	let hits = search("How do I snap it to the ground?", 4);
	assert_eq!(hits[0].citation.heading, "Surface Snap");
	assert_eq!(hits[1].citation.heading, "Surface work");
	assert_eq!(hits.len(), 2);
	assert_eq!(
		search("How do I choose the first scene?", 1)[0]
			.citation
			.heading,
		"Startup scene"
	);
	assert!(search("How do I?", 4).is_empty());
}

#[test]
fn shipped_help_finds_the_guidance_for_common_editor_questions() {
	let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
	let sources = [
		("editor-workspace", "editor-workspace.md"),
		("object-components", "authoring-objects.md"),
		("authoring-play", "scene-editing.md"),
		("game-workflows", "project-lifecycle.md"),
	];
	let manifest = CorpusManifest::new(
		Compatibility::new("0.1.0", 1),
		&docs,
		None,
		sources
			.into_iter()
			.map(|(id, path)| ApprovedSource::new(CorpusId::EngineHelp, id, path).unwrap())
			.collect(),
	)
	.unwrap();
	let mut index = KnowledgeIndex::default();
	index.refresh(&manifest).unwrap();
	let cases = [
		(
			"How do I recover unsaved work after closing the editor?",
			"game-workflows",
			"Protect and recover unsaved work",
		),
		(
			"Can I apply Play transforms to the scene?",
			"object-components",
			"Apply Play transforms to the scene",
		),
		(
			"How do I attach a rotation routine to my mesh?",
			"object-components",
			"Attach a rotation routine",
		),
		(
			"What scene does Restart Run open?",
			"game-workflows",
			"Editor Play and simulation scene identity",
		),
	];
	for (query, source, heading) in cases {
		let hits = lexical_search(&index, manifest.scope(), query, 3);
		assert!(
			hits.iter()
				.any(|hit| hit.citation.source_id == source && hit.citation.heading == heading),
			"{query}\n{hits:?}"
		);
	}
}
