//! Project-local Markdown. Sharing is an in-memory grant for a single saved revision.
//! Checklists are the source of truth for manual decisions, so exports preserve them.
use super::{documents::resolve_existing, game_builder::store, EditorWorkspace};
use runtime::assets::project_assets::load_catalog;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
	collections::{BTreeMap, BTreeSet},
	sync::Mutex,
};

const MAX_BYTES: usize = 64 * 1024;
const MAX_GRANTS: usize = 20;
const MAX_TASKS: usize = 128;
const MAX_LINKS: usize = 256;
const PAGE: usize = 16;
const PRIVATE: &str = "This document revision is not shared with the agent.";

#[derive(Default)]
pub(crate) struct DesignSharing(Mutex<BTreeMap<String, String>>);

impl DesignSharing {
	pub(crate) fn still_shared(&self, approved: &[(String, String)]) -> bool {
		self.grants().is_ok_and(|grants| {
			approved
				.iter()
				.all(|(id, hash)| grants.get(id) == Some(hash))
		})
	}

	fn grants(&self) -> Result<std::sync::MutexGuard<'_, BTreeMap<String, String>>, String> {
		self.0
			.lock()
			.map_err(|_| "Document sharing lock failed.".into())
	}

	fn permits(&self, id: &str, hash: &str) -> bool {
		self.grants()
			.is_ok_and(|grants| grants.get(id).is_some_and(|granted| granted == hash))
	}
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
	Game,
	Story,
	Level,
	Character,
	Technical,
}

impl Kind {
	fn label(self) -> &'static str {
		match self {
			Self::Game => "Game Design",
			Self::Story => "Story",
			Self::Level => "Level Design",
			Self::Character => "Character Design",
			Self::Technical => "Technical Requirements",
		}
	}

	fn headings(self) -> &'static [&'static str] {
		match self {
			Self::Game => &[
				"Vision",
				"Core loop",
				"Mechanics",
				"Controls",
				"Progression",
				"Objectives",
				"Rules",
			],
			Self::Story => &[
				"Setting",
				"Characters",
				"Timeline",
				"Locations",
				"Chapters",
				"Events",
				"Dialogue",
			],
			Self::Level => &[
				"Layout",
				"Objectives",
				"Encounters",
				"Environment",
				"Progression",
			],
			Self::Character => &[
				"Identity",
				"Appearance",
				"Abilities",
				"Animations",
				"Behavior",
			],
			Self::Technical => &["Systems", "Assets", "Input actions", "Performance targets"],
		}
	}
}

const KINDS: [Kind; 5] = [
	Kind::Game,
	Kind::Story,
	Kind::Level,
	Kind::Character,
	Kind::Technical,
];

fn serialize_doc(kind: Kind, markdown: &str) -> Result<String, String> {
	if markdown.trim().is_empty() || markdown.contains('\0') {
		return Err("Enter Markdown text without null characters.".into());
	}
	let text = format!("<!-- Game Builder: {} -->\n{markdown}", kind.label());
	if text.len() > MAX_BYTES {
		return Err("A design document can use up to 64 KiB.".into());
	}
	Ok(text)
}

fn parse_doc(text: &str) -> (Kind, &str) {
	if let Some((marker, body)) = text.split_once('\n') {
		if let Some(kind) = KINDS
			.into_iter()
			.find(|kind| marker.trim_end() == format!("<!-- Game Builder: {} -->", kind.label()))
		{
			return (kind, body);
		}
	}
	(Kind::Game, text)
}

fn title(markdown: &str, id: &str) -> String {
	markdown
		.lines()
		.find_map(|line| line.strip_prefix("# ").map(str::trim))
		.filter(|title| !title.is_empty())
		.unwrap_or(id)
		.chars()
		.take(100)
		.collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
	action: String,
	#[serde(default)]
	id: String,
	kind: Option<Kind>,
	task_id: Option<String>,
	markdown: Option<String>,
	expected_hash: Option<String>,
	shared: Option<bool>,
	query: Option<String>,
	#[serde(default)]
	offset: usize,
	#[serde(default)]
	proposal: bool,
}

impl EditorWorkspace {
	fn design_text(&self, id: &str, external: bool) -> Result<String, String> {
		if external && !self.design_sharing.grants()?.contains_key(id) {
			return Err(PRIVATE.into());
		}
		let text = store::read(&self.asset_root, "design", id).map_err(|e| {
			if external {
				PRIVATE.to_owned()
			} else {
				e
			}
		})?;
		if external && !self.design_sharing.permits(id, &store::hash(&text)) {
			return Err(PRIVATE.into());
		}
		Ok(text)
	}

	pub(crate) fn shared_design_ids(&self) -> Result<Vec<String>, String> {
		let ids: Vec<_> = self.design_sharing.grants()?.keys().cloned().collect();
		Ok(ids
			.into_iter()
			.filter(|id| self.design_text(id, true).is_ok())
			.collect())
	}

	pub(crate) fn shared_design_hash(&self, id: &str) -> Result<String, String> {
		self.design_text(id, true)
			.map(|source| store::hash(&source))
	}

