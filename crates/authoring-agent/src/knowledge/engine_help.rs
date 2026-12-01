//! The shipped Editor help sources shared by both local Agent entry points.

use super::{
	ApprovedSource, Compatibility, CorpusError, CorpusManifest, KnowledgeIndex, ReferenceHit,
	lexical_search,
};
use crate::CorpusId;
use serde::Deserialize;
use std::path::Path;

const TOOL_SCHEMA_VERSION: u32 = 1;
const MANIFEST_VERSION: u32 = 1;
const MANIFEST: &str = include_str!("../../profiles/engine-help.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HelpManifest {
	version: u32,
	sources: Vec<HelpSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HelpSource {
	id: String,
	file: String,
}

impl HelpManifest {
	fn approved_sources() -> Result<Vec<ApprovedSource>, CorpusError> {
		let manifest =
			serde_json::from_str::<Self>(MANIFEST).map_err(|_| CorpusError::InvalidManifest)?;
		if manifest.version != MANIFEST_VERSION || manifest.sources.is_empty() {
			return Err(CorpusError::InvalidManifest);
		}
		manifest
			.sources
			.into_iter()
			.map(|source| {
				if !source.file.ends_with(".md") || source.file.contains(['/', '\\']) {
					return Err(CorpusError::InvalidManifest);
				}
				ApprovedSource::new(CorpusId::EngineHelp, source.id, source.file)
			})
			.collect()
	}
}

pub struct EngineHelp {
	manifest: CorpusManifest,
	index: KnowledgeIndex,
}

impl EngineHelp {
	pub fn open(root: &Path) -> Result<Self, CorpusError> {
		let manifest = Self::manifest(root, None)?;
		let mut index = KnowledgeIndex::default();
		index.refresh(&manifest)?;
		Ok(Self { manifest, index })
	}

	pub fn search(&self, query: &str, limit: usize) -> Vec<ReferenceHit> {
		lexical_search(&self.index, self.manifest.scope(), query, limit)
	}

	pub fn is_empty(&self) -> bool {
		self.index.chunks(self.manifest.scope()).next().is_none()
	}

	/// The built-in Agent also has a trusted project manifest. External MCP calls use `open`.
	pub fn manifest(
		root: &Path,
		project: Option<(&str, &Path)>,
	) -> Result<CorpusManifest, CorpusError> {
		let mut project_sources = Vec::new();
		if project.is_some() {
			project_sources.push(ApprovedSource::new(
				CorpusId::ActiveProject,
				"project",
				"project.json",
			)?);
		}
		Self::manifest_with_sources(root, project, project_sources)
	}

	/// The trusted Editor can explicitly approve relative files for this project.
	/// Engine-only clients use [Self::open]. Missing approved files are omitted during indexing.
	pub fn manifest_with_sources(
		root: &Path,
		project: Option<(&str, &Path)>,
		project_sources: Vec<ApprovedSource>,
	) -> Result<CorpusManifest, CorpusError> {
		if project_sources
			.iter()
			.any(|source| source.corpus != CorpusId::ActiveProject)
		{
			return Err(CorpusError::InvalidScope);
		}
		let mut sources = HelpManifest::approved_sources()?;
		sources.extend(project_sources);
		let compatibility = Compatibility::new(env!("CARGO_PKG_VERSION"), TOOL_SCHEMA_VERSION);
		CorpusManifest::new(compatibility, root, project, sources)
	}
}
