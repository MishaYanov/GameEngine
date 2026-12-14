//! Native editor interaction ownership, independent of the window and DOM.
mod authoring;
#[path = "collider_visuals.rs"]
mod collider_visuals;
mod game_input;
mod isolation;
mod light_visuals;
mod navigation;
mod overlays;
mod navigation_overlay;
mod surface_snap;
mod terrain;

pub(crate) use game_input::GameCameraCapture;

use std::{
	cell::{Ref, RefCell},
	collections::{BTreeMap, BTreeSet, HashMap, HashSet},
	sync::Arc,
	time::Instant,
};

use bridge::editor::{
	EditorCommandDto as Command, EditorCommandRequest, TransformDto, TransformEditDto,
	TransformSpace, ViewportInputDto, ViewportModifiersDto,
};
use bridge::viewport::*;
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use renderer::{vulkan::EditorPickGeometry, EditorGrid, EditorLine, EditorVisuals};
use runtime::camera_input::{CameraInputOwner, CameraIntent};
use runtime::{scene::Scene, simulation_session::TickOutcome, BackendError, Bounds3};

use crate::editor::{AssetTicket, EditorWorkspace};
use crate::viewport_tools::{
	self as tools, EditorCamera, Gizmo, GizmoDrag, GizmoDragTargets, PickTarget, SingleScaleTarget,
	TransformTarget,
};

const TRANSFORM_LABEL: &str = "Viewport transform";
const MAX_VIEW_BOOKMARKS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavigationMode {
	Orbit,
	Pan,
	Dolly,
	Fly,
}
struct Navigation {
	mode: NavigationMode,
	previous: Vec2,
	button: Option<&'static str>,
	walk_origin: Option<EditorCamera>,
	fly_shift: bool,
	fly_boost_seconds: f32,
	context_press: Option<ContextPress>,
}
struct ContextPress {
	started: Instant,
	origin: Vec2,
	threshold: f32,
	fly_motion: Vec2,
	revision: u64,
}

pub(crate) struct SceneContextClick {
	pub workspace_generation: u64,
	pub revision: u64,
	pub scene_id: runtime::scene_catalog::SceneId,
	pub normalized: [f64; 2],
	pub position: Option<[f32; 3]>,
	pub play_position: Option<[f32; 3]>,
	pub measurement_position: Option<[f32; 3]>,
}

struct Click {
	start: [f64; 2],
	current: [f64; 2],
	selection: Vec<String>,
	additive: bool,
	toggle: bool,
}
struct Placement {
	path: String,
	linked: Option<LinkedPlacement>,
	normalized: Option<[f64; 2]>,
	position: Option<Vec3>,
}
struct LinkedPlacement {
	draft_id: String,
	bindings: BTreeMap<String, runtime::EntityKey>,
	revision: u64,
	pressed: bool,
}
#[derive(Clone)]
struct MoveTarget {
	key: String,
	transform: TransformDto,
	parent_inverse: Mat4,
}
struct TransformCache {
	generation: u64,
	revision: u64,
	selection: Vec<String>,
	targets: Vec<TransformTarget>,
	active_world: Mat4,
	active_camera: Option<runtime::scene_data::CameraData>,
	active_light: Option<runtime::scene_data::LightData>,
	move_targets: Vec<MoveTarget>,
}

impl TransformCache {
	fn gizmo_drag_targets(
		&self,
		tool: ViewportTool,
		pivot: Vec3,
	) -> Result<GizmoDragTargets, String> {
		let Some(target) = self
			.move_targets
			.first()
			.filter(|_| tool == ViewportTool::Scale && self.selection.len() == 1)
		else {
			return Ok(GizmoDragTargets::World(self.targets.clone()));
		};
		let offset = self.active_world.w_axis.truncate() - pivot;
		let pivot_offset = if offset == Vec3::ZERO {
			Vec3::ZERO
		} else {
			if !target.parent_inverse.is_finite() || target.parent_inverse == Mat4::ZERO {
				return Err("Scaling around Center requires an invertible parent transform".into());
			}
			target.parent_inverse.transform_vector3(offset)
		};
		Ok(GizmoDragTargets::SingleScale(SingleScaleTarget {
			key: target.key.clone(),
			transform: target.transform.clone(),
			pivot_offset,
		}))
	}
}

pub(crate) struct ViewportInteraction {
	pub camera: EditorCamera,
	pub settings: ViewportSettingsDto,
	generation: Option<u64>,
	scene_id: String,
	bookmarks: HashMap<String, EditorCamera>,
	targets: Arc<[PickTarget]>,
	target_indices: HashMap<String, usize>,
	target_revision: Option<(u64, u64)>,
	hidden_meshes: Arc<BTreeSet<runtime::EntityKey>>,
	isolation: Option<isolation::SelectionIsolation>,
	pick_locked_meshes: BTreeSet<runtime::EntityKey>,
	restriction_revision: Option<u64>,
	initial_frame: bool,
	navigation: Option<Navigation>,
	context_click: Option<SceneContextClick>,
	drag: Option<GizmoDrag>,
	drag_visual: Option<Gizmo>,
	drag_delta: Vec3,
	drag_generation: Option<u64>,
	move_targets: Vec<MoveTarget>,
	surface_drag: Option<surface_snap::SurfaceSnapDrag>,
	transform_cache: RefCell<Option<TransformCache>>,
	collider_visuals: collider_visuals::ColliderVisuals,
	navigation_overlay: navigation_overlay::NavigationOverlay,
	click: Option<Click>,
	placement: Option<Placement>,
	terrain_state: Option<TerrainBrushStateDto>,
	terrain_aim: Option<(Vec3, Vec3)>,
	terrain_preview: Vec<EditorLine>,
	import: Option<AssetTicket>,
	keys: HashSet<String>,
	captured_primary_held: bool,
	play_gamepad: runtime::input::GamepadOwner,
	revision: u64,
	focused: bool,
	error: Option<String>,
	document_changed: bool,
	playing: bool,
	camera_preview_active: bool,
	game_status_revision: Option<(u64, u64)>,
	game_status: Option<bridge::editor::PlayStatusDto>,
	focus_position: Option<[f32; 3]>,
	region_streaming: Option<RegionStreamingStateDto>,
	world_gpu_asset_bytes: Option<u64>,
	orbit_status: Option<OrbitStatusDto>,
	scene_warming_result: Option<SceneWarmingResultDto>,
	neighbor_preview_enabled: bool,
	neighbor_preview: Option<bridge::viewport::NeighborPreviewStateDto>,
	additive_preview: Option<bridge::viewport::NeighborPreviewStateDto>,
	last_extent: [u32; 2],
	last_dpi: f64,
	hovered: Option<String>,
	hover_handle: Option<tools::Handle>,
	preview: Option<ViewportTransformPreviewDto>,
}

