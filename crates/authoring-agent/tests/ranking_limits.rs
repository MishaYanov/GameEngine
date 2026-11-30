use authoring_agent::{
	CorpusId,
	knowledge::{
		ApprovedSource, Compatibility, CorpusManifest, EmbeddingCache, EmbeddingModel,
		EmbeddingProvider, KnowledgeIndex, hybrid_search, lexical_search,
	},
};
use std::{cell::RefCell, fs, path::PathBuf};

struct Scratch(PathBuf);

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

#[derive(Default)]
struct Model {
	inputs: RefCell<Vec<String>>,
}

impl EmbeddingProvider for Model {
	fn model(&self) -> EmbeddingModel {
		EmbeddingModel::new("ranking-fixture", "1", 1)
	}

	fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
		self.inputs.borrow_mut().push(text.into());
		Ok(vec![1.0])
	}
}

#[test]
fn limited_rank_keeps_late_high_scores_and_index_order_across_ties() {
	let path = std::env::temp_dir()
		.canonicalize()
		.unwrap()
		.join(format!("agent-ranking-{}", std::process::id()));
	fs::create_dir(&path).unwrap();
	let scratch = Scratch(path);
	let mut text = String::new();
	for index in 0..160 {
		text.push_str(&format!(
			"# Topic {index:03}\nGravity moves object {index}.\n"
		));
	}
	text.push_str("# Gravity first\nGravity moves the first late object.\n");
	text.push_str("# Gravity second\nGravity moves the second late object.\n");
	fs::write(scratch.0.join("ranking.md"), text).unwrap();
	let manifest = CorpusManifest::new(
		Compatibility::new("0.1.0", 1),
		&scratch.0,
		None,
		vec![ApprovedSource::new(CorpusId::EngineHelp, "ranking", "ranking.md").unwrap()],
	)
		.unwrap();
	let mut index = KnowledgeIndex::default();
	index.refresh(&manifest).unwrap();
	assert_eq!(index.chunks(manifest.scope()).count(), 162);
	let hits = lexical_search(&index, manifest.scope(), "gravity", usize::MAX);
	let expected: Vec<_> = ["Gravity first".to_owned(), "Gravity second".to_owned()]
		.into_iter()
		.chain((0..14).map(|index| format!("Topic {index:03}")))
		.collect();
	assert_eq!(
		hits.iter()
			.map(|hit| &hit.citation.heading)
			.collect::<Vec<_>>(),
		expected.iter().collect::<Vec<_>>()
	);
	for limit in [0, 1, 2, 8, 16] {
		assert_eq!(
			lexical_search(&index, manifest.scope(), "gravity", limit),
			hits[..limit]
		);
	}
	let mut cache = EmbeddingCache::default();
	assert_eq!(
		hybrid_search(&index, manifest.scope(), "gravity", 16, None, &mut cache),
		hits
	);
	let model = Model::default();
	assert_eq!(
		hybrid_search(
			&index,
			manifest.scope(),
			"gravity",
			16,
			Some(&model),
			&mut cache
		),
		hits
	);
	let inputs = model.inputs.borrow();
	assert_eq!(inputs.len(), 129, "one query and 128 prioritized chunks");
	assert!(
		inputs
			.iter()
			.any(|input| input.contains("second late object"))
	);
	assert!(inputs.iter().any(|input| input.contains("object 125.")));
	assert!(!inputs.iter().any(|input| input.contains("object 126.")));
}