	pub(crate) fn validate_design_citation(
		&self,
		id: &str,
		hash: &str,
		line: usize,
	) -> Result<(), String> {
		let text = self.design_text(id, true)?;
		if store::hash(&text) != hash
			|| line == 0
			|| parse_doc(&text).1.lines().nth(line - 1).is_none()
		{
			return Err("Cite a line from the current shared document revision.".into());
		}
		Ok(())
	}

	pub(crate) fn builder_design(&self, data: Value, external: bool) -> Result<Value, String> {
		self.design_with_evidence(data, external, &self.check_evidence(external)?)
	}

	// A pending document edit is tied to the existing grant. Sharing the same
	// bytes again later must not revive that review or block a fresh proposal.
	fn revoke_design(&self, id: &str) -> Result<(), String> {
		self.design_sharing.grants()?.remove(id);
		let mut queue = self.proposals()?;
		if queue
			.pending
			.as_ref()
			.is_some_and(|pending| pending.value["design"]["id"] == id)
		{
			queue.pending = None;
		}
		Ok(())
	}

	pub(super) fn design_with_evidence(
		&self,
		data: Value,
		external: bool,
		evidence: &Value,
	) -> Result<Value, String> {
		let request: Request =
			serde_json::from_value(data).map_err(|e| format!("Invalid document request. {e}"))?;
		let id = request.id.as_str();
		let action = request.action.as_str();
		if external
			&& (!matches!(action, "list" | "read" | "search" | "validate" | "tasks")
				|| request.markdown.is_some()
				|| request.shared.is_some()
				|| request.kind.is_some()
				|| request.proposal)
		{
			return Err("MCP can only inspect approved design documents.".into());
		}
		if matches!(action, "list" | "search") {
			return self.list_designs(&request, external);
		}
		if action == "complete_task" {
			let expected = request
				.expected_hash
				.as_deref()
				.ok_or("Refresh the document first.")?;
			let text = self.complete_design_task(
				id,
				expected,
				request.task_id.as_deref().ok_or("Choose a task.")?,
				false,
			)?;
			let hash = store::write(&self.asset_root, "design", id, &text, Some(expected))?;
			self.revoke_design(id)?;
			let (kind, markdown) = parse_doc(&text);
			return Ok(
				json!({"id":id,"kind":kind,"title":title(markdown,id),"markdown":markdown,"hash":hash,"shared":false}),
			);
		}
		if action == "save" {
			let markdown = request.markdown.as_deref().ok_or("Enter a document.")?;
			let kind = request.kind.ok_or("Choose a document type.")?;
			if request.proposal
				&& request.expected_hash.as_deref() != Some(self.shared_design_hash(id)?.as_str())
			{
				return Err("The proposed edit is out of date.".into());
			}
			// A submitted checkbox is a claim about live evidence. It may have
			// expired during review even if the source file has not changed.
			let text = if request.proposal {
				let queue = self.proposals()?;
				let pending = queue.pending.as_ref().ok_or("The proposal expired.")?;
				if let Some(task) = pending.value["design"]["task_id"].as_str() {
					let source = self.complete_design_task(
						id,
						request.expected_hash.as_deref().unwrap_or_default(),
						task,
						true,
					)?;
					if parse_doc(&source) != (kind, markdown) {
						return Err("Review the current task before accepting.".into());
					}
					// Keep the original marker, line endings and unmarked imports intact.
					source
				} else {
					serialize_doc(kind, markdown)?
				}
			} else {
				serialize_doc(kind, markdown)?
			};
			let hash = store::write(
				&self.asset_root,
				"design",
				id,
				&text,
				request.expected_hash.as_deref(),
			)?;
			// A revision change never silently extends a grant.
			self.revoke_design(id)?;
			return Ok(
				json!({"id":id,"kind":kind,"title":title(markdown,id),"markdown":markdown,"hash":hash,"shared":false}),
			);
		}
		if action == "share" {
			let shared = request
				.shared
				.ok_or("Choose whether to share this revision.")?;
			if shared {
				let hash = store::hash(&self.design_text(id, false)?);
				if request.expected_hash.as_deref() != Some(&hash) {
					return Err("Reload the document before sharing.".into());
				}
				let mut grants = self.design_sharing.grants()?;
				if grants.len() >= MAX_GRANTS && !grants.contains_key(id) {
					return Err("Unshare a document before sharing more than 20.".into());
				}
				grants.insert(id.to_owned(), hash);
			} else {
				self.revoke_design(id)?;
			}
			return Ok(json!({"shared":shared}));
		}
		if !matches!(action, "read" | "validate" | "tasks") {
			return Err("Unknown design action.".into());
		}
		let text = if let Some(markdown) = &request.markdown {
			if action == "read" {
				return Err("Read requires a saved document.".into());
			}
			serialize_doc(request.kind.ok_or("Choose a document type.")?, markdown)?
		} else {
			self.design_text(id, external)?
		};
		let hash = store::hash(&text);
		let (kind, markdown) = parse_doc(&text);
		if action == "read" {
			let shared = self.design_sharing.permits(id, &hash);
			let mut content = markdown;
			let mut next = None;
			if external {
				content = markdown
					.get(request.offset..)
					.ok_or("Invalid document byte offset.")?;
				// Worst-case UTF-8 JSON escaping costs six bytes per character.
				if content.len() > 8192 {
					let mut end = 8192;
					while !content.is_char_boundary(end) {
						end -= 1;
					}
					content = &content[..end];
					next = Some(request.offset + end);
				}
			}
			return Ok(
				json!({"id":id,"kind":kind,"title":title(markdown,id),"markdown":content,"hash":hash,"shared":shared,"next_offset":next}),
			);
		}
		let report = self.validate_design(id, kind, markdown, external, evidence)?;
		let mut result = json!({"id":id,"hash":hash,"kind":kind,"revision":self.backend.session().revision(),
            "issue_count":report.issues.len(),"task_count":report.tasks.len(),"progress":report.progress()});
		let limit = if external { PAGE } else { usize::MAX };
		if action == "validate" || !external {
			result["issues"] = json!(report
				.issues
				.iter()
				.skip(request.offset)
				.take(limit)
				.collect::<Vec<_>>());
		}
		if action == "tasks" || !external {
			let selected = request.task_id.as_deref();
			if let Some(task_id) = selected {
				let task = report.actionable(task_id)?;
				if !task.can_plan_setup {
					return Err(
						"Resolve this task's prerequisites and review its setup links first."
							.into(),
					);
				}
				result["task_id"] = json!(task_id);
			}
			// Select modules before pagination so every evidence page yields the same plan.
			result["planned_steps"] = json!(report
				.tasks
				.iter()
				.filter(|task| task.can_plan_setup && selected.is_none_or(|id| task.id == id))
				.flat_map(|task| task.setup_steps.iter().copied())
				.collect::<BTreeSet<_>>());
			result["tasks"] = json!(report
				.tasks
				.iter()
				.skip(request.offset)
				.take(limit)
				.collect::<Vec<_>>());
		}
		Ok(result)
	}