impl Default for ViewportInteraction {
	fn default() -> Self {
		Self {
			camera: EditorCamera::default(),
			settings: ViewportSettingsDto::default(),
			generation: None,
			scene_id: String::new(),
			bookmarks: HashMap::new(),
			targets: Arc::from([]),
			target_indices: HashMap::new(),
			target_revision: None,
			hidden_meshes: Arc::default(),
			isolation: None,
			pick_locked_meshes: BTreeSet::new(),
			restriction_revision: None,
			initial_frame: true,
			navigation: None,
			context_click: None,
			drag: None,
			drag_visual: None,
			drag_delta: Vec3::ZERO,
			drag_generation: None,
			move_targets: Vec::new(),
			surface_drag: None,
			transform_cache: RefCell::new(None),
			collider_visuals: Default::default(),
			navigation_overlay: Default::default(),
			click: None,
			placement: None,
			terrain_state: None,
			terrain_aim: None,
			terrain_preview: Vec::new(),
			import: None,
			keys: HashSet::new(),
			captured_primary_held: false,
			play_gamepad: runtime::input::GamepadOwner::default(),
			revision: 0,
			focused: false,
			error: None,
			document_changed: false,
			playing: false,
			camera_preview_active: false,
			game_status_revision: None,
			game_status: None,
			focus_position: None,
			region_streaming: None,
			world_gpu_asset_bytes: None,
			orbit_status: None,
			scene_warming_result: None,
			neighbor_preview_enabled: false,
			neighbor_preview: None,
			additive_preview: None,
			last_extent: [0; 2],
			last_dpi: 1.0,
			hovered: None,
			hover_handle: None,
			preview: None,
		}
	}
}

impl ViewportInteraction {
	fn changed(&mut self) {
		self.revision = self.revision.saturating_add(1);
	}

	pub fn revision(&self) -> u64 {
		self.revision
	}

	pub fn state(&self) -> ViewportEditorStateDto {
		ViewportEditorStateDto {
			settings: self.settings.clone(),
			hidden_meshes: self.hidden_meshes.iter().cloned().collect(),
			isolated_roots: self.isolation.as_ref().map_or_else(Vec::new, |view| view.roots.clone()),
			pick_locked_meshes: self.pick_locked_meshes.iter().cloned().collect(),
			camera_position: self.camera.position().to_array(),
			camera_target: self.camera.pivot.to_array(),
			camera_distance: self.camera.distance,
			bookmark: (!self.scene_id.is_empty()).then(|| ViewBookmarkDto {
				scene_id: self.scene_id.clone(),
				projection: self.settings.projection,
				plane: self.settings.plane,
				pivot: self.camera.pivot.to_array(),
				yaw: self.camera.yaw,
				pitch: self.camera.pitch,
				distance: self.camera.distance,
				ortho_height: self.camera.ortho_height,
				vertical_fov: self.camera.vertical_fov,
				near: self.camera.near,
				far: self.camera.far,
			}),
			revision: self.revision,
			workspace_generation: self.generation,
			gesture: if self.drag.is_some() {
				Some("transform".into())
			} else if self.import.is_some() {
				Some("asset_loading".into())
			} else if self.placement.is_some() {
				Some("placement".into())
			} else if self.terrain_state.is_some() {
				Some("terrain_brush".into())
			} else if self.is_flying() {
				Some("fly".into())
			} else if self.navigation.is_some() {
				Some("navigation".into())
			} else {
				None
			},
			placement: self
				.placement
				.as_ref()
				.map(|placement| ViewportPlacementDto {
					path: placement.path.clone(),
					position: placement.position.map(|position| position.to_array()),
				}),
			focused: self.focused,
			error: self.error.clone(),
			collider_error: self.collider_visuals.error().map(str::to_owned),
			transform_preview: self.preview.clone(),
			game_status: self.game_status.clone(),
			focus_position: self.focus_position,
			region_streaming: self.region_streaming.clone(),
			world_gpu_asset_bytes: self.world_gpu_asset_bytes,
			orbit_status: self.orbit_status.clone(),
			scene_warming_result: self.scene_warming_result.clone(),
			neighbor_preview: self.neighbor_preview.clone(),
			additive_preview: self.additive_preview.clone(),
			terrain_brush: self.terrain_state.clone(),
		}
	}

	pub(crate) fn neighbor_preview_enabled(&self) -> bool {
		self.neighbor_preview_enabled
	}

	pub(crate) fn acoustics_bypass(&self, run_id: &str) -> bool {
		self.settings.acoustics_bypass
			&& self
				.game_status
				.as_ref()
				.is_some_and(|status| status.run_id == run_id)
	}

	pub(crate) fn update_neighbor_preview(
		&mut self,
		state: bridge::viewport::NeighborPreviewStateDto,
	) -> bool {
		let state = (state.enabled || state.error.is_some()).then_some(state);
		if self.neighbor_preview == state {
			return false;
		}
		self.neighbor_preview = state;
		self.changed();
		true
	}

	pub(crate) fn update_additive_preview(
		&mut self,
		state: bridge::viewport::NeighborPreviewStateDto,
	) -> bool {
		let state = (state.enabled || state.error.is_some()).then_some(state);
		if self.additive_preview == state {
			return false;
		}
		self.additive_preview = state;
		self.changed();
		true
	}

	pub(crate) fn update_region_streaming(&mut self, state: Option<RegionStreamingStateDto>) {
		if self.region_streaming != state {
			self.region_streaming = state;
			self.changed();
		}
	}

	pub(crate) fn update_world_gpu_asset_bytes(&mut self, bytes: Option<u64>) {
		let bytes = bytes.filter(|_| self.playing);
		if self.world_gpu_asset_bytes != bytes {
			self.world_gpu_asset_bytes = bytes;
			self.changed();
		}
	}

	pub fn report(&mut self, error: impl Into<String>) {
		self.error = Some(error.into());
		self.changed();
	}

	pub fn clear_error(&mut self) {
		if self.error.take().is_some() {
			self.changed();
		}
	}

