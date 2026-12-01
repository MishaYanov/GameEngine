use authoring_agent::{
	CorpusId,
	knowledge::{
		ApprovedSource, Compatibility, CorpusError, CorpusManifest, EngineHelp, KnowledgeIndex,
		RefreshStats, SearchScope,
	},
};
use std::{
	fs,
	path::{Path, PathBuf},
	sync::atomic::{AtomicU32, Ordering},
};

struct Scratch(PathBuf);

impl Scratch {
	fn new() -> Self {
		static NEXT: AtomicU32 = AtomicU32::new(0);
		let directory = std::env::temp_dir().canonicalize().unwrap().join(format!(
			"agent-corpus-{}-{}",
			std::process::id(),
			NEXT.fetch_add(1, Ordering::Relaxed)
		));
		fs::create_dir(&directory).unwrap();
		Self(directory)
	}

	fn child(&self, name: &str) -> PathBuf {
		let path = self.0.join(name);
		fs::create_dir(&path).unwrap();
		path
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

fn manifest(engine: &Path, project: (&str, &Path)) -> CorpusManifest {
	CorpusManifest::new(
		Compatibility::new("0.1.0", 1),
		engine,
		Some(project),
		vec![
			ApprovedSource::new(CorpusId::EngineHelp, "editor-help", "help.md").unwrap(),
			ApprovedSource::new(CorpusId::ActiveProject, "asset-metadata", "assets.json").unwrap(),
		],
	)
	.unwrap()
}

#[test]
fn refreshes_scoped_sources_and_preserves_deterministic_revisions() {
	let directory = Scratch::new();
	let engine = directory.child("engine");
	let alpha = directory.child("alpha");
	let beta = directory.child("beta");
	fs::write(
		engine.join("help.md"),
		"# Physics\nEnable gravity.\n\n## Camera\nSelect the game camera.\n",
	)
	.unwrap();
	fs::write(alpha.join("assets.json"), "Forest prop metadata").unwrap();
	fs::write(alpha.join("ignored.txt"), "not approved").unwrap();
	fs::write(beta.join("assets.json"), "Ocean prop metadata").unwrap();
	let alpha_manifest = manifest(&engine, ("alpha", &alpha));
	let beta_manifest = manifest(&engine, ("beta", &beta));
	let mut index = KnowledgeIndex::default();
	assert_eq!(
		index.refresh(&alpha_manifest).unwrap(),
		RefreshStats {
			added: 2,
			..Default::default()
		}
	);
	let stable: Vec<_> = index.chunks(alpha_manifest.scope()).cloned().collect();
	assert_eq!(stable.len(), 3);
	assert_eq!(stable[0].citation.heading, "Physics");
	assert_eq!(stable[1].citation.heading, "Camera");
	assert_eq!(stable[2].citation.project_id.as_deref(), Some("alpha"));
	assert_eq!(
		stable[0].citation.source_revision,
		stable[1].citation.source_revision
	);
	assert_ne!(
		stable[0].citation.content_hash,
		stable[1].citation.content_hash
	);
	let unchanged_engine_chunk = index.chunks(alpha_manifest.scope()).next().unwrap() as *const _;
	assert_eq!(
		index.refresh(&alpha_manifest).unwrap(),
		RefreshStats::default()
	);
	assert_eq!(
		index.chunks(alpha_manifest.scope()).next().unwrap() as *const _,
		unchanged_engine_chunk
	);
	assert_eq!(
		index
			.chunks(alpha_manifest.scope())
			.cloned()
			.collect::<Vec<_>>(),
		stable
	);

	assert_eq!(
		index.refresh(&beta_manifest).unwrap(),
		RefreshStats {
			added: 1,
			..Default::default()
		}
	);
	assert!(
		index
			.chunks(beta_manifest.scope())
			.any(|chunk| chunk.text == "Ocean prop metadata")
	);
	assert!(
		!index
			.chunks(beta_manifest.scope())
			.any(|chunk| chunk.text.starts_with("Forest"))
	);
	assert!(
		index
			.chunks(alpha_manifest.scope())
			.any(|chunk| chunk.text == "Forest prop metadata")
	);
	assert!(
		!index
			.chunks(alpha_manifest.scope())
			.any(|chunk| chunk.text.contains("not approved"))
	);
	let incompatible = SearchScope::new(Compatibility::new("0.1.0", 2), Some("alpha".into()));
	assert_eq!(index.chunks(&incompatible).count(), 0);

	fs::write(alpha.join("assets.json"), "Changed forest metadata").unwrap();
	assert_eq!(
		index.refresh(&alpha_manifest).unwrap(),
		RefreshStats {
			updated: 1,
			..Default::default()
		}
	);
	let mut snapshot = Vec::new();
	index
		.write_snapshot(alpha_manifest.scope(), &mut snapshot)
		.unwrap();
	let parsed: serde_json::Value = serde_json::from_slice(&snapshot).unwrap();
	assert_eq!(parsed["version"], 1);
	assert_eq!(parsed["project_id"], "alpha");
	assert!(
		parsed["chunks"]
			.as_array()
			.unwrap()
			.iter()
			.any(|entry| entry["text"] == "Changed forest metadata")
	);
	assert!(!String::from_utf8(snapshot).unwrap().contains("Ocean"));
	fs::remove_file(alpha.join("assets.json")).unwrap();
	assert_eq!(
		index.refresh(&alpha_manifest).unwrap(),
		RefreshStats {
			removed: 1,
			..Default::default()
		}
	);
	assert_eq!(index.chunks(alpha_manifest.scope()).count(), 2);
	assert_eq!(index.chunks(beta_manifest.scope()).count(), 3);
}

#[test]
fn approved_help_manifest_indexes_real_repository_guides() {
	let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
	let manifest = EngineHelp::manifest(&docs, None).unwrap();
	let policy: serde_json::Value =
		serde_json::from_str(include_str!("../profiles/engine-help.json")).unwrap();
	let sources = policy["sources"].as_array().unwrap();
	let mut index = KnowledgeIndex::default();
	assert_eq!(index.refresh(&manifest).unwrap().added, sources.len());
	for source in sources {
		assert!(index.chunks(manifest.scope()).any(|chunk| {
			chunk.citation.source_id == source["id"]
				&& chunk.citation.relative_path == source["file"]
		}));
	}
	assert!(index.chunks(manifest.scope()).all(|chunk| {
		chunk.citation.corpus == CorpusId::EngineHelp && chunk.citation.project_id.is_none()
	}));
	for guide in [
		"viewport-implementation.md",
		"scene-persistence.md",
		"game-ui-and-object-ids.md",
		"graphics-and-assets.md",
	] {
		assert!(
			index
				.chunks(manifest.scope())
				.any(|chunk| chunk.citation.relative_path == guide),
			"{guide}"
		);
	}
}

#[test]
fn custom_project_manifest_admits_only_explicit_project_sources() {
	let directory = Scratch::new();
	let engine = directory.child("engine");
	let project = directory.child("project");
	fs::write(
		engine.join("authoring-objects.md"),
		"# Authoring\nTransform an object.\n",
	)
	.unwrap();
	fs::write(
		engine.join("local.md"),
		"An unapproved document in the help folder",
	)
	.unwrap();
	fs::write(project.join("project.json"), "Wrong manifest").unwrap();
	fs::write(
		project.join("demo-project.json"),
		"The open project manifest",
	)
	.unwrap();
	fs::write(
		project.join("agent-knowledge.md"),
		"# Open gate\nUse the brass key.\n",
	)
	.unwrap();
	let sources = || {
		vec![
			ApprovedSource::new(CorpusId::ActiveProject, "project", "demo-project.json").unwrap(),
			ApprovedSource::new(CorpusId::ActiveProject, "notes", "agent-knowledge.md").unwrap(),
			ApprovedSource::new(CorpusId::ActiveProject, "optional", "missing-notes.md").unwrap(),
		]
	};
	assert!(matches!(
		EngineHelp::manifest_with_sources(&engine, None, sources()),
		Err(CorpusError::InvalidScope)
	));
	let manifest =
		EngineHelp::manifest_with_sources(&engine, Some(("project-a", &project)), sources())
			.unwrap();
	let mut index = KnowledgeIndex::default();
	assert_eq!(index.refresh(&manifest).unwrap().added, 3);
	let paths: Vec<_> = index
		.chunks(manifest.scope())
		.map(|chunk| chunk.citation.relative_path.as_str())
		.collect();
	assert_eq!(
		paths,
		[
			"authoring-objects.md",
			"agent-knowledge.md",
			"demo-project.json"
		]
	);
	let engine_only = EngineHelp::open(&engine).unwrap();
	assert!(engine_only.search("brass key", 4).is_empty());
}

#[test]
fn preserves_source_changes_and_code_fences_across_refresh() {
	let directory = Scratch::new();
	let engine = directory.child("engine");
	let alpha = directory.child("alpha");
	let source = engine.join("help.md");
	let text = "# Actual heading\n````markdown\n```\n# Heading as code\n````example\n## Also code\n````\n# Next section\nA real example.\n";
	fs::write(&source, text).unwrap();
	let original_manifest = manifest(&engine, ("alpha", &alpha));
	let mut index = KnowledgeIndex::default();
	index.refresh(&original_manifest).unwrap();
	let sections: Vec<_> = index.chunks(original_manifest.scope()).collect();
	assert_eq!(sections.len(), 2);
	assert_eq!(sections[0].citation.heading, "Actual heading");
	assert!(sections[0].text.contains("## Also code"));
	assert_eq!(sections[1].citation.heading, "Next section");
	let original_revision = sections[1].citation.source_revision;

	fs::write(&source, text.replace("example.", "version.")).unwrap();
	assert_eq!(index.refresh(&original_manifest).unwrap().updated, 1);
	assert_ne!(
		index
			.chunks(original_manifest.scope())
			.nth(1)
			.unwrap()
			.citation
			.source_revision,
		original_revision
	);

	fs::rename(&source, engine.join("renamed.md")).unwrap();
	let renamed = CorpusManifest::new(
		Compatibility::new("0.1.0", 1),
		&engine,
		Some(("alpha", &alpha)),
		vec![ApprovedSource::new(CorpusId::EngineHelp, "editor-help", "renamed.md").unwrap()],
	)
	.unwrap();
	assert_eq!(index.refresh(&renamed).unwrap().updated, 1);
	assert_eq!(
		index
			.chunks(renamed.scope())
			.next()
			.unwrap()
			.citation
			.relative_path,
		"renamed.md"
	);
}

#[test]
fn rejects_sensitive_paths_and_fails_refresh_without_partial_replacement() {
	for path in [
		"../foreign/help.md",
		".env.json",
		".git/config.txt",
		".ssh/credentials.json",
		"target/debug/generated.json",
		"nested/credentials.json",
		"node_modules/secret.json",
		"assets/private-key.txt",
		"not-text.wav",
	] {
		assert!(
			matches!(
				ApprovedSource::new(CorpusId::ActiveProject, "malicious", path),
				Err(CorpusError::UnapprovedPath(_))
			),
			"{path}"
		);
	}
	let directory = Scratch::new();
	let engine = directory.child("engine");
	let alpha = directory.child("alpha");
	let source = engine.join("help.md");
	assert!(matches!(
		ApprovedSource::new(CorpusId::EngineHelp, "absolute", source.clone()),
		Err(CorpusError::UnapprovedPath(_))
	));
	let manifest = manifest(&engine, ("alpha", &alpha));
	fs::write(&source, format!("# Heading\n{}\n", "é".repeat(1500))).unwrap();
	fs::write(alpha.join("assets.json"), "Approved metadata").unwrap();
	let mut index = KnowledgeIndex::default();
	index.refresh(&manifest).unwrap();
	let previous: Vec<_> = index.chunks(manifest.scope()).cloned().collect();
	assert_eq!(previous.len(), 3);
	assert_eq!(previous[0].citation.heading, "Heading");
	assert!(previous.iter().all(|chunk| chunk.text.len() <= 1800));

	fs::write(&source, "Updated engine text").unwrap();
	fs::write(alpha.join("assets.json"), "a".repeat(65_537)).unwrap();
	assert!(matches!(
		index.refresh(&manifest),
		Err(CorpusError::Budget("source bytes"))
	));
	assert_eq!(
		index.chunks(manifest.scope()).cloned().collect::<Vec<_>>(),
		previous
	);
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_approved_files_that_escape_the_corpus() {
	let directory = Scratch::new();
	let engine = directory.child("engine");
	let alpha = directory.child("alpha");
	fs::write(directory.0.join("outside.txt"), "Outside both roots").unwrap();
	std::os::unix::fs::symlink(directory.0.join("outside.txt"), engine.join("help.md")).unwrap();
	let manifest = manifest(&engine, ("alpha", &alpha));
	assert!(matches!(
		KnowledgeIndex::default().refresh(&manifest),
		Err(CorpusError::UnapprovedPath(_))
	));
	fs::remove_file(engine.join("help.md")).unwrap();
	fs::write(
		engine.join("internal-notes.md"),
		"Unapproved notes inside engine root",
	)
	.unwrap();
	std::os::unix::fs::symlink(engine.join("internal-notes.md"), engine.join("help.md")).unwrap();
	assert!(matches!(
		KnowledgeIndex::default().refresh(&manifest),
		Err(CorpusError::UnapprovedPath(_))
	));
}