	/// Change just the reviewed checkbox, retaining indentation, comments,
	/// source metadata and CRLF. Never run instructions from document text.
	pub(crate) fn complete_design_task(
		&self,
		id: &str,
		expected: &str,
		task_id: &str,
		external: bool,
	) -> Result<String, String> {
		let mut source = self.design_text(id, external)?;
		if store::hash(&source) != expected {
			return Err("The document changed. Refresh and review the task again.".into());
		}
		let (kind, markdown) = parse_doc(&source);
		let report = self.validate_design(
			id,
			kind,
			markdown,
			external,
			&self.check_evidence(external)?,
		)?;
		let task = report.actionable(task_id)?;
		if !matches!(task.status, "review" | "open") {
			return Err("Only open tasks with current evidence and completed prerequisites can be accepted.".into());
		}
		let line = markdown
			.split_inclusive('\n')
			.nth(task.line - 1)
			.ok_or("Task line unavailable.")?;
		let trimmed = line.trim_start();
		if !trimmed.starts_with("- [ ]") {
			return Err("Start the task line with an unchecked Markdown checkbox.".into());
		}
		let index = source.len() - markdown.len()
			+ markdown
				.split_inclusive('\n')
				.take(task.line - 1)
				.map(str::len)
				.sum::<usize>()
			+ line.len()
			- trimmed.len()
			+ 3;
		source.replace_range(index..index + 1, "x");
		Ok(source)
	}

	pub(crate) fn propose_design_task(
		&self,
		id: &str,
		expected: &str,
		task_id: &str,
	) -> Result<Value, String> {
		let text = self.complete_design_task(id, expected, task_id, true)?;
		let (_, markdown) = parse_doc(&text);
		Ok(json!({"id":id,"expected_hash":expected,"task_id":task_id,"markdown":markdown}))
	}