	pub fn take_document_changed(&mut self) -> bool {
		std::mem::take(&mut self.document_changed)
	}

	fn sync_colliders(&mut self, workspace: &EditorWorkspace) {
		if self.collider_visuals.sync(
			workspace,
			self.settings.colliders && self.settings.view == ViewportView::Scene,
		) {
			self.changed();
		}
	}

	pub(crate) fn sync_scene_warming(&mut self, workspace: &EditorWorkspace) {
		let session = workspace.backend.session();
		let latest = workspace
			.scene_warming
			.latest(session.active_scene_id().as_str(), session.scene_revision());
		if self.scene_warming_result.as_ref() != latest {
			self.scene_warming_result = latest.cloned();
			self.changed();
		}
	}

	pub fn sync(&mut self, workspace: &mut EditorWorkspace) -> Result<(), String> {
		let generation = workspace.generation;
		let scene_id = workspace
			.backend
			.session()
			.active_scene_id()
			.as_str()
			.to_owned();
		let playing = workspace.backend.session().is_playing();
		if self.generation != Some(generation) || self.scene_id != scene_id {
			// Project replacement is already guarded against active transactions.
			self.navigation = None;
			self.drag = None;
			self.drag_visual = None;
			self.drag_generation = None;
			self.click = None;
			if self.generation == Some(generation) {
				self.cancel_placement(workspace)?;
			} else {
				self.placement = None;
				self.import = None;
			}
			self.clear_captured_primary();
			self.keys.clear();
			self.play_gamepad.reset();
			if self.generation == Some(generation) {
				if self.bookmarks.len() >= MAX_VIEW_BOOKMARKS {
					self.bookmarks.clear();
				}
				self.bookmarks
					.insert(self.scene_id.clone(), self.camera.clone());
			} else {
				self.bookmarks.clear();
			}
			self.camera = self.bookmarks.get(&scene_id).cloned().unwrap_or_default();
			self.initial_frame = !self.bookmarks.contains_key(&scene_id);
			self.generation = Some(generation);
			self.scene_id = scene_id;
			self.hidden_meshes = Arc::default();
			self.isolation = None;
			self.pick_locked_meshes.clear();
			self.restriction_revision = None;
			self.target_revision = None;
			self.targets = Arc::from([]);
			self.target_indices.clear();
			self.move_targets.clear();
			self.surface_drag = None;
			self.transform_cache.borrow_mut().take();
			self.error = None;
			self.changed();
			self.hovered = None;
			self.hover_handle = None;
			self.preview = None;
		}
		if self.playing != playing {
			self.cancel(workspace)?;
			self.playing = playing;
			self.target_revision = None;
			self.error = None;
			self.changed();
		}
		let session = workspace.backend.session();
		if self.restriction_revision != Some(session.scene_revision()) {
			self.restriction_revision = Some(session.scene_revision());
			if let Some(view) = &self.isolation {
				self.isolation = isolation::SelectionIsolation::new(
					&session.authored_document(),
					&view.roots,
					&self.hidden_meshes,
				);
				self.reset_restricted_targets();
				self.changed();
			}
			if !self.hidden_meshes.is_empty() || !self.pick_locked_meshes.is_empty() {
				let document = session.authored_document();
				let live: HashSet<_> = document
					.entities
					.iter()
					.filter(|e| {
						e.renderable && (self.hidden_meshes.contains(&e.key)
							|| self.pick_locked_meshes.contains(&e.key))
					})
					.map(|e| &e.key)
					.collect();
				let count = self.hidden_meshes.len() + self.pick_locked_meshes.len();
				if !self.hidden_meshes.iter().all(|key| live.contains(key)) {
					Arc::make_mut(&mut self.hidden_meshes).retain(|key| live.contains(key));
				}
				self.pick_locked_meshes.retain(|key| live.contains(key));
				if count != self.hidden_meshes.len() + self.pick_locked_meshes.len() {
					self.changed();
				}
			}
		}
		let preview_active = workspace.active_camera_preview().is_some();
		if self.camera_preview_active != preview_active {
			self.camera_preview_active = preview_active;
			// A pending click or fly gesture belongs to the previous camera.
			self.end_navigation();
			self.click = None;
			self.clear_play_input(workspace);
			self.hovered = None;
			self.hover_handle = None;
			self.changed();
		}
		self.sync_terrain(workspace);
		if workspace.discard_stale_water_preview() || workspace.discard_stale_watershed() {
			self.changed();
		}
		if workspace.discard_stale_biome_preview() {
			self.changed();
		}
		if self.game_status_revision != Some((generation, workspace.backend.session().revision())) {
			self.sync_game_status(workspace);
		}
		self.sync_scene_warming(workspace);
		self.sync_colliders(workspace);
		Ok(())
	}

	pub fn hidden_meshes(&self) -> Option<Arc<BTreeSet<runtime::EntityKey>>> {
		if self.playing {
			return None;
		}
		let hidden = self.scene_exclusions();
		(!hidden.is_empty()).then(|| Arc::clone(hidden))
	}

	pub(crate) fn publish_diagnostic_geometry(&self, workspace: &mut EditorWorkspace) {
		workspace.diagnostic_geometry = self.target_revision.and_then(|(generation, revision)| {
			(workspace.generation == generation && !self.playing)
				.then(|| (revision, Arc::downgrade(&self.targets)))
		});
	}

