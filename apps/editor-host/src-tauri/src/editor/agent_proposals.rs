//! Prepare scoped authored changes from a small set of explicit Agent actions.

use super::{foliage::FoliageRequest, EditorWorkspace};
use bridge::editor::{EditorCommandDto as Command, TransformDto, TransformEditDto, TransformSpace};
use glam::Vec3;
use runtime::{
	asset_catalog::AssetId,
	editor::{
		foliage::{FoliageDraft, FoliageOperation, FoliagePlacement},
		world_edit::{WorldClearDraft, WorldClearPlan},
	},
	scene_catalog::SceneId,
	scene_data::{EntityData, LightData, LightKind, SceneData},
	EntityKey,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

const MAX_TARGETS: usize = 16;
const MAX_RESULTS: usize = 12;
const MAX_RESULT_PATH_SEGMENTS: usize = 8;
const MAX_RECENT_PROPOSALS: usize = 32;
const MAX_POSITION_COMPONENT: f32 = 1_000_000.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTargetQuery {
	workspace_generation: u64,
	revision: u64,
	query: String,
}

#[derive(Serialize)]
pub struct AgentTargets {
	scene_id: SceneId,
	targets: Vec<AgentTarget>,
	truncated: bool,
}

#[derive(Serialize)]
struct AgentTarget {
	key: EntityKey,
	name: String,
	path: String,
	position: [f32; 3],
	component_kinds: Vec<&'static str>,
	editable: bool,
}

#[derive(Serialize)]
pub struct AgentPlayObservation {
	#[serde(flatten)]
	facts: AgentTargets,
	simulation_tick: u64,
	run_id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AgentProposalRequest {
	workspace_generation: u64,
	revision: u64,
	request_id: String,
	targets: Vec<EntityKey>,
	operation: AgentSceneOperation,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum AgentSceneOperation {
	MoveBy {
		delta: [f32; 3],
	},
	MoveTo {
		position: [f32; 3],
	},
	Rename {
		name: String,
	},
	CreatePointLight {
		name: String,
		position: [f32; 3],
	},
	PlaceFoliage {
		draft: FoliageDraft,
		preview_hash: String,
	},
	ThinFoliage {
		world: SceneId,
		cell_ids: Vec<SceneId>,
		trail_key: EntityKey,
		within_metres: f32,
		keep_asset_ids: Vec<AssetId>,
	},
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentProposalPreview {
	workspace_generation: u64,
	revision: u64,
	scene_id: SceneId,
	request_id: String,
	changes: Vec<AgentSceneChange>,
	#[serde(skip_serializing_if = "Option::is_none")]
	world_clear: Option<AgentWorldClearPreview>,
	#[serde(skip_serializing_if = "Option::is_none")]
	foliage_placement: Option<AgentFoliagePlacement>,
}

#[derive(Clone, Debug, Serialize)]
struct AgentFoliagePlacement {
	placements: Vec<FoliagePlacement>,
	rejected: usize,
}

#[derive(Clone, Debug, Serialize)]
struct AgentWorldClearPreview {
	trail_key: EntityKey,
	#[serde(flatten)]
	plan: WorldClearPlan,
}

#[derive(Clone, Debug, Serialize)]
struct AgentSceneChange {
	key: EntityKey,
	name: String,
	path: String,
	before: Option<AgentSceneValues>,
	after: AgentSceneValues,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct AgentSceneValues {
	name: String,
	position: [f32; 3],
}

impl From<&EntityData> for AgentSceneValues {
	fn from(entity: &EntityData) -> Self {
		Self {
			name: entity.name.clone(),
			position: entity.transform.position,
		}
	}
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentProposalApproval {
	workspace_generation: u64,
	request_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AgentProposalReceipt {
	request_id: String,
	revision: u64,
	changed: usize,
}

pub(crate) struct AgentPreviewMovement {
	pub(crate) key: EntityKey,
	pub(crate) start: Option<Vec3>,
	pub(crate) end: Vec3,
}

struct PreparedProposal {
	movements: Vec<AgentPreviewMovement>,
	request: AgentProposalRequest,
	edit: PreparedEdit,
	preview: AgentProposalPreview,
}

enum PreparedEdit {
	SceneProperties(Vec<Command>),
	ClearFoliage(WorldClearDraft),
	PlaceFoliage(FoliageRequest, String),
}

enum FinishedProposal {
	Applied(AgentProposalReceipt),
	Discarded(String),
}

impl FinishedProposal {
	fn id(&self) -> &str {
		match self {
			Self::Applied(receipt) => &receipt.request_id,
			Self::Discarded(id) => id,
		}
	}
}

#[derive(Default)]
pub(super) struct AgentProposals {
	prepared: Option<PreparedProposal>,
	finished: VecDeque<FinishedProposal>,
}

impl AgentProposals {
	fn finish(&mut self, entry: FinishedProposal) {
		if self.finished.len() == MAX_RECENT_PROPOSALS {
			self.finished.pop_front();
		}
		self.finished.push_back(entry);
	}
}

impl EditorWorkspace {
	pub(crate) fn find_agent_targets(
		&self,
		request: AgentTargetQuery,
	) -> Result<AgentTargets, String> {
		self.check_agent_authoring_scope(request.workspace_generation, request.revision)?;
		let session = self.backend.session();
		let document = session.authored_document();
		SceneTargets::new(&document).search(
			session.active_scene_id().clone(),
			&request.query,
			session.selection(),
			true,
		)
	}

	pub(crate) fn observe_agent_play(
		&self,
		request: AgentTargetQuery,
	) -> Result<AgentPlayObservation, String> {
		self.check_agent_generation(request.workspace_generation)?;
		self.check_revision(request.revision)?;
		let session = self.backend.session();
		let play = session
			.play_status()
			.ok_or("Start Play before capturing an observation")?;
		let (simulation_tick, _, _) = session
			.simulation_stats()
			.ok_or("The Play clock is unavailable")?;
		if request.query.trim().is_empty() {
			return Err("Name the object or supply its key to capture a Play observation".into());
		}
		let document = session.render_document();
		let facts =
			SceneTargets::new(&document).search(play.scene_id, &request.query, &[], false)?;
		Ok(AgentPlayObservation {
			facts,
			simulation_tick,
			run_id: play.run_id,
		})
	}

	pub(crate) fn preview_agent_proposal(
		&mut self,
		request: AgentProposalRequest,
	) -> Result<AgentProposalPreview, String> {
		self.check_agent_authoring_scope(request.workspace_generation, request.revision)?;
		validate_request_id(&request.request_id)?;
		let cache = &self.agent_proposals;
		if cache
			.finished
			.iter()
			.any(|entry| entry.id() == request.request_id)
		{
			return Err("This request is closed. Use a new preview for another edit".into());
		}
		if let Some(prepared) = cache
			.prepared
			.as_ref()
			.filter(|prepared| prepared.request.request_id == request.request_id)
		{
			return if prepared.request == request {
				Ok(prepared.preview.clone())
			} else {
				Err("The request ID already belongs to a different preview".into())
			};
		}

		let session = self.backend.session();
		if let AgentSceneOperation::PlaceFoliage {
			draft,
			preview_hash,
		} = &request.operation
		{
			if !request.targets.is_empty()
				|| !matches!(draft.operation, FoliageOperation::Paint { .. })
			{
				return Err(
					"Review a paint stroke with approved palette assets to place foliage".into(),
				);
			}
			let foliage_request = FoliageRequest {
				draft: draft.clone(),
				expected_revision: request.revision,
				expected_generation: request.workspace_generation,
			};
			let reviewed = self.review_foliage(&foliage_request, preview_hash)?;
			if reviewed.plan.placements.is_empty() {
				return Err("This stroke has no reviewed placements".into());
			}
			let preview = AgentProposalPreview {
				workspace_generation: self.generation,
				revision: request.revision,
				scene_id: session.active_scene_id().clone(),
				request_id: request.request_id.clone(),
				changes: Vec::new(),
				world_clear: None,
				foliage_placement: Some(AgentFoliagePlacement {
					placements: reviewed.plan.placements,
					rejected: reviewed.plan.rejected,
				}),
			};
			let edit = PreparedEdit::PlaceFoliage(foliage_request, preview_hash.clone());
			return Ok(self.remember_agent_preview(request, preview, Vec::new(), edit));
		}
		if let AgentSceneOperation::ThinFoliage { trail_key, .. } = &request.operation {
			if !request.targets.is_empty() {
				return Err("Choose exact world cells and one trail to thin foliage".into());
			}
			let draft = self.agent_foliage_clearance(&request.operation)?;
			let plan = session.preview_world_clear(request.revision, &draft)?;
			if plan.cells.is_empty() {
				return Err(
					"The chosen cells contain no removable foliage along this trail".into(),
				);
			}
			let movements = plan
				.cells
				.iter()
				.filter(|cell| &cell.scene_id == session.active_scene_id())
				.flat_map(|cell| &cell.removals)
				.take(128)
				.map(|removal| AgentPreviewMovement {
					key: removal.object_key.clone(),
					start: None,
					end: Vec3::from_array(removal.position),
				})
				.collect();
			let preview = AgentProposalPreview {
				workspace_generation: self.generation,
				revision: request.revision,
				scene_id: session.active_scene_id().clone(),
				request_id: request.request_id.clone(),
				changes: Vec::new(),
				world_clear: Some(AgentWorldClearPreview {
					trail_key: trail_key.clone(),
					plan,
				}),
				foliage_placement: None,
			};
			return Ok(self.remember_agent_preview(
				request,
				preview,
				movements,
				PreparedEdit::ClearFoliage(draft),
			));
		}

		let document = session.authored_document();
		let targets = SceneTargets::new(&document);
		let creating = matches!(
			request.operation,
			AgentSceneOperation::CreatePointLight { .. }
		);
		let (entities, creation) = if creating {
			if !request.targets.is_empty() {
				return Err(
					"Creating a point light uses a scene position, without a target object".into(),
				);
			}
			(Vec::new(), Some(EntityKey::generate()))
		} else {
			(targets.resolve_all(&request.targets)?, None)
		};
		let commands = request.operation.commands(&entities, creation.as_ref())?;
		let preview_scene = self
			.backend
			.preview_scene_property_batch(request.revision, commands.clone())?;
		let new_entities = SceneTargets::new(&preview_scene);
		let mut changes = entities
			.into_iter()
			.filter_map(|entity| {
				let revised = new_entities.entities.get(entity.key.as_str())?;
				let before = AgentSceneValues::from(entity);
				let after = AgentSceneValues::from(*revised);
				(before != after).then(|| AgentSceneChange {
					key: entity.key.clone(),
					name: entity.name.clone(),
					path: targets.path(entity),
					before: Some(before),
					after,
				})
			})
			.collect::<Vec<_>>();
		if let Some(key) = creation {
			let light = new_entities
				.entities
				.get(key.as_str())
				.ok_or("The preview did not create its scheduled light")?;
			changes.push(AgentSceneChange {
				key,
				name: light.name.clone(),
				path: new_entities.path(light),
				before: None,
				after: AgentSceneValues::from(*light),
			});
		}
		if changes.is_empty() {
			return Err("The selected objects already have the requested values".into());
		}
		let movements = preview_movements(&document, &preview_scene, &changes)?;
		let preview = AgentProposalPreview {
			workspace_generation: self.generation,
			revision: request.revision,
			scene_id: session.active_scene_id().clone(),
			request_id: request.request_id.clone(),
			changes,
			world_clear: None,
			foliage_placement: None,
		};
		Ok(self.remember_agent_preview(
			request,
			preview,
			movements,
			PreparedEdit::SceneProperties(commands),
		))
	}

	fn agent_foliage_clearance(
		&self,
		operation: &AgentSceneOperation,
	) -> Result<WorldClearDraft, String> {
		let AgentSceneOperation::ThinFoliage {
			world,
			cell_ids,
			trail_key,
			within_metres,
			keep_asset_ids,
		} = operation
		else {
			return Err("This Agent operation requires an explicit trail and cells".into());
		};
		if !(0.05..=64.).contains(within_metres) {
			return Err("Use a distance of 0.05–64 m from the trail centerline".into());
		}
		let (_, trail) = self
			.world_trail_recipes(world)?
			.into_iter()
			.find(|(key, _)| key == trail_key)
			.ok_or("Choose an existing trail from this world")?;
		trail.validate()?;
		Ok(WorldClearDraft {
			world: world.clone(),
			points_xz: trail.points.into_iter().map(|[x, _, z]| [x, z]).collect(),
			width_metres: within_metres * 2.,
			cell_ids: Some(cell_ids.clone()),
			keep_asset_ids: keep_asset_ids.clone(),
		})
	}

	fn remember_agent_preview(
		&mut self,
		request: AgentProposalRequest,
		preview: AgentProposalPreview,
		movements: Vec<AgentPreviewMovement>,
		edit: PreparedEdit,
	) -> AgentProposalPreview {
		let cache = &mut self.agent_proposals;
		if let Some(replaced) = cache.prepared.replace(PreparedProposal {
			movements,
			request,
			edit,
			preview: preview.clone(),
		}) {
			cache.finish(FinishedProposal::Discarded(replaced.request.request_id));
		}
		preview
	}

	pub(crate) fn agent_preview_movements(&self) -> &[AgentPreviewMovement] {
		self.agent_proposals
			.prepared
			.as_ref()
			.filter(|prepared| {
				self.check_agent_authoring_scope(self.generation, prepared.request.revision)
					.is_ok() && self.backend.session().active_scene_id() == &prepared.preview.scene_id
			})
			.map_or(&[], |prepared| prepared.movements.as_slice())
	}

	pub(crate) fn discard_agent_proposal(
		&mut self,
		approval: AgentProposalApproval,
	) -> Result<bool, String> {
		self.check_agent_generation(approval.workspace_generation)?;
		validate_request_id(&approval.request_id)?;
		if self
			.agent_proposals
			.prepared
			.as_ref()
			.is_some_and(|prepared| prepared.request.request_id == approval.request_id)
		{
			self.agent_proposals.prepared = None;
			self.agent_proposals
				.finish(FinishedProposal::Discarded(approval.request_id));
			Ok(true)
		} else {
			Ok(false)
		}
	}

	pub(crate) fn approve_agent_proposal(
		&mut self,
		approval: AgentProposalApproval,
	) -> Result<(AgentProposalReceipt, u64), String> {
		self.check_agent_generation(approval.workspace_generation)?;
		validate_request_id(&approval.request_id)?;
		if let Some(finished) = self
			.agent_proposals
			.finished
			.iter()
			.find(|entry| entry.id() == approval.request_id)
		{
			return match finished {
				FinishedProposal::Applied(receipt) => {
					Ok((receipt.clone(), self.backend.change_cursor()))
				}
				FinishedProposal::Discarded(_) => {
					Err("This preview was discarded. Start a new preview".into())
				}
			};
		}
		let prepared = self
			.agent_proposals
			.prepared
			.as_ref()
			.filter(|value| value.request.request_id == approval.request_id)
			.ok_or("This preview expired. Preview the current scene again before applying")?;
		self.check_agent_authoring_scope(approval.workspace_generation, prepared.request.revision)?;
		let session = self.backend.session();
		if session.active_scene_id() != &prepared.preview.scene_id {
			return Err("The active scene changed. Preview the new scene before applying".into());
		}
		let changed = prepared.preview.foliage_placement.as_ref().map_or_else(
			|| {
				prepared.preview.world_clear.as_ref().map_or_else(
					|| prepared.preview.changes.len(),
					|clearance| {
						clearance
							.plan
							.cells
							.iter()
							.map(|cell| cell.removals.len())
							.sum()
					},
				)
			},
			|placement| placement.placements.len(),
		);
		let revision = prepared.request.revision;
		let receipt = match &prepared.edit {
			PreparedEdit::SceneProperties(commands) => self
				.backend
				.apply_scene_property_batch(revision, commands.clone())
				.map_err(|error| error.to_string())?,
			PreparedEdit::PlaceFoliage(request, hash) => {
				let request = request.clone();
				let hash = hash.clone();
				self.apply_foliage_receipt(&request, &hash)?
			}
			PreparedEdit::ClearFoliage(draft) => {
				let current = self.agent_foliage_clearance(&prepared.request.operation)?;
				if draft != &current {
					return Err(
						"The trail changed. Start a new foliage preview before applying".into(),
					);
				}
				self.backend
					.apply_world_clear(revision, &current)
					.map_err(|error| error.to_string())?
			}
		};
		let applied = AgentProposalReceipt {
			request_id: approval.request_id,
			revision: receipt.revision,
			changed,
		};
		if receipt.changes.topology_changed || receipt.changes.full_resync {
			self.cache_bounds();
		}
		let cache = &mut self.agent_proposals;
		cache.prepared = None;
		cache.finish(FinishedProposal::Applied(applied.clone()));
		Ok((applied, receipt.change_cursor))
	}

	fn check_agent_generation(&self, generation: u64) -> Result<(), String> {
		if self.generation != generation {
			return Err("This request belongs to an earlier project workspace".into());
		}
		Ok(())
	}

	fn check_agent_authoring_scope(&self, generation: u64, revision: u64) -> Result<(), String> {
		self.check_agent_generation(generation)?;
		if self.backend.session().revision() != revision {
			return Err("The scene changed. Refresh its targets and preview again".into());
		}
		if self.backend.session().is_playing() || self.backend.session().has_transaction() {
			return Err("Stop Play or finish the current edit to prepare authored changes".into());
		}
		Ok(())
	}
}

impl AgentSceneOperation {
	fn commands(
		&self,
		targets: &[&EntityData],
		creation: Option<&EntityKey>,
	) -> Result<Vec<Command>, String> {
		match self {
			Self::CreatePointLight { name, position } => {
				validate_local_position(*position)?;
				let key = creation
					.ok_or("The point light's identity could not be reserved")?
					.clone();
				if name.trim().is_empty() || name.len() > 1024 || name.chars().any(char::is_control)
				{
					return Err("Choose a valid name for the new point light".into());
				}
				let mut light = LightData::new(key, name.clone(), LightKind::Point);
				light.position = *position;
				Ok(vec![Command::UpsertLight { light }])
			}
			Self::ThinFoliage { .. } | Self::PlaceFoliage { .. } => {
				Err("Preview this operation through the world clearance planner".into())
			}
			Self::Rename { name } => {
				if targets.len() != 1 {
					return Err("Choose exactly one object to rename".into());
				}
				Ok(vec![Command::Rename {
					key: targets[0].key.as_str().to_owned(),
					name: name.clone(),
				}])
			}
			Self::MoveBy { .. } | Self::MoveTo { .. } => {
				let edits = targets
					.iter()
					.map(|entity| {
						let authored = &entity.transform;
						let position = match self {
							Self::MoveBy { delta } => {
								std::array::from_fn(|i| authored.position[i] + delta[i])
							}
							Self::MoveTo { position } => *position,
							Self::Rename { .. }
							| Self::CreatePointLight { .. }
							| Self::ThinFoliage { .. }
							| Self::PlaceFoliage { .. } => {
								unreachable!("non-movement operations are handled above")
							}
						};
						validate_local_position(position)?;
						Ok(TransformEditDto {
							key: entity.key.as_str().to_owned(),
							transform: TransformDto {
								position,
								rotation: authored.rotation,
								scale: authored.scale,
							},
						})
					})
					.collect::<Result<Vec<_>, String>>()?;
				Ok(vec![Command::SetTransforms {
					edits,
					space: TransformSpace::Local,
					snap: false,
				}])
			}
		}
	}
}

pub(super) struct SceneTargets<'a> {
	scene: &'a SceneData,
	entities: HashMap<&'a str, &'a EntityData>,
	folders: HashMap<&'a str, &'a runtime::scene_data::FolderRecord>,
	linked: HashSet<&'a EntityKey>,
}

impl<'a> SceneTargets<'a> {
	pub(super) fn new(scene: &'a SceneData) -> Self {
		let entities = scene
			.entities
			.iter()
			.map(|entity| (entity.key.as_str(), entity))
			.collect();
		let folders = scene
			.organization
			.folders
			.iter()
			.map(|folder| (folder.id.as_str(), folder))
			.collect();
		let linked = scene
			.entities
			.iter()
			.filter_map(|entity| {
				entity
					.linked_prefab
					.as_ref()
					.map(|link| (&entity.key, link))
			})
			.flat_map(|(anchor, link)| std::iter::once(anchor).chain(link.entity_map.values()))
			.collect();
		Self {
			scene,
			entities,
			folders,
			linked,
		}
	}

	fn resolve_all(&self, keys: &[EntityKey]) -> Result<Vec<&'a EntityData>, String> {
		if keys.is_empty() || keys.len() > MAX_TARGETS {
			return Err("Choose between one and sixteen scene objects".into());
		}
		let mut seen = HashSet::new();
		keys.iter()
			.map(|key| {
				if !seen.insert(key) {
					return Err("Choose each target only once".into());
				}
				if self.linked.contains(key) {
					return Err(
						"Open the linked Prop's Inspector to edit its instance or source".into(),
					);
				}
				self.entities.get(key.as_str()).copied().ok_or_else(|| {
					format!("The object {} is unavailable in this scene", key.as_str())
				})
			})
			.collect()
	}

	fn search(
		&self,
		scene_id: SceneId,
		query: &str,
		selection: &[EntityKey],
		editable: bool,
	) -> Result<AgentTargets, String> {
		if query.len() > 512 || query.chars().any(char::is_control) {
			return Err("Target search supports at most 512 bytes of searchable text".into());
		}
		let query = query.trim();
		let folded = query.to_lowercase();
		let selected: HashSet<_> = selection.iter().collect();
		let mut hits = self
			.scene
			.entities
			.iter()
			.filter_map(|entity| {
				let key = entity.key.as_str();
				if query.is_empty() {
					return Some((u8::from(!selected.contains(&entity.key)), entity));
				}
				let name = entity.name.to_lowercase();
				let folded_key = key.to_lowercase();
				let rank = if query == key {
					0
				} else if folded == name || folded == folded_key {
					1
				} else if name.starts_with(&folded) || folded_key.starts_with(&folded) {
					2
				} else if name.contains(&folded)
					|| folded_key.contains(&folded)
					|| (query.contains('/') && self.path(entity).to_lowercase().contains(&folded))
				{
					3
				} else {
					return None;
				};
				Some((rank, entity))
			})
			.collect::<Vec<_>>();
		let compare = |a: &(u8, &EntityData), b: &(u8, &EntityData)| {
			a.0.cmp(&b.0)
				.then_with(|| a.1.key.as_str().cmp(b.1.key.as_str()))
		};
		let truncated = hits.len() > MAX_RESULTS;
		if truncated {
			hits.select_nth_unstable_by(MAX_RESULTS, compare);
			hits.truncate(MAX_RESULTS);
		}
		hits.sort_unstable_by(compare);
		let targets = hits
			.into_iter()
			.map(|(_, entity)| AgentTarget {
				key: entity.key.clone(),
				name: entity.name.clone(),
				path: self.path(entity),
				position: entity.transform.position,
				component_kinds: entity
					.component_records()
					.iter()
					.map(|record| record.type_id())
					.collect(),
				editable: editable && !self.linked.contains(&entity.key),
			})
			.collect();
		Ok(AgentTargets {
			scene_id,
			targets,
			truncated,
		})
	}

	pub(super) fn path(&self, mut entity: &'a EntityData) -> String {
		let mut segments = vec![entity.name.as_str()];
		while let Some(parent) = entity.parent.as_ref() {
			if segments.len() >= MAX_RESULT_PATH_SEGMENTS {
				segments.push("…");
				break;
			}
			let Some(&resolved) = self.entities.get(parent.as_str()) else {
				break;
			};
			entity = resolved;
			segments.push(&entity.name);
		}
		let mut folder = self.scene.organization.root_membership.get(&entity.key);
		while let Some(resolved) = folder.and_then(|id| self.folders.get(id.as_str())) {
			if segments.len() >= MAX_RESULT_PATH_SEGMENTS {
				segments.push("…");
				break;
			}
			segments.push(&resolved.name);
			folder = resolved.parent.as_ref();
		}
		segments.reverse();
		segments.join(" / ")
	}
}

fn preview_movements(
	before: &SceneData,
	after: &SceneData,
	changes: &[AgentSceneChange],
) -> Result<Vec<AgentPreviewMovement>, String> {
	if changes.iter().all(|change| {
		change
			.before
			.as_ref()
			.is_some_and(|from| from.position == change.after.position)
	}) {
		return Ok(Vec::new());
	}
	let before_world = before.world_matrices()?;
	let after_world = after.world_matrices()?;
	let after_indices: HashMap<_, _> = after
		.entities
		.iter()
		.enumerate()
		.map(|(index, entity)| (&entity.key, index))
		.collect();
	// New lights append to the scene; preexisting objects retain their indices.
	Ok(changes
		.iter()
		.filter_map(|change| {
			let index = *after_indices.get(&change.key)?;
			let start = change
				.before
				.as_ref()
				.map(|_| before_world[index].w_axis.truncate());
			let end = after_world[index].w_axis.truncate();
			(start != Some(end)).then_some(AgentPreviewMovement {
				key: change.key.clone(),
				start,
				end,
			})
		})
		.collect())
}

fn validate_local_position(position: [f32; 3]) -> Result<(), String> {
	if position
		.iter()
		.all(|value| value.is_finite() && value.abs() <= MAX_POSITION_COMPONENT)
	{
		Ok(())
	} else {
		Err("Local position must be finite and within the Agent's scene bounds".into())
	}
}

fn validate_request_id(id: &str) -> Result<(), String> {
	if id.is_empty()
		|| id.len() > 64
		|| !id
			.bytes()
			.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
	{
		return Err("The Agent request ID is invalid".into());
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project_location::ProjectLocation;
	use bridge::editor::EditorCommandRequest;
	use std::path::PathBuf;

	fn workshop() -> EditorWorkspace {
		let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
			.join("../../headless/tests/fixtures/agent-context-workshop/project.json");
		let project = ProjectLocation::from_manifest(&manifest).unwrap();
		EditorWorkspace::open_project_with_notifier(project, || {}).unwrap()
	}

	fn revision(workspace: &EditorWorkspace) -> u64 {
		workspace.backend.session().revision()
	}

	fn command(workspace: &mut EditorWorkspace, command: Command) {
		workspace
			.execute_receipt(EditorCommandRequest {
				expected_revision: revision(workspace),
				command,
			})
			.unwrap();
	}

	fn query(workspace: &EditorWorkspace, query: &str) -> AgentTargetQuery {
		AgentTargetQuery {
			workspace_generation: workspace.generation,
			revision: revision(workspace),
			query: query.into(),
		}
	}

	fn move_request(workspace: &EditorWorkspace, id: &str) -> AgentProposalRequest {
		AgentProposalRequest {
			workspace_generation: workspace.generation,
			revision: revision(workspace),
			request_id: id.into(),
			targets: vec![
				EntityKey::new("status-sphere").unwrap(),
				EntityKey::new("camera").unwrap(),
			],
			operation: AgentSceneOperation::MoveBy {
				delta: [0.0, 1.0, -0.5],
			},
		}
	}

	fn approve(
		workspace: &mut EditorWorkspace,
		id: &str,
	) -> Result<(AgentProposalReceipt, u64), String> {
		workspace.approve_agent_proposal(AgentProposalApproval {
			workspace_generation: workspace.generation,
			request_id: id.into(),
		})
	}

	#[test]
	fn preview_keeps_the_scene_and_approval_applies_one_undoable_change() {
		let mut workspace = workshop();
		command(
			&mut workspace,
			Command::Select {
				keys: vec!["status-sphere".into()],
			},
		);
		let before = workspace.backend.session().authored_document();
		let selection = workspace.backend.session().selection().to_vec();
		let cursor = workspace.backend.change_cursor();
		let request = move_request(&workspace, "move-workshop-objects");
		let preview = workspace.preview_agent_proposal(request.clone()).unwrap();
		assert_eq!(preview.changes.len(), 2);
		assert_eq!(
			preview.changes[0].before.as_ref().unwrap().position,
			[-2.0, 0.7, 0.0]
		);
		assert_eq!(preview.changes[0].after.position, [-2.0, 1.7, -0.5]);
		assert_eq!(revision(&workspace), request.revision);
		assert_eq!(workspace.backend.change_cursor(), cursor);
		assert_eq!(workspace.backend.session().authored_document(), before);

		let mut changed_request = request.clone();
		changed_request.operation = AgentSceneOperation::MoveTo {
			position: [10.0, 0.0, 0.0],
		};
		assert!(workspace.preview_agent_proposal(changed_request).is_err());

		let (receipt, changed_cursor) = approve(&mut workspace, &request.request_id).unwrap();
		assert_eq!(receipt.changed, 2);
		assert_eq!(receipt.revision, request.revision + 1);
		assert_eq!(changed_cursor, cursor + 1);
		assert_eq!(workspace.backend.session().selection(), selection);
		let result = workspace
			.find_agent_targets(query(&workspace, "camera"))
			.unwrap();
		assert_eq!(result.targets[0].position, [0.0, 2.8, 4.5]);
		assert_eq!(
			approve(&mut workspace, &request.request_id).unwrap(),
			(receipt.clone(), changed_cursor)
		);

		command(&mut workspace, Command::Undo);
		assert_eq!(workspace.backend.session().authored_document(), before);
		assert_eq!(workspace.backend.session().selection(), selection);
		assert_eq!(
			approve(&mut workspace, &request.request_id).unwrap().0,
			receipt
		);
		assert_eq!(workspace.backend.session().authored_document(), before);
	}

	#[test]
	fn exact_keys_rank_first_and_ambiguous_names_keep_both_matches() {
		let mut workspace = workshop();
		command(
			&mut workspace,
			Command::Rename {
				key: "camera".into(),
				name: "Signal Cap".into(),
			},
		);
		let names = workspace
			.find_agent_targets(query(&workspace, "Signal Cap"))
			.unwrap();
		let keys: Vec<_> = names
			.targets
			.iter()
			.map(|target| target.key.as_str())
			.collect();
		assert_eq!(keys, ["camera", "status-sphere"]);
		let exact = workspace
			.find_agent_targets(query(&workspace, "status-sphere"))
			.unwrap();
		assert_eq!(exact.targets[0].key.as_str(), "status-sphere");
		assert_eq!(
			exact.targets[0].component_kinds,
			[runtime::components::MESH_TYPE]
		);
		assert!(exact.targets[0].editable);
		assert!(!exact.truncated);
	}

	#[test]
	fn conflicting_revision_and_workspace_cannot_adopt_a_preview() {
		let mut workspace = workshop();
		let request = move_request(&workspace, "stale");
		workspace.preview_agent_proposal(request.clone()).unwrap();
		let prior = workspace.backend.session().authored_document();
		let mut unrelated = workshop();
		assert!(unrelated
			.approve_agent_proposal(AgentProposalApproval {
				workspace_generation: workspace.generation,
				request_id: request.request_id.clone(),
			})
			.is_err());
		command(
			&mut workspace,
			Command::Select {
				keys: vec!["camera".into()],
			},
		);
		assert!(approve(&mut workspace, &request.request_id)
			.unwrap_err()
			.contains("scene changed"));
		assert_eq!(workspace.backend.session().authored_document(), prior);
	}

	#[test]
	fn core_batch_discards_an_earlier_edit_when_the_next_is_rejected() {
		let mut workspace = workshop();
		let before = workspace.backend.session().authored_document();
		let cursor = workspace.backend.change_cursor();
		let expected = revision(&workspace);
		let commands = vec![
			Command::Rename {
				key: "camera".into(),
				name: "Changed".into(),
			},
			Command::Rename {
				key: "missing-object".into(),
				name: "Absent".into(),
			},
		];
		assert!(workspace
			.backend
			.apply_scene_property_batch(expected, commands)
			.is_err());
		assert_eq!(workspace.backend.session().authored_document(), before);
		assert_eq!(revision(&workspace), expected);
		assert_eq!(workspace.backend.change_cursor(), cursor);
		assert!(workspace
			.backend
			.preview_scene_property_batch(expected, vec![Command::DeleteSelection],)
			.is_err());
	}

	#[test]
	fn point_light_preview_keeps_one_stable_object_and_discard_revokes_approval() {
		let mut workspace = workshop();
		let initial = workspace.backend.session().authored_document();
		let mut request = move_request(&workspace, "place-lamp");
		request.targets.clear();
		request.operation = AgentSceneOperation::CreatePointLight {
			name: "Door Lamp".into(),
			position: [1.0, 3.0, -2.0],
		};
		let preview = workspace.preview_agent_proposal(request.clone()).unwrap();
		assert!(preview.changes[0].before.is_none());
		assert_eq!(preview.changes[0].after.position, [1.0, 3.0, -2.0]);
		assert_eq!(workspace.backend.session().authored_document(), initial);
		let ghost = &workspace.agent_preview_movements()[0];
		assert!(ghost.start.is_none());
		assert_eq!(ghost.end, Vec3::new(1.0, 3.0, -2.0));
		let ghost_key = ghost.key.clone();
		assert_eq!(
			workspace
				.preview_agent_proposal(request.clone())
				.unwrap()
				.changes[0]
				.key,
			ghost_key
		);
		assert!(workspace
			.discard_agent_proposal(AgentProposalApproval {
				workspace_generation: workspace.generation,
				request_id: request.request_id.clone(),
			})
			.unwrap());
		assert!(workspace.agent_preview_movements().is_empty());
		assert!(approve(&mut workspace, &request.request_id).is_err());
		assert!(workspace.preview_agent_proposal(request.clone()).is_err());

		request.request_id = "place-confirmed-lamp".into();
		let preview = workspace.preview_agent_proposal(request.clone()).unwrap();
		let key = &preview.changes[0].key;
		assert_eq!(
			approve(&mut workspace, &request.request_id)
				.unwrap()
				.0
				.changed,
			1
		);
		let scene = workspace.backend.session().authored_document();
		let lamp = scene
			.entities
			.iter()
			.find(|entity| &entity.key == key)
			.unwrap();
		assert_eq!(lamp.name, "Door Lamp");
		assert!(lamp.light.is_some());
		assert_eq!(scene.entities.len(), initial.entities.len() + 1);
		assert_eq!(
			approve(&mut workspace, &request.request_id)
				.unwrap()
				.0
				.changed,
			1
		);
		assert_eq!(
			workspace
				.backend
				.session()
				.authored_document()
				.entities
				.len(),
			scene.entities.len()
		);
		command(&mut workspace, Command::Undo);
		assert_eq!(workspace.backend.session().authored_document(), initial);
	}

	#[test]
	fn play_observation_is_read_only_and_scoped_to_a_running_scene() {
		let mut workspace = workshop();
		assert!(workspace
			.observe_agent_play(query(&workspace, "status-sphere"))
			.is_err());
		let before = workspace.backend.session().authored_document();
		command(&mut workspace, Command::StartPlay);
		let observation = workspace
			.observe_agent_play(query(&workspace, "status-sphere"))
			.unwrap();
		assert_eq!(observation.facts.scene_id.as_str(), "north");
		assert_eq!(observation.simulation_tick, 0);
		assert_eq!(observation.facts.targets.len(), 1);
		assert!(!observation.facts.targets[0].editable);
		assert!(!observation.run_id.is_empty());
		let request = move_request(&workspace, "cannot-edit-play");
		assert!(workspace.preview_agent_proposal(request).is_err());
		assert_eq!(workspace.backend.session().authored_document(), before);
	}
}