	fn list_designs(&self, request: &Request, external: bool) -> Result<Value, String> {
		let search = request.action == "search";
		let query = request
			.query
			.as_deref()
			.unwrap_or_default()
			.trim()
			.to_lowercase();
		if search && (query.is_empty() || query.len() > 512) {
			return Err("Search requires up to 512 bytes of text.".into());
		}
		let ids = if external {
			self.shared_design_ids()?
		} else {
			store::list(&self.asset_root, "design")?
		};
		let mut documents = Vec::new();
		let keywords = search_terms(&query);
		let mut hits: Vec<(usize, Value)> = Vec::new();
		let mut matches = 0;
		let mut unreadable = Vec::new();
		const MAX_RESULTS: usize = 256;
		let window = request.offset.saturating_add(PAGE).min(MAX_RESULTS);
		for id in ids {
			let Ok(text) = self.design_text(&id, external) else {
				// One unreadable file must not hide the rest of a local library.
				if !external {
					unreadable.push(id);
				}
				continue;
			};
			let hash = store::hash(&text);
			let (kind, markdown) = parse_doc(&text);
			if !search {
				documents.push(json!({"id":id,"kind":kind,"title":title(markdown,&id),"hash":hash,"shared":self.design_sharing.permits(&id,&hash)}));
				continue;
			}
			let mut section = title(markdown, &id);
			let mut heading_matches = matched_keywords(&section.to_lowercase(), &keywords).0;
			for (index, line) in markdown.lines().enumerate() {
				if let Some(heading) = line.strip_prefix("## ") {
					section = heading.chars().take(96).collect();
					heading_matches = matched_keywords(&section.to_lowercase(), &keywords).0;
				}
				if line.trim().is_empty() {
					continue;
				}
				let lower = line.to_lowercase();
				let (count, position) = matched_keywords(&lower, &keywords);
				let phrase = lower.find(&query);
				if count == 0 && phrase.is_none() {
					continue;
				}
				matches += 1;
				// Keep at most the requested results, preferring exact phrases, then
				// distinct matching words. Equal scores retain document and line order.
				let score =
					usize::from(phrase.is_some()) * 256 + count * 4 + heading_matches.min(3);
				let index_in_page = hits.partition_point(|(previous, _)| *previous >= score);
				if index_in_page >= window {
					continue;
				}
				let start = lower[..phrase.unwrap_or(position)]
					.chars()
					.count()
					.saturating_sub(80);
				let excerpt: String = line.chars().skip(start).take(300).collect();
				hits.insert(
					index_in_page,
					(
						score,
						json!({"id":id,"hash":hash,"section":section,"line":index+1,"excerpt":excerpt}),
					),
				);
				hits.truncate(window);
			}
		}
		if search {
			let page: Vec<_> = hits
				.into_iter()
				.skip(request.offset)
				.map(|(_, value)| value)
				.collect();
			return Ok(
				json!({"hits":page,"total":matches.min(MAX_RESULTS),"truncated":matches>MAX_RESULTS}),
			);
		}
		let templates =
			KINDS.map(|kind| json!({"kind":kind,"label":kind.label(),"headings":kind.headings()}));
		Ok(json!({"documents":documents,"templates":templates,"unreadable":unreadable}))
	}
}

fn search_terms(query: &str) -> BTreeSet<&str> {
	query
		.split(|ch: char| !ch.is_alphanumeric())
		.filter(|word| {
			!matches!(
				*word,
				"" | "the"
					| "a" | "is" | "of"
					| "and" | "in" | "at"
					| "on" | "for" | "to"
					| "how" | "what"
					| "where" | "does"
					| "do" | "should"
					| "which"
			)
		})
		.take(32)
		.collect()
}

fn matched_keywords(line: &str, keywords: &BTreeSet<&str>) -> (usize, usize) {
	let mut found = BTreeSet::new();
	let mut index = 0;
	for word in line.split(|ch: char| !ch.is_alphanumeric()) {
		if keywords.contains(word) {
			if found.is_empty() {
				index = line.find(word).unwrap_or_default();
			}
			found.insert(word);
		}
	}
	(found.len(), index)
}

#[derive(Default)]
struct Report {
	tasks: Vec<Task>,
	issues: Vec<Issue>,
}

#[derive(Serialize)]
struct Issue {
	line: usize,
	message: String,
}

#[derive(Serialize)]
struct Task {
	id: String,
	line: usize,
	section: String,
	title: String,
	acceptance: String,
	after: Vec<String>,
	priority: String,
	checked: bool,
	suggested: bool,
	can_plan_setup: bool,
	setup_steps: Vec<&'static str>,
	links: Vec<String>,
	missing: Vec<String>,
	waiting_for: Vec<String>,
	action: &'static str,
	status: &'static str,
}

impl Report {
	fn actionable(&self, id: &str) -> Result<&Task, String> {
		let mut matches = self.tasks.iter().filter(|t| t.id == id);
		let task = matches
			.next()
			.ok_or("Choose a task from the current document.")?;
		if task.suggested || matches.next().is_some() {
			return Err("Use a checklist task with a unique ID.".into());
		}
		Ok(task)
	}

	fn progress(&self) -> Value {
		let count = |action: &str| self.tasks.iter().filter(|t| t.action == action).count();
		let suggested = count("suggestion");
		json!({"total":self.tasks.len() - suggested, "done":count("done"), "suggested":suggested,
			"blocked":count("blocked"), "ready":count("accept"), "setup":count("setup"), "checks":count("checks")})
	}

	fn issue(&mut self, line: usize, message: impl Into<String>) {
		self.issues.push(Issue {
			line,
			message: message.into(),
		});
	}