	/// Called after the rendered scene has synchronized, never on every camera move.
	pub fn synchronize_targets(
		&mut self,
		scene: &Scene,
		generation: u64,
		scene_revision: u64,
		extent: [u32; 2],
		selected_mesh: Option<&runtime::EntityKey>,
	) -> Result<(), String> {
		if self.target_revision == Some((generation, scene_revision)) {
			return Ok(());
		}
		let newly_visible =
			selected_mesh.filter(|key| !self.target_indices.contains_key(key.as_str()));
		let mut targets = Vec::new();
		self.target_indices.clear();
		// Repeated instances share the same local mesh data without keeping GPU meshes alive.
		let mut model_surfaces = HashMap::<_, Option<Arc<[Arc<EditorPickGeometry>]>>>::new();
		for id in scene.entity_ids() {
			if !scene.is_renderable(id) {
				continue;
			}
			let world = scene.world_matrix(id)?;
			let determinant = world.determinant();
			if !determinant.is_finite() || determinant == 0.0 {
				continue;
			}
			let (Some(key), Some(bounds), Some(instance)) =
				(scene.key(id), scene.world_bounds(id)?, scene.get(id))
			else {
				continue;
			};
			if !self.playing && self.scene_exclusions().contains(key) {
				continue;
			}
			let model = instance.model();
			let mut target = PickTarget::new(key.as_str().to_owned(), bounds);
			target.pickable = self.playing || !self.pick_locked_meshes.contains(key);
			let inverse = world.inverse();
			if inverse.is_finite() {
				let surface = model_surfaces
					.entry(std::ptr::from_ref(model))
					.or_insert_with(|| {
						if model.parts().is_empty() || model.animation_asset().is_some() {
							return None;
						}
						model
							.parts()
							.iter()
							.map(|part| part.mesh().editor_pick_geometry().cloned())
							.collect()
					});
				if let Some(parts) = surface {
					target = target.with_surface(world, inverse, Arc::clone(parts));
				}
			}
			self.target_indices
				.insert(target.key.clone(), targets.len());
			targets.push(target);
		}
		self.targets = targets.into();
		self.target_revision = Some((generation, scene_revision));
		if self.initial_frame {
			if let Some(bounds) = self
				.targets
				.iter()
				.map(|target| target.bounds)
				.reduce(Bounds3::union)
			{
				self.camera.orient(ViewportOrientation::Free);
				self.camera
					.frame(bounds, extent[0].max(1) as f32 / extent[1].max(1) as f32);
			}
			self.initial_frame = false;
			self.changed();
		} else if let Some(&index) =
			newly_visible.and_then(|key| self.target_indices.get(key.as_str()))
		{
			self.frame_if_near_clipped(self.targets[index].bounds, extent)?;
		}
		Ok(())
	}

	fn frame_if_near_clipped(&mut self, bounds: Bounds3, extent: [u32; 2]) -> Result<(), String> {
		let matrix = self
			.camera
			.view_projection(extent, self.settings.projection)?;
		if bounds_corners(bounds).into_iter().any(|corner| {
			let clip = matrix * corner.extend(1.0);
			clip.w <= 0.0 || clip.z < 0.0
		}) {
			// A newly placed selection can envelop the Scene camera. Frame it once
			// when it appears so its surfaces and transform pivot remain reachable.
			self.camera
				.frame(bounds, extent[0].max(1) as f32 / extent[1].max(1) as f32);
			self.changed();
		}
		Ok(())
	}

	pub fn geometry_changed(
		&mut self,
		workspace: &mut EditorWorkspace,
		extent: [u32; 2],
		dpi: f64,
	) -> Result<(), String> {
		if self.last_extent != extent || self.last_dpi != dpi {
			self.cancel_transform(workspace)?;
			self.navigation = None;
			self.click = None;
			self.keys.clear();
			if self.game_keyboard_active() {
				self.clear_play_input(workspace);
			}
			if self.import.is_none() {
				if extent.contains(&0) {
					self.cancel_placement(workspace)?;
				} else if let Some(placement) = self.placement.as_ref() {
					// A WebView asset drag can resize the aperture without losing capture.
					self.update_placement(placement.normalized, extent);
				}
			}
			self.last_extent = extent;
			self.last_dpi = dpi;
			self.changed();
		}
		Ok(())
	}

	fn execute(&mut self, workspace: &mut EditorWorkspace, command: Command) -> Result<(), String> {
		let preview = self.drag.is_some() && matches!(&command, Command::SetTransforms { .. });
		let revision = workspace.backend.session().revision();
		workspace
			.execute_receipt(EditorCommandRequest {
				expected_revision: revision,
				command,
			})
			.map_err(|error| error.to_string())?;
		if preview {
			let session = workspace.backend.session();
			self.preview = session.selection().first().and_then(|key| {
				session
					.authored_document()
					.entities
					.iter()
					.find(|entity| &entity.key == key)
					.map(|entity| ViewportTransformPreviewDto {
						key: key.as_str().to_owned(),
						transform: TransformDto {
							position: entity.transform.position,
							rotation: entity.transform.rotation,
							scale: entity.transform.scale,
						},
					})
			});
			self.changed();
		} else {
			self.document_changed = true;
		}
		self.sync_colliders(workspace);
		Ok(())
	}

	fn can_author(&self, workspace: &EditorWorkspace) -> bool {
		self.settings.view == ViewportView::Scene
			&& !self.camera_preview_active
			&& !workspace.backend.session().is_playing()
			&& self.import.is_none()
	}

