use super::{Citation, ContentHash, KnowledgeChunk, KnowledgeIndex, SearchScope};
use serde::Serialize;
use std::{
	cmp::Reverse,
	collections::{BTreeMap, BTreeSet},
};

pub(super) const MAX_QUERY_CHARS: usize = 512;
const MAX_QUERY_TERMS: usize = u16::BITS as usize;
pub(super) const MAX_RESULTS: usize = 16;

// These are common ways for creators to refer to existing Editor controls.
const ALIASES: &[(&[&str], &[&str])] = &[
	(&["first", "scene"], &["startup", "scene"]),
	(&["snap", "ground"], &["surface", "snap"]),
	(&["snap", "floor"], &["surface", "snap"]),
	(&["ground", "snapping"], &["surface", "snap"]),
	(&["save", "everything"], &["save", "all"]),
	(
		&["restore", "unsaved", "work"],
		&["recover", "unsaved", "drafts"],
	),
];

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReferenceHit {
	pub citation: Citation,
	pub excerpt: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ExactAsset {
	pub project_id: String,
	pub id: String,
	pub label: String,
	pub relative_path: String,
}

/// Current authored assets come from the live scoped adapter, not stored help text.
pub trait ExactAssetLookup {
	fn find_exact(&self, project_id: &str, id: &str) -> Option<ExactAsset>;
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct KnowledgeResults {
	pub exact_asset: Option<ExactAsset>,
	pub reference_hits: Vec<ReferenceHit>,
}

pub fn lexical_search(
	index: &KnowledgeIndex,
	scope: &SearchScope,
	query: &str,
	limit: usize,
) -> Vec<ReferenceHit> {
	lexical_rank(index, scope, query, limit.min(MAX_RESULTS))
		.into_iter()
		.map(cite)
		.collect()
}

pub fn search_with_exact_asset(
	index: &KnowledgeIndex,
	scope: &SearchScope,
	query: &str,
	limit: usize,
	assets: &dyn ExactAssetLookup,
) -> KnowledgeResults {
	KnowledgeResults {
		exact_asset: exact_asset(scope, query, assets),
		reference_hits: lexical_search(index, scope, query, limit),
	}
}

pub(super) fn exact_asset(
	scope: &SearchScope,
	query: &str,
	assets: &dyn ExactAssetLookup,
) -> Option<ExactAsset> {
	let project_id = scope.project_id.as_deref()?;
	let id = query.trim();
	if id.is_empty()
		|| id.len() > 128
		|| !id
			.bytes()
			.all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
	{
		return None;
	}
	assets
		.find_exact(project_id, id)
		.filter(|record| record.id == id && record.project_id == project_id)
}

pub(super) fn cite(chunk: &KnowledgeChunk) -> ReferenceHit {
	ReferenceHit {
		citation: chunk.citation.clone(),
		excerpt: chunk.text.clone(),
	}
}

pub(super) fn excerpt_key(chunk: &KnowledgeChunk) -> (Option<&str>, ContentHash) {
	(
		chunk.citation.project_id.as_deref(),
		chunk.citation.content_hash,
	)
}

pub(super) fn lexical_rank<'a>(
	index: &'a KnowledgeIndex,
	scope: &SearchScope,
	query: &str,
	limit: usize,
) -> Vec<&'a KnowledgeChunk> {
	let query = query.trim();
	if limit == 0 || query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
		return Vec::new();
	}
	let normalized = query.to_lowercase();
	let query = Query::new(&normalized);
	if query.terms.is_empty() {
		return Vec::new();
	}

	let mut by_excerpt = BTreeMap::new();
	// Include index order in the key so selecting an unordered prefix preserves
	// corpus/source/ordinal tie order at the result boundary.
	let order = |&(score, ordinal, _): &(usize, usize, &KnowledgeChunk)| (Reverse(score), ordinal);
	for (ordinal, chunk) in index.chunks(scope).enumerate() {
		let score = query.score(chunk);
		if score == 0 {
			continue;
		}
		let candidate = (score, ordinal, chunk);
		let top = by_excerpt.entry(excerpt_key(chunk)).or_insert(candidate);
		if order(&candidate) < order(top) {
			*top = candidate;
		}
	}
	let mut ranked: Vec<_> = by_excerpt.into_values().collect();
	if ranked.len() > limit {
		ranked.select_nth_unstable_by_key(limit, order);
		ranked.truncate(limit);
	}
	ranked.sort_unstable_by_key(order);
	ranked.into_iter().map(|(_, _, chunk)| chunk).collect()
}