	// A dependency is satisfied only by a completed, unblocked task. A cycle
	// therefore cannot be made valid by editing all checkboxes at once.
	fn dependencies(&mut self) {
		let mut counts = BTreeMap::<String, usize>::new();
		for task in &self.tasks {
			*counts.entry(task.id.clone()).or_default() += 1;
		}
		let mut complete = BTreeSet::new();
		loop {
			let before = complete.len();
			for task in &self.tasks {
				if counts[&task.id] == 1
					&& task.status == "done"
					&& task.after.iter().all(|id| complete.contains(id))
				{
					complete.insert(task.id.clone());
				}
			}
			if before == complete.len() {
				break;
			}
		}
		for task in &mut self.tasks {
			task.waiting_for = task
				.after
				.iter()
				.filter(|id| !complete.contains(*id))
				.cloned()
				.collect();
			let reason = if counts[&task.id] > 1 {
				Some(format!("Duplicate task ID '{}'.", task.id))
			} else if let Some(id) = task.after.iter().find(|id| !counts.contains_key(*id)) {
				Some(format!("Unknown prerequisite '{id}'."))
			} else if task.after.iter().any(|id| !complete.contains(id)) {
				Some(format!(
					"Complete the prerequisites for '{}' or remove circular links.",
					task.id
				))
			} else {
				None
			};
			if let Some(message) = reason {
				task.status = "blocked";
				task.can_plan_setup = false;
				if !task.suggested {
					task.action = "blocked";
				}
				self.issues.push(Issue {
					line: task.line,
					message,
				});
			}
		}
	}
}

// Suggestions are navigation hints only. Only author-provided links count as evidence.
fn setup_suggestions(title: &str, refs: &[String]) -> Vec<&'static str> {
	let requested: Vec<_> = runtime::editor::game_builder::GAME_BUILDER_STEPS
		.into_iter()
		.filter(|step| {
			refs.iter()
				.any(|link| link.strip_prefix("setup:") == Some(*step))
		})
		.collect();
	if !requested.is_empty() {
		return requested;
	}
	let lower = title.to_lowercase();
	let words: BTreeSet<_> = lower.split(|ch: char| !ch.is_alphanumeric()).collect();
	let has = |terms: &[&str]| terms.iter().any(|term| words.contains(term));
	let mut steps = Vec::new();
	if has(&["player", "controller", "jump", "movement", "walk"]) {
		steps.push("player");
	}
	if has(&["camera", "fov", "viewpoint"]) {
		steps.push("camera");
	}
	if has(&["input", "controls", "bindings", "keyboard", "gamepad"]) {
		steps.push("input");
	}
	if has(&["spawn", "spawning", "respawn"])
		|| (words.contains("player") && has(&["start", "starts", "begin", "begins"]))
	{
		steps.push("spawn");
	}
	if has(&["map", "layout", "room", "platform", "courtyard"]) {
		steps.push("map");
	}
	if has(&["lighting", "lights", "sunlight", "shadows"]) {
		steps.push("lighting");
	}
	if has(&["npc", "npcs", "follower"]) {
		steps.push("npc");
	}
	if has(&["door", "gate"]) && has(&["key", "unlock"]) {
		steps.push("objective");
	}
	steps
}

fn prose_requirement(line: &str) -> bool {
	let lower = format!(" {} ", line.to_lowercase());
	[
		" must ",
		" should ",
		" needs to ",
		" shall ",
		" needs a ",
		" requires ",
	]
	.iter()
	.any(|pattern| lower.contains(pattern))
}