	pub fn action(
		&mut self,
		action: ViewportActionDto,
		workspace: &mut EditorWorkspace,
		extent: [u32; 2],
	) -> Result<(), String> {
		self.sync(workspace)?;
		action.validate()?;
		if let Some(navigation) = self.navigation.as_mut() {
			navigation.context_press = None;
		}
		if self.camera_preview_active
			&& !matches!(
				action,
				ViewportActionDto::Cancel | ViewportActionDto::CancelPlacement
					| ViewportActionDto::CancelTerrainStroke { .. }
			) {
			return Err("Close the camera preview to use Scene tools".into());
		}
		self.error = None;
		// A settings boundary resolves its captured gesture before changing axes or projection.
		if !matches!(
			&action,
			ViewportActionDto::AlignCameraToSceneView { .. }
				| ViewportActionDto::RestoreBookmark { .. }
				| ViewportActionDto::SetSlopeLimit { .. }
				| ViewportActionDto::SetShading { .. }
				| ViewportActionDto::SetShowVertices { .. }
				| ViewportActionDto::SetAcousticsBypass { .. }
				| ViewportActionDto::UpdatePlacement { .. }
				| ViewportActionDto::CommitPlacement
				| ViewportActionDto::CancelPlacement
		) && self.drag.is_some()
		{
			self.cancel_transform(workspace)?;
		}
		match action {
			ViewportActionDto::AlignCameraToSceneView {
				key,
				expected_revision,
				expected_generation,
				scene_id,
			} => {
				if workspace.generation != expected_generation
					|| workspace.backend.session().active_scene_id() != &scene_id
				{
					return Err(
						"Scene or workspace changed before the Camera could be aligned".into(),
					);
				}
				workspace.check_revision(expected_revision)?;
				if !self.can_author(workspace) || workspace.prop_preview_active() {
					return Err("Open Scene view and stop Play before aligning a Camera".into());
				}
				let session = workspace.backend.session();
				if session.has_transaction() || self.drag.is_some() {
					return Err("Finish the current edit before aligning a Camera".into());
				}
				if session.selection() != std::slice::from_ref(&key) {
					return Err("Select the Camera to align in the current Scene".into());
				}
				self.execute(
					workspace,
					Command::AlignCameraToSceneView {
						key,
						position: self.camera.position().to_array(),
						yaw: self.camera.yaw,
						pitch: self.camera.pitch,
					},
				)?;
			}
			ViewportActionDto::RestartRun { .. } | ViewportActionDto::RetryWorldRegion { .. } => {
				return Err("Restart Run must be prepared by the native viewport worker".into());
			}
			ViewportActionDto::SetTool { tool } => {
				self.cancel_terrain(workspace);
				self.settings.tool = tool;
			}
			ViewportActionDto::SetSpace { space } => self.settings.space = space,
			ViewportActionDto::SetPivot { pivot } => self.settings.pivot = pivot,
			ViewportActionDto::SetGrid { visible } => self.settings.grid = visible,
			ViewportActionDto::SetFlySpeed { multiplier } => self.settings.fly_speed = multiplier,
			ViewportActionDto::SetOverlays { visible } => {
				self.settings.hide_overlays = !visible;
			}
			ViewportActionDto::SetSelectionIsolation {
				scene_id,
				expected_generation,
				expected_revision,
				enabled,
			} => {
				if workspace.generation != expected_generation
					|| workspace.backend.session().active_scene_id() != &scene_id
					|| !self.can_author(workspace)
					|| workspace.prop_preview_active()
				{
					return Err("Open the original Scene and stop Play to change isolation".into());
				}
				workspace.check_revision(expected_revision)?;
				self.set_isolation(workspace, enabled)?;
			}
			ViewportActionDto::SetMeshRestriction {
				key,
				scene_id,
				expected_generation,
				picking,
				restricted,
			} => {
				let session = workspace.backend.session();
				if workspace.generation != expected_generation
					|| session.active_scene_id() != &scene_id
					|| !self.can_author(workspace)
					|| workspace.prop_preview_active()
				{
					return Err("Open the original Scene and stop Play to change mesh visibility or picking".into());
				}
				if !session
					.authored_document()
					.entities
					.iter()
					.any(|entity| entity.key == key && entity.renderable)
				{
					return Err("The object no longer has a renderable mesh".into());
				}
				let restrictions = if picking {
					&mut self.pick_locked_meshes
				} else {
					Arc::make_mut(&mut self.hidden_meshes)
				};
				if restricted {
					restrictions.insert(key);
				} else {
					restrictions.remove(&key);
				}
				if let Some(view) = self.isolation.as_ref().filter(|_| !picking) {
					self.isolation = isolation::SelectionIsolation::new(
						&session.authored_document(),
						&view.roots,
						&self.hidden_meshes,
					);
				}
				self.reset_restricted_targets();
			}
			ViewportActionDto::SetNeighborPreview { enabled } => {
				self.neighbor_preview_enabled = enabled;
			}
			ViewportActionDto::SetColliders { visible } => self.settings.colliders = visible,
			ViewportActionDto::SetNavigationDebug { visible } => self.settings.navigation_debug = visible,
			ViewportActionDto::SetGridSpacing { spacing } => self.settings.grid_spacing = spacing,
			ViewportActionDto::SetSnap { enabled } => self.settings.snap = enabled,
			ViewportActionDto::SetSurfaceSnap { enabled } => self.settings.surface_snap = enabled,
			ViewportActionDto::SetMoveSnap { translation } => self.settings.move_snap = translation,
			ViewportActionDto::SetSnapIncrements {
				translation,
				rotation_degrees,
				scale,
			} => {
				self.settings.move_snap = translation;
				self.settings.rotation_snap_degrees = rotation_degrees;
				self.settings.scale_snap = scale;
			}
			ViewportActionDto::SetProjection { projection } => {
				self.end_navigation();
				self.settings.projection = projection;
			}
			ViewportActionDto::SetPlane { plane } => self.settings.plane = plane,
			ViewportActionDto::SetView { view } => {
				if self.settings.view != view {
					self.cancel(workspace)?;
					self.clear_play_input(workspace);
					self.settings.view = view;
				}
			}
			ViewportActionDto::SetSlopeLimit { degrees } => {
				self.settings.slope_limit_degrees = degrees
			}
			ViewportActionDto::SetShading { shading } => self.settings.shading = shading,
			ViewportActionDto::SetShowVertices { visible } => self.settings.show_vertices = visible,
			ViewportActionDto::SetAcousticsBypass { enabled, run_id } => {
				if self.settings.view != ViewportView::Game
					|| workspace
						.backend
						.session()
						.scene_audio_scope()
						.is_none_or(|(active, _)| active != run_id)
				{
					return Err("Acoustics comparison belongs to an inactive Game view or Play run".into());
				}
				self.settings.acoustics_bypass = enabled;
			}
			ViewportActionDto::RestoreBookmark {
				expected_generation,
				bookmark,
			} => {
				if workspace.generation != expected_generation || bookmark.scene_id != self.scene_id {
					return Err("Bookmark belongs to another workspace or scene".into());
				}
				if !self.can_author(workspace)
					|| workspace.prop_preview_active()
					|| workspace.backend.session().has_transaction()
					|| self.drag.is_some()
					|| self.placement.is_some()
				{
					return Err("Finish the current edit and open Scene view before visiting a bookmark".into());
				}
				let camera = EditorCamera {
					pivot: Vec3::from_array(bookmark.pivot),
					yaw: bookmark.yaw,
					pitch: bookmark.pitch,
					distance: bookmark.distance,
					ortho_height: bookmark.ortho_height,
					vertical_fov: bookmark.vertical_fov,
					near: bookmark.near,
					far: bookmark.far,
				};
				camera.view_projection(extent, bookmark.projection)?;
				self.end_navigation();
				self.camera = camera;
				self.settings.projection = bookmark.projection;
				self.settings.plane = bookmark.plane;
				self.initial_frame = false;
			}
			ViewportActionDto::SetViewAngles { yaw, pitch, snap } => {
				if self.settings.view != ViewportView::Scene {
					return Err("Open Scene view before turning the editor camera".into());
				}
				self.end_navigation();
				self.camera.set_angles(yaw, pitch);
				if snap {
					self.settings.projection = ViewportProjection::Orthographic;
				}
			}
			ViewportActionDto::Orient { orientation } => {
				self.end_navigation();
				self.camera.orient(orientation);
				self.settings.projection = if orientation == ViewportOrientation::Free {
					ViewportProjection::Perspective
				} else {
					ViewportProjection::Orthographic
				};
				self.settings.plane = match orientation {
					ViewportOrientation::Front | ViewportOrientation::Back => ViewportPlane::Xy,
					ViewportOrientation::Left | ViewportOrientation::Right => ViewportPlane::Yz,
					_ => ViewportPlane::Xz,
				};
			}
			ViewportActionDto::Zoom { factor } => self.camera.zoom(factor),
			ViewportActionDto::FrameSelection => self.frame_selection(workspace, extent)?,
			ViewportActionDto::ResetView => {
				self.camera = EditorCamera::default();
				self.initial_frame = true;
				self.target_revision = None;
			}
			ViewportActionDto::Cancel => self.cancel(workspace)?,
			ViewportActionDto::BeginPlacement { path } => {
				if !self.can_author(workspace) || workspace.backend.session().has_transaction() {
					return Err(
						"Stop Play and finish the current edit before placing a model".into(),
					);
				}
				self.cancel_terrain(workspace);
				let extension = std::path::Path::new(&path)
					.extension()
					.and_then(|extension| extension.to_str())
					.unwrap_or("");
				if !extension.eq_ignore_ascii_case("gltf") && !extension.eq_ignore_ascii_case("glb")
				{
					return Err("Only catalogued glTF/GLB models can be placed".into());
				}
				let full = workspace
					.asset_root
					.join(&path)
					.canonicalize()
					.map_err(|error| error.to_string())?;
				if !full.starts_with(&workspace.asset_root) || !full.is_file() {
					return Err("Model must belong to the open project's Assets folder".into());
				}
				self.cancel_placement(workspace)?;
				self.placement = Some(Placement {
					path,
					linked: None,
					normalized: None,
					position: None,
				});
			}
			ViewportActionDto::BeginLinkedPlacement {
				path, draft_id, bindings, expected_generation, expected_revision,
			} => {
				if workspace.generation != expected_generation || !self.can_author(workspace)
					|| workspace.prop_preview_active() || workspace.backend.session().has_transaction()
					|| self.placement.is_some()
				{
					return Err("Open Scene and finish the current edit before placing a linked Prop".into());
				}
				let source = workspace.reviewed_prefab_source(draft_id.as_str(), &path, expected_revision)?;
				if source.prefab.reference_slots.len() != bindings.len() ||
					source.prefab.reference_slots.keys().any(|slot| !bindings.contains_key(slot))
				{
					return Err("Assign every reference for the linked Prop before placing it".into());
				}
				self.cancel_terrain(workspace);
				self.end_navigation();
				self.click = None;
				self.placement = Some(Placement {
					path,
					linked: Some(LinkedPlacement {
						draft_id: draft_id.as_str().to_owned(),
						bindings,
						revision: expected_revision,
						pressed: false,
					}),
					normalized: None,
					position: None,
				});
			}
			ViewportActionDto::UpdatePlacement { normalized } => {
				self.update_placement(normalized, extent);
			}
			ViewportActionDto::CommitPlacement => {
				if self.has_linked_placement() {
					self.commit_linked_placement(workspace)?;
					self.changed();
					return Ok(());
				}
				if !self.can_author(workspace) {
					return Err(
						"Model placement is unavailable while playing or loading another model"
							.into(),
					);
				}
				let placement = self
					.placement
					.as_ref()
					.ok_or("No model placement is active")?;
				let position = placement.position.ok_or(
					"Move the model over a valid surface or construction plane before dropping",
				)?;
				let revision = workspace.backend.session().revision();
				self.import = Some(workspace.submit_import(
					placement.path.clone(),
					position.to_array(),
					revision,
					128 * 1024 * 1024,
				)?);
			}
			ViewportActionDto::CancelPlacement => self.cancel_placement(workspace)?,
			ViewportActionDto::BeginTerrainStroke {
				scene_id, expected_generation, expected_revision, terrain_key, brush,
			} => {
				if !self.can_author(workspace) || self.placement.is_some() {
					return Err("Open Scene view and finish the current edit before using a terrain brush".into());
				}
				self.end_navigation();
				self.click = None;
				workspace.begin_terrain_stroke(expected_generation, scene_id, expected_revision, terrain_key, brush)?;
				self.terrain_aim = None;
				self.terrain_preview.clear();
				self.sync_terrain(workspace);
			}
			ViewportActionDto::CancelTerrainStroke { expected_generation, draft_id } => {
				if expected_generation == workspace.generation && workspace.terrain_brush.as_ref()
					.is_some_and(|draft| draft_id.as_ref().is_none_or(|id| id == &draft.id))
				{
					self.cancel_terrain(workspace);
				}
			}
		}
		self.sync_colliders(workspace);
		self.changed();
		Ok(())
	}