struct Query<'a> {
	terms: Vec<&'a str>,
	pairs: Vec<(&'a str, &'a str)>,
}

impl<'a> Query<'a> {
	fn new(text: &'a str) -> Self {
		let words: Vec<_> = words(text).collect();
		let mut normalized = Vec::new();
		let mut rest = words.as_slice();
		while let Some((&word, tail)) = rest.split_first() {
			if let Some((phrase, replacement)) =
				ALIASES.iter().find(|(phrase, _)| rest.starts_with(phrase))
			{
				normalized.extend_from_slice(replacement);
				rest = &rest[phrase.len()..];
			} else {
				normalized.push(word);
				rest = tail;
			}
		}
		let mut seen = BTreeSet::new();
		let terms: Vec<_> = normalized
			.iter()
			.copied()
			.filter(|term| seen.insert(*term))
			.take(MAX_QUERY_TERMS)
			.collect();
		let mut pairs = BTreeSet::new();
		for adjacent in normalized.windows(2) {
			let (first, next) = (adjacent[0], adjacent[1]);
			if first != next && terms.contains(&first) && terms.contains(&next) {
				pairs.insert((first, next));
				if pairs.len() == MAX_QUERY_TERMS {
					break;
				}
			}
		}
		Self {
			terms,
			pairs: pairs.into_iter().collect(),
		}
	}

	fn score(&self, chunk: &KnowledgeChunk) -> usize {
		let heading = self.match_field(&chunk.citation.heading);
		let name = self.match_field(&chunk.citation.source_id);
		let body = self.match_field(&chunk.text);
		let covered = (heading.matched | name.matched | body.matched).count_ones() as usize;
		6 * heading.terms
			+ 2 * name.terms
			+ 2 * body.terms
			+ 8 * heading.pairs
			+ 3 * body.pairs
			+ 5 * covered
	}

	fn match_field(&self, value: &str) -> FieldMatch {
		let normalized = value.to_lowercase();
		let mut content = BTreeSet::new();
		let mut matched_pairs = 0_u16;
		let mut previous = None;
		for word in words(&normalized) {
			if let Some(previous) = previous
				&& let Ok(index) = self.pairs.binary_search(&(previous, word))
			{
				matched_pairs |= 1 << index;
			}
			content.insert(word);
			previous = Some(word);
		}
		let mut field = FieldMatch {
			matched: 0,
			terms: 0,
			pairs: matched_pairs.count_ones() as usize,
		};
		for (index, term) in self.terms.iter().copied().enumerate() {
			let weight = if content.contains(term) {
				2
			} else if term.chars().take(3).count() == 3
				&& content
					.range(term..)
					.next()
					.is_some_and(|word| word.starts_with(term))
			{
				1
			} else {
				continue;
			};
			field.matched |= 1 << index;
			field.terms += weight;
		}
		field
	}
}

struct FieldMatch {
	matched: u16,
	terms: usize,
	pairs: usize,
}

fn words(text: &str) -> impl Iterator<Item = &str> {
	text.split(|character: char| !character.is_alphanumeric())
		.filter(|term| {
			!term.is_empty()
				&& !matches!(
					*term,
					"a" | "an"
						| "are" | "and" | "can"
						| "do" | "does" | "for"
						| "how" | "i" | "in"
						| "is" | "it" | "me"
						| "my" | "of" | "on"
						| "or" | "please" | "should"
						| "that" | "the" | "this"
						| "to" | "what" | "when"
						| "where" | "which"
						| "with" | "would" | "you"
				)
		})
}