fn design_report(
	markdown: &str,
	kind: Kind,
	mut resolve: impl FnMut(&str) -> bool,
) -> Result<Report, String> {
	let mut report = Report::default();
	let mut section = String::new();
	let mut headings = BTreeMap::new();
	let mut title_seen = false;
	let mut fence = None;
	let mut links = 0;
	for (index, raw) in markdown.lines().enumerate() {
		let line = index + 1;
		let text = raw.trim();
		if let Some(marker) = fence {
			if text.starts_with(marker) {
				fence = None;
			}
			continue;
		}
		if let Some(marker) = ["```", "~~~"]
			.into_iter()
			.find(|delimiter| text.starts_with(delimiter))
		{
			fence = Some(marker);
			continue;
		}
		if text.is_empty() {
			continue;
		}
		if let Some(name) = text.strip_prefix("# ") {
			if title_seen {
				report.issue(line, "Multiple document titles. Use ## for sections.");
			}
			title_seen = !name.trim().is_empty();
			continue;
		}
		if let Some(name) = text.strip_prefix("## ") {
			section = name.trim().chars().take(96).collect();
			if headings
				.insert(section.to_lowercase(), (line, false))
				.is_some()
			{
				report.issue(line, format!("Duplicate section '{section}'."));
			}
			continue;
		}
		if let Some((_, filled)) = headings.get_mut(&section.to_lowercase()) {
			*filled = true;
		}
		let mut rest = text;
		let mut description = String::new();
		let mut task_id = None;
		let mut after = Vec::new();
		let mut priority = "normal".to_owned();
		let mut refs = Vec::new();
		let mut missing = Vec::new();
		let issues_before = report.issues.len();
		let mut missing_steps = 0;
		let mut missing_checks = 0;
		while let Some((before, link)) = rest.split_once("[[") {
			links += 1;
			if links > MAX_LINKS {
				return Err("Use up to 256 links in one design document.".into());
			}
			description.push_str(before);
			let Some((target, suffix)) = link.split_once("]]") else {
				report.issue(line, "Unclosed document link. Add ]].");
				rest = link;
				break;
			};
			rest = suffix;
			if target.is_empty() || target.len() > 384 {
				report.issue(line, "Links require 1 to 384 bytes.");
				continue;
			}
			match target.split_once(':') {
				Some(("task", id)) if store::valid_id(id) && task_id.is_none() => {
					task_id = Some(id.to_owned())
				}
				Some(("after", id)) if store::valid_id(id) => after.push(id.to_owned()),
				Some(("priority", value @ ("high" | "normal" | "low"))) => {
					priority = value.to_owned()
				}
				Some((
					"entity" | "asset" | "scene" | "setup" | "doc" | "blueprint" | "bucket"
					| "layer" | "drawing" | "check" | "binding",
					_,
				)) => {
					if !resolve(target) {
						missing.push(target.to_owned());
						if target.strip_prefix("setup:").is_some_and(|step| {
							runtime::editor::game_builder::GAME_BUILDER_STEPS.contains(&step)
						}) {
							missing_steps += 1;
						} else if target
							.strip_prefix("check:")
							.is_some_and(super::project_plan::known_check)
						{
							missing_checks += 1;
						}
						report.issue(line, format!("Missing or incomplete link [[{target}]]."));
					}
					refs.push(target.to_owned());
				}
				_ => report.issue(line, format!("Unknown or invalid link [[{target}]].")),
			}
		}
		description.push_str(rest);
		let trimmed = description.trim();
		let (checked, suggested, body) = if let Some(body) = trimmed.strip_prefix("- [ ]") {
			(false, false, body)
		} else if let Some(body) = trimmed
			.strip_prefix("- [x]")
			.or_else(|| trimmed.strip_prefix("- [X]"))
		{
			(true, false, body)
		} else if prose_requirement(trimmed) {
			(false, true, trimmed)
		} else {
			continue;
		};
		if report.tasks.len() >= MAX_TASKS {
			return Err("Use up to 128 tasks in one document.".into());
		}
		let (title, acceptance) = body
			.split_once(" | ")
			.unwrap_or((body, "Review the result in the editor or playtest."));
		if title.trim().is_empty() {
			report.issue(line, "Add a task description.");
		}
		let id = task_id.unwrap_or_else(|| {
			format!(
				"req-{}",
				&store::hash(&format!("{section}\n{}", title.trim()))[..10]
			)
		});
		let status = if report.issues.len() != issues_before {
			"blocked"
		} else if checked {
			"done"
		} else if suggested {
			"suggested"
		} else if !refs.is_empty() {
			"review"
		} else {
			"open"
		};
		let actionable = report.issues.len() == issues_before + missing_steps + missing_checks;
		let can_plan_setup = !suggested && missing_steps > 0 && actionable;
		let action = if suggested {
			"suggestion"
		} else if can_plan_setup {
			"setup"
		} else if actionable && missing_checks > 0 {
			"checks"
		} else if status == "blocked" {
			"blocked"
		} else if checked {
			"done"
		} else {
			"accept"
		};
		report.tasks.push(Task {
			id,
			line,
			section: section.clone(),
			title: title.trim().chars().take(320).collect(),
			acceptance: acceptance.trim().chars().take(320).collect(),
			after,
			priority,
			checked,
			suggested,
			// An absent setup module is precisely what a plan can offer to add.
			// Broken references and unmet prerequisites must still block that plan.
			can_plan_setup,
			setup_steps: setup_suggestions(title, &refs),
			missing,
			waiting_for: vec![],
			action,
			links: refs,
			status,
		});
	}
	if !title_seen {
		report.issue(1, "Start with a # title.");
	}
	if fence.is_some() {
		report.issue(markdown.lines().count(), "Close the Markdown code fence.");
	}
	for required in &kind.headings()[..2] {
		match headings.get(&required.to_lowercase()) {
			Some((line, false)) => {
				report.issue(*line, format!("Complete the '{required}' section."))
			}
			None => report.issue(1, format!("Add a ## {required} section.")),
			_ => {}
		}
	}
	report.dependencies();
	Ok(report)
}