	pub fn cancel(&mut self, workspace: &mut EditorWorkspace) -> Result<(), String> {
		self.cancel_terrain(workspace);
		workspace.water_preview = None;
		workspace.cancel_active_watershed();
		workspace.biome_preview = None;
		self.cancel_transform(workspace)?;
		self.cancel_placement(workspace)?;
		self.navigation = None;
		self.click = None;
		self.clear_play_input(workspace);
		self.changed();
		Ok(())
	}

	pub fn input(
		&mut self,
		input: &ViewportInputDto,
		workspace: &mut EditorWorkspace,
		extent: [u32; 2],
		dpi: f64,
	) -> Result<(), String> {
		self.context_click = None;
		self.sync(workspace)?;
		if matches!(input.kind.as_str(), "focused" | "blurred") {
			if input.kind == "blurred" {
				self.update_linked_placement_press(false);
				if self.terrain_drawing() {
					self.cancel_terrain(workspace);
				} else if self.terrain_aim.take().is_some() {
					self.changed();
				}
			}
			return self.set_keyboard_focus(input.kind == "focused", workspace);
		}
		if self.camera_preview_active || extent.contains(&0) {
			return Ok(());
		}
		if self.terrain_input(input, workspace, extent) {
			return Ok(());
		}
		let point = input.position.unwrap_or([0.0; 2]);
		let cursor = Vec2::new(point[0] as f32, point[1] as f32);
		let ctrl = input.modifiers.control || input.modifiers.super_key;
		match input.kind.as_str() {
			"pointer_down" | "pointer_up" if self.focused && self.game_keyboard_active() => {
				let inside_game = input.position.is_some_and(|[x, y]| {
					x >= 0.0 && y >= 0.0 && x < f64::from(extent[0]) && y < f64::from(extent[1])
				});
				self.set_bound_game_mouse(
					workspace,
					input.button.as_deref(),
					input.kind == "pointer_down",
					inside_game,
				)?;
			}
			"pointer_down" if self.settings.view == ViewportView::Scene => {
				let button = input.button.as_deref().unwrap_or("");
				if self.has_linked_placement() {
					if button == "right" {
						self.cancel_placement(workspace)?;
						self.changed();
					} else if button == "left" {
						self.point_linked_placement(input.position, extent);
						let valid = self.placement.as_ref().is_some_and(|placement| placement.position.is_some());
						self.update_linked_placement_press(valid);
					}
					return Ok(());
				}
				if self.persistent_fly() && matches!(button, "left" | "right") {
					if button == "right" {
						self.restore_walk_camera();
					}
					self.end_navigation();
					return Ok(());
				}
				if let Some(navigation) = self.navigation.as_mut() {
					navigation.context_press = None;
					return Ok(());
				}
				if self.drag.is_some() || self.click.is_some() {
					return Ok(());
				}
				if self.placement.is_some() && self.import.is_none() {
					return Ok(());
				}
				self.error = None;
				let navigation = match button {
					"middle" => Some((
						if input.modifiers.control {
							NavigationMode::Dolly
						} else if input.modifiers.shift {
							NavigationMode::Pan
						} else {
							NavigationMode::Orbit
						},
						"middle",
					)),
					"left" if input.modifiers.alt => Some((NavigationMode::Orbit, "left")),
					"left" if self.settings.tool == ViewportTool::Hand => {
						Some((NavigationMode::Pan, "left"))
					}
					"right" => Some((NavigationMode::Fly, "right")),
					_ => None,
				};
				if let Some((mode, button)) = navigation {
					self.navigation = Some(Navigation {
						mode,
						previous: cursor,
						button: Some(button),
						walk_origin: None,
						fly_shift: false,
						fly_boost_seconds: 0.0,
						context_press: (button == "right"
							&& self.can_open_context_menu(workspace, &input.modifiers)
							&& input.position.is_some_and(|point| {
								self.camera
									.ray(point, extent, self.settings.projection)
									.is_ok()
							}))
						.then(|| ContextPress {
							started: Instant::now(),
							origin: cursor,
							threshold: 4.0 * dpi as f32,
							fly_motion: Vec2::ZERO,
							revision: workspace.backend.session().revision(),
						}),
					});
					self.changed();
				} else if button == "left" {
					if self.import.is_some() {
						return Ok(());
					}
					if self.can_author(workspace) {
						if let Some(gizmo) = self.gizmo(workspace, extent, dpi)? {
							if let Some(handle) = gizmo.hit_test(
								&self.camera,
								extent,
								self.settings.projection,
								self.settings.tool,
								point,
								9.0 * dpi as f32,
							) {
								if workspace.backend.session().has_transaction() {
									self.report("Finish the current edit before dragging a transform handle");
									return Ok(());
								}
								let mut settings = self.settings.clone();
								settings.snap |= ctrl;
								let targets = self.transform_targets(workspace)?;
								let move_targets = targets.move_targets.clone();
								if self.settings.tool == ViewportTool::Move
									&& move_targets.iter().any(|target| {
										!target.parent_inverse.is_finite()
											|| target.parent_inverse.determinant() == 0.0
									}) {
									return Err("Move requires an invertible parent transform; edit the parent's zero scale first".into());
								}
								let drag = GizmoDrag::begin(
									&self.camera,
									extent,
									self.settings.projection,
									point,
									gizmo,
									self.settings.tool,
									handle,
									&settings,
									targets.gizmo_drag_targets(settings.tool, gizmo.pivot)?,
								)?;
								drop(targets);
								let surface_drag = (settings.surface_snap
									&& settings.tool == ViewportTool::Move
									&& handle == tools::Handle::Screen)
									.then(|| {
										self.surface_snap_drag(
											workspace,
											&move_targets,
											gizmo.pivot,
											point,
											settings.snap.then_some(settings.move_snap),
										)
									})
									.flatten();
								self.execute(
									workspace,
									Command::BeginTransaction {
										label: TRANSFORM_LABEL.into(),
									},
								)?;
								self.drag = Some(drag);
								self.drag_visual = Some(gizmo);
								self.hover_handle = Some(handle);
								self.drag_delta = Vec3::ZERO;
								self.move_targets = move_targets;
								self.surface_drag = surface_drag;
								self.drag_generation = Some(workspace.generation);
								self.changed();
								return Ok(());
							}
						}
					}
					if !workspace.backend.session().has_transaction() {
						self.click = Some(Click {
							start: point,
							current: point,
							selection: workspace
								.backend
								.session()
								.selection()
								.iter()
								.map(|key| key.as_str().to_owned())
								.collect(),
							additive: input.modifiers.shift,
							toggle: ctrl,
						});
					}
				}
			}
			"pointer_move" if self.settings.view == ViewportView::Scene => {
				if self.has_linked_placement() {
					self.point_linked_placement(input.position, extent);
					return Ok(());
				}
				if let Some(navigation) = self.navigation.as_mut() {
					if navigation.context_press.as_ref().is_some_and(|press| {
						!cursor.is_finite() || cursor.distance(press.origin) >= press.threshold
					}) {
						navigation.context_press = None;
					}
					let delta = cursor - std::mem::replace(&mut navigation.previous, cursor);
					let logical = delta / dpi as f32;
					match navigation.mode {
						NavigationMode::Orbit => self.camera.orbit(logical),
						NavigationMode::Pan => {
							self.camera.pan(delta, extent, self.settings.projection)
						}
						NavigationMode::Dolly => {
							self.camera.zoom((logical.y * 0.009).clamp(-2.0, 2.0).exp())
						}
						NavigationMode::Fly => return Ok(()),
					}
					self.changed();
				}
				self.preview_drag_at(workspace, point)?;
				if let Some(click) = self.click.as_mut() {
					click.current = point;
					self.changed();
				}
				if !self.captured() && self.placement.is_none() {
					let hover_handle = self.gizmo(workspace, extent, dpi)?.and_then(|gizmo| {
						gizmo.hit_test(
							&self.camera,
							extent,
							self.settings.projection,
							self.settings.tool,
							point,
							9.0 * dpi as f32,
						)
					});
					let hovered = if hover_handle.is_none() {
						tools::pick_nearest(
							self.camera.ray(point, extent, self.settings.projection)?,
							&self.targets,
						)
						.map(str::to_owned)
					} else {
						None
					};
					if self.hovered != hovered || self.hover_handle != hover_handle {
						self.hovered = hovered;
						self.hover_handle = hover_handle;
						self.changed();
					}
				}
			}
			"pointer_leave" if !self.captured() => {
				if self.has_linked_placement() {
					self.update_linked_placement_press(false);
					self.point_linked_placement(None, extent);
				}
				if self.hovered.take().is_some() || self.hover_handle.take().is_some() {
					self.changed();
				}
			}
			"pointer_up" if self.settings.view == ViewportView::Scene => {
				if self.has_linked_placement() {
					if input.button.as_deref() == Some("left") && self.update_linked_placement_press(false) {
						self.point_linked_placement(input.position, extent);
						self.error = self.commit_linked_placement(workspace).err();
						self.changed();
					}
					return Ok(());
				}
				if let Some(navigation) = self.navigation.as_ref() {
					if navigation.button.is_some() && navigation.button == input.button.as_deref() {
						self.context_click = self.context_click_at_release(
							workspace,
							input,
							extent,
							navigation.context_press.as_ref(),
						);
						self.end_navigation();
					}
					return Ok(());
				}
				if self.drag.is_some() {
					if input.button.as_deref() != Some("left") {
						return Ok(());
					}
					// The release itself may carry a position newer than the last move event.
					if let Some(point) = input.position {
						self.preview_drag_at(workspace, point)?;
					}
					self.execute(workspace, Command::CommitTransaction)?;
					self.drag = None;
					self.drag_visual = None;
					self.drag_generation = None;
					self.move_targets.clear();
					self.surface_drag = None;
					self.preview = None;
					self.changed();
				} else if input.button.as_deref() == Some("left") {
					if let Some(click) = self.click.take() {
						self.select_click(workspace, click, extent, dpi)?;
					}
				}
			}
			"wheel_lines" | "wheel_pixels" if self.settings.view == ViewportView::Scene => {
				if let Some(navigation) = self.navigation.as_mut() {
					navigation.context_press = None;
				}
				if self.drag.is_some() {
					return Ok(());
				}
				let y = input.delta.map_or(0.0, |delta| delta[1]);
				let step = if input.kind == "wheel_lines" {
					y * 0.14
				} else {
					y * 0.002 / dpi
				};
				self.camera.zoom((-step).clamp(-2.0, 2.0).exp() as f32);
				self.changed();
			}
			"key_down" if self.focused => {
				let code = input.code.as_deref().unwrap_or("");
				if input.repeat {
					if self.is_flying() {
						self.hold_fly_key(code);
					}
					return Ok(());
				}
				if code == "Escape" {
					self.restore_walk_camera();
					self.cancel(workspace)?;
					return self.set_keyboard_focus(false, workspace);
				}
				if self.settings.view == ViewportView::Game {
					if self.game_keyboard_active()
						&& !code.is_empty()
						&& self.keys.insert(code.into())
					{
						self.route_game_input(workspace)?;
					}
					return Ok(());
				}
				if code == "Backquote" && input.modifiers.shift && !ctrl && !input.modifiers.alt {
					if self.persistent_fly() {
						self.end_navigation();
					} else if !self.captured() && self.placement.is_none() {
						self.navigation = Some(Navigation {
							mode: NavigationMode::Fly,
							previous: cursor,
							button: None,
							walk_origin: Some(self.camera.clone()),
							fly_shift: false,
							fly_boost_seconds: 0.0,
							context_press: None,
						});
						self.changed();
					}
					return Ok(());
				}
				if self.is_flying() {
					if let Some(navigation) = self.navigation.as_mut() {
						navigation.context_press = None;
					}
					if matches!(code, "Enter" | "NumpadEnter") && self.persistent_fly() {
						self.end_navigation();
					} else {
						self.hold_fly_key(code);
					}
					return Ok(());
				}
				if !input.modifiers.alt && !input.modifiers.super_key {
					if let Some(action) = self.scene_shortcut(code, input.modifiers.control) {
						self.end_navigation();
						self.click = None;
						return self.action(action, workspace, extent);
					}
					if !ctrl && self.orbit_key(code, workspace)? {
						return Ok(());
					}
				}
				if ctrl
					&& !workspace.backend.session().has_transaction()
					&& self.can_author(workspace)
				{
					match code {
						"KeyZ" => self.execute(
							workspace,
							if input.modifiers.shift {
								Command::Redo
							} else {
								Command::Undo
							},
						)?,
						"KeyY" => self.execute(workspace, Command::Redo)?,
						"KeyD" => self
							.execute(workspace, Command::DuplicateSelection { offset: [0.0; 3] })?,
						"KeyA" => {
							let keys = workspace
								.backend
								.session()
								.render_document()
								.entities
								.iter()
								.take(4096)
								.map(|entity| entity.key.as_str().to_owned())
								.collect();
							self.execute(workspace, Command::Select { keys })?;
						}
						_ => {}
					}
				} else if !ctrl {
					match code {
						"Delete"
							if self.can_author(workspace)
								&& !workspace.backend.session().has_transaction() =>
						{
							self.execute(workspace, Command::DeleteSelection)?
						}
						_ => return Ok(()),
					}
					self.changed();
				}
			}
			"key_up"
				if input
					.code
					.as_ref()
					.is_some_and(|code| self.keys.remove(code)) =>
			{
				if self.focused && self.game_keyboard_active() {
					self.route_game_input(workspace)?;
				}
				self.reset_fly_boost_if_idle();
			}
			_ => {}
		}
		Ok(())
	}
}

fn bounds_corners(bounds: Bounds3) -> [Vec3; 8] {
	let min = bounds.min();
	let max = bounds.max();
	std::array::from_fn(|i| {
		Vec3::new(
			if i & 1 == 0 { min[0] } else { max[0] },
			if i & 2 == 0 { min[1] } else { max[1] },
			if i & 4 == 0 { min[2] } else { max[2] },
		)
	})
}

#[cfg(test)]
#[path = "../tests/unit/viewport_interaction/mod.rs"]
mod interaction_tests;