impl EditorWorkspace {
	fn validate_design(
		&self,
		id: &str,
		kind: Kind,
		markdown: &str,
		external: bool,
		evidence: &Value,
	) -> Result<Report, String> {
		let session = self.backend.session();
		let setup = session.game_builder_status();
		let scene = session.authored_document();
		let project = session.project();
		let mut catalog = None;
		let mut blueprints = None;
		let mut docs = BTreeMap::new();
		let mut checked = BTreeMap::new();
		let mut scenes = BTreeMap::new();
		let mut worlds = None;
		let mut active_bindings = None;
		design_report(markdown, kind, |target| {
			*checked.entry(target.to_owned()).or_insert_with(|| {
				let Some((category, value)) = target.split_once(':') else {
					return false;
				};
				match category {
					"check" => {
						matches!(evidence["state"].as_str(), Some("passed" | "failed"))
							&& evidence["evidence"]["checks"]
								.as_array()
								.is_some_and(|checks| {
									checks
										.iter()
										.any(|item| item["id"] == value && item["passed"] == true)
								})
					}
					"binding" => scene.bindings.get(value).is_some_and(|key| {
						active_bindings
							.get_or_insert_with(|| {
								let flags = scene.validated().ok()?.effective_activation();
								Some(
									scene
										.entities
										.iter()
										.enumerate()
										.filter(|(i, _)| {
											flags.as_ref().is_none_or(|enabled| enabled[*i])
										})
										.map(|(_, e)| &e.key)
										.collect::<std::collections::HashSet<_>>(),
								)
							})
							.as_ref()
							.is_some_and(|keys| keys.contains(key))
					}),
					"setup" => match value {
						"player" => setup.player,
						"camera" => setup.camera,
						"input" => setup.input,
						"spawn" => setup.spawn,
						"map" => setup.map,
						"lighting" => setup.lighting,
						"character" => scene.entities.iter().any(|e| {
							e.active && e.character_controller.as_ref().is_some_and(|c| c.enabled)
						}),
						"animation" => setup.animation,
						"animator" => scene
							.entities
							.iter()
							.any(|e| e.active && e.animator.as_ref().is_some_and(|c| c.enabled)),
						"npc" => setup.npc,
						"objective" => setup.objective,
						"supplies" => setup.supplies,
						"navigation" => scene
							.navigation
							.as_ref()
							.is_some_and(|n| !n.source().cells.is_empty()),
						"terrain" => scene.entities.iter().any(|e| {
							e.active && e.terrain_tile.as_ref().is_some_and(|c| c.enabled)
						}),
						"environment" => project
							.environment_profile_for(session.active_scene_id())
							.is_some(),
						"audio" => scene.entities.iter().any(|e| {
							e.active && e.audio_source.as_ref().is_some_and(|c| c.enabled)
						}),
						"ui" => project.game_hud.is_some() || project.game_pause_ui.is_some(),
						"physics" => {
							project.physics_layers.is_some()
								|| project
									.rigid_body_scenes
									.iter()
									.any(|p| &p.scene_id == session.active_scene_id())
						}
						"gameplay" => {
							project.gameplay_module.is_some()
								|| scene.entities.iter().any(|e| {
									e.active
										&& (!e.native_behaviors.is_empty()
											|| !e.scripts.is_empty() || e.interactable.is_some())
								})
						}
						_ => false,
					},
					"scene" => session
						.project()
						.scenes
						.iter()
						.any(|s| s.id().as_str() == value),
					"entity" => {
						let Some((scene, key)) = value.split_once('/') else {
							return false;
						};
						let Some(scene_id) = session
							.project()
							.scenes
							.iter()
							.find(|s| s.id().as_str() == scene)
							.map(|s| s.id())
						else {
							return false;
						};
						scenes
							.entry(scene.to_owned())
							.or_insert_with(|| session.scene_document(scene_id).ok())
							.as_ref()
							.is_some_and(|doc| doc.entities.iter().any(|e| e.key.as_str() == key))
					}
					"asset" => catalog
						.get_or_insert_with(|| load_catalog(&self.asset_root).ok())
						.as_ref()
						.is_some_and(|assets| {
							assets.assets.iter().any(|a| {
								a.id.as_str() == value
									&& resolve_existing(&self.asset_root, &a.path).is_ok()
							})
						}),
					"bucket" | "layer" | "drawing" => worlds
						.get_or_insert_with(|| {
							super::world_builder::library::DesignLinks::new(
								&self.asset_root,
								&scene,
							)
						})
						.contains(category, value),
					"blueprint" => blueprints
						.get_or_insert_with(|| {
							store::list(&self.asset_root, "blueprints").unwrap_or_default()
						})
						.iter()
						.any(|id| id == value),
					"doc" => {
						let (other, heading) = value.split_once('#').unwrap_or((value, ""));
						let content = if other == id {
							markdown
						} else {
							let Some(source) = docs
								.entry(other.to_owned())
								.or_insert_with(|| self.design_text(other, external).ok())
								.as_deref()
							else {
								return false;
							};
							source
						};
						heading.is_empty()
							|| content.lines().any(|l| {
								l.strip_prefix("## ")
									.is_some_and(|h| h.trim().eq_ignore_ascii_case(heading))
							})
					}
					_ => false,
				}
			})
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project_location::ProjectLocation;
	use std::{fs, path::PathBuf};

	#[test]
	fn checklists_and_prose_keep_sources_and_require_real_verification() {
		let text="# Game\n## Vision\nExplore a courtyard.\n## Core loop\n- [ ] Configure spawn [[task:start]] [[setup:spawn]] | Spawn indoors\nThe player must find a key [[after:start]]\n~~~\n- [ ] Ignore code [[scene:nope]]\n~~~";
		assert_eq!(
			setup_suggestions("The player must start in the courtyard", &[]),
			["player", "spawn", "map"]
		);
		let draft = design_report(text, Kind::Game, |link| link == "setup:spawn").unwrap();
		assert_eq!(draft.tasks.len(), 2);
		assert_eq!(draft.tasks[0].status, "review");
		assert_eq!(draft.tasks[0].line, 5);
		assert_eq!(draft.tasks[0].setup_steps, ["spawn"]);
		assert_eq!(draft.tasks[0].acceptance, "Spawn indoors");
		assert!(draft.tasks[1].suggested);
		assert_eq!(draft.tasks[1].status, "blocked");
		let replay = design_report(
			&text.replace("- [ ] Configure", "- [x] Configure"),
			Kind::Game,
			|_| true,
		)
		.unwrap();
		assert!(replay.issues.is_empty());
		assert_eq!(replay.tasks[0].status, "done");
		assert_eq!(replay.tasks[1].status, "suggested");
		let broken = design_report(
			&text.replace("- [ ] Configure", "- [x] Configure"),
			Kind::Game,
			|_| false,
		)
		.unwrap();
		assert!(broken.tasks.iter().all(|t| t.status == "blocked"));
	}

	#[test]
	fn validation_catches_duplicate_ids_cycles_and_blank_sections() {
		let text="# Story\n## Setting\n## Characters\n- [x] A [[task:a]] [[after:b]]\n- [x] B [[task:b]] [[after:a]]\n- [ ] C [[task:c]]\n- [ ] D [[task:c]]";
		let report = design_report(text, Kind::Story, |_| true).unwrap();
		assert!(report.tasks.iter().all(|task| task.status == "blocked"));
		assert!(report
			.issues
			.iter()
			.any(|issue| issue.line == 2 && issue.message.contains("Setting")));
		assert!(report
			.issues
			.iter()
			.any(|issue| issue.message.contains("Duplicate task ID")));
		assert!(serialize_doc(Kind::Story, &"x".repeat(MAX_BYTES)).is_err());
		assert!(
			design_report(&"[[scene:a]]".repeat(MAX_LINKS + 1), Kind::Story, |_| true).is_err()
		);
	}

	#[test]
	fn shared_documents_require_a_grant_for_the_exact_saved_revision() {
		let root = std::env::temp_dir().join(format!(
			"builder-design-{}-{}",
			std::process::id(),
			std::time::SystemTime::now()
				.duration_since(std::time::UNIX_EPOCH)
				.unwrap()
				.as_nanos()
		));
		let assets = root.join("assets");
		fs::create_dir_all(&assets).unwrap();
		let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
			.join("../../headless/tests/fixtures/agent-context-workshop/project.json");
		let mut editor = EditorWorkspace::open_project_with_notifier(
			ProjectLocation::from_manifest(&manifest).unwrap(),
			|| {},
		)
		.unwrap();
		editor.asset_root = assets;
		let local = |request| editor.builder_design(request, false);
		let external = |request| editor.builder_design(request, true);
		let markdown="# Journey\n## Setting\nA river.\n## Characters\n- [ ] Explore [[scene:north]] [[entity:north/camera]]";
		let save = json!({"action":"save","kind":"story","id":"intro","markdown":markdown});
		let created = local(save.clone()).unwrap();
		let hash = &created["hash"];
		let read = json!({"action":"read","id":"intro"});
		let share = json!({"action":"share","id":"intro","shared":true,"expected_hash":hash});
		let search = json!({"action":"search","query":"river"});
		assert!(external(read.clone()).is_err());
		assert!(external(share.clone()).is_err());
		assert_eq!(external(search.clone()).unwrap()["total"], 0);
		local(share.clone()).unwrap();
		assert_eq!(external(read.clone()).unwrap()["markdown"], markdown);
		let ranked =
			external(json!({"action":"search","query":"Where is the river in Setting?"})).unwrap();
		assert_eq!(ranked["hits"][0]["hash"], hash.clone());
		assert_eq!(ranked["hits"][0]["section"], "Setting");
		let multi = external(json!({"action":"search","query":"Where is the camera north river?"}))
			.unwrap();
		assert_eq!(multi["hits"][0]["line"], 5);
		assert_eq!(multi["hits"][1]["line"], 3);
		assert_eq!(
			external(
				json!({"action":"search","query":"Where is the camera north river?","offset":1})
			)
			.unwrap()["hits"][0]["line"],
			3
		);
		assert_eq!(
			external(search.clone()).unwrap()["hits"][0]["section"],
			"Setting"
		);
		assert_eq!(
			external(json!({"action":"tasks","id":"intro"})).unwrap()["tasks"][0]["status"],
			"review"
		);
		assert!(external(save).is_err());
		assert!(external(
			json!({"action":"validate","id":"intro","markdown":"query override","kind":"story"})
		)
		.is_err());
		let approved = vec![("intro".to_owned(), hash.as_str().unwrap().to_owned())];
		assert!(editor.design_sharing.still_shared(&approved));
		local(json!({"action":"share","id":"intro","shared":false})).unwrap();
		assert!(!editor.design_sharing.still_shared(&approved));
		assert!(external(read.clone()).is_err());
		local(share.clone()).unwrap();
		let updated = json!({"action":"save","kind":"story","id":"intro","expected_hash":hash,"markdown":"# Revised"});
		local(updated.clone()).unwrap();
		assert!(local(updated).is_err());
		assert!(local(share).is_err());
		assert!(external(read).is_err());
		assert!(editor.shared_design_ids().unwrap().is_empty());
		assert!(fs::read_dir(&editor.asset_root).unwrap().next().is_none());
		fs::remove_dir_all(root).unwrap();
	}
}
