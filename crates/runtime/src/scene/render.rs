use glam::Mat4;
use renderer::{
	EditorShadingMode, WindowRenderer,
	vulkan::{CameraUniform, ModelPushConstants, RenderObject},
};
use std::{collections::HashSet, time::Instant};

use super::{EntityId, MAX_SCENE_RENDER_OBJECTS, Scene, validate_animation_placement};
use crate::{
	environment_profile::RuntimeEnvironment,
	scene_data::{LightData, LightKind, SceneEnvironment},
	visibility::{Frustum, VisibilitySettings},
};

mod mesh_lod;
mod occlusion;
#[cfg(test)]
mod visibility_tests;

use mesh_lod::MeshLodSelection;
use occlusion::{CameraOcclusion, OcclusionInputs};

/// Optional draw comparison state lives with one native view.
pub struct WorldViewDetailState {
	lod: MeshLodSelection,
	occlusion: Option<Box<CameraOcclusion>>,
	mesh_lods_enabled: bool,
	occlusion_enabled: bool,
	asset_settings: VisibilitySettings,
	preparation_error: Option<String>,
}

/// Per-frame input shared by Editor Scene, Editor Play and the Player.
pub struct WorldViewDetailSettings<'a> {
	pub settings: &'a VisibilitySettings,
	pub camera: &'a CameraUniform,
	pub physical: [u32; 2],
	pub scene_revision: u64,
	pub protected_selection: &'a [engine_core::EntityKey],
}

impl WorldViewDetailState {
	/// Allow independent deterministic baseline runs on the same authored scene.
	pub fn from_environment() -> Self {
		let [mesh_lods, occlusion] = visibility_from_environment();
		Self::new(mesh_lods, occlusion)
	}

	/// Use the same comparison switches when staging a region's resources.
	pub fn authored_settings_from_environment(settings: &VisibilitySettings) -> VisibilitySettings {
		let [mesh_lods, occlusion] = visibility_from_environment();
		VisibilitySettings {
			mesh_lods: if mesh_lods { settings.mesh_lods.clone() } else { Vec::new() },
			occluders: if occlusion { settings.occluders.clone() } else { Vec::new() },
		}
	}

	pub fn new(mesh_lods_enabled: bool, occlusion_enabled: bool) -> Self {
		Self {
			lod: MeshLodSelection::new(),
			occlusion: None,
			mesh_lods_enabled,
			occlusion_enabled,
			asset_settings: VisibilitySettings::default(),
			preparation_error: None,
		}
	}

	/// Resolve only authored features enabled for this presentation view.
	pub fn prepare_scene_assets(
		&mut self,
		scene: &mut Scene,
		assets: Option<&mut crate::assets::AssetManager>,
		renderer: &WindowRenderer,
		settings: &VisibilitySettings,
	) -> bool {
		let lod_changed =
			self.mesh_lods_enabled && self.asset_settings.mesh_lods != settings.mesh_lods;
		let occlusion_changed =
			self.occlusion_enabled && self.asset_settings.occluders != settings.occluders;
		if lod_changed {
			self.asset_settings
				.mesh_lods
				.clone_from(&settings.mesh_lods);
			self.lod.clear();
		}
		if occlusion_changed {
			self.asset_settings
				.occluders
				.clone_from(&settings.occluders);
			self.occlusion = None;
		}
		let result = match assets {
			Some(assets) => scene.prepare_mesh_visibility(assets, renderer, &self.asset_settings),
			None if self.asset_settings.is_empty() => Ok(()),
			None => Err("Mesh visibility requires a project asset catalog".into()),
		};
		self.preparation_error = result.err();
		self.preparation_error.is_none()
	}

	pub fn preparation_error(&self) -> Option<&str> {
		self.preparation_error.as_deref()
	}

	pub fn has_prepared_assets(&self) -> bool {
		!self.asset_settings.is_empty()
	}
}

fn visibility_from_environment() -> [bool; 2] {
	["ENGINE_MESH_LODS", "ENGINE_OCCLUSION"].map(|name| std::env::var_os(name).is_none_or(|value| value != "0"))
}

/// Camera and directional-light frusta for a single scene submission.
#[derive(Default)]
pub struct RenderVisibility {
	/// Per-view exclusions apply to mesh surfaces, occluders and shadow casters.
	pub excluded_meshes: Option<std::sync::Arc<std::collections::BTreeSet<engine_core::EntityKey>>>,
	camera: Option<Frustum>,
	directional_shadows: [Option<Frustum>; 2],
	local_shadows: [Option<Frustum>; 6],
}

impl RenderVisibility {
	pub fn from_camera(
		renderer: &WindowRenderer,
		camera: &CameraUniform,
		shading: Option<EditorShadingMode>,
	) -> Result<Self, String> {
		let camera_frustum =
			Frustum::from_view_projection(glam::Mat4::from_cols_array(&camera.view_projection))?;
		let mut directional_shadows = std::array::from_fn(|_| None);
		for (frustum, matrix) in directional_shadows
			.iter_mut()
			.zip(renderer.directional_shadow_view_projections(camera, shading))
		{
			*frustum = matrix.map(Frustum::from_view_projection).transpose()?;
		}
		let mut local_shadows = std::array::from_fn(|_| None);
		if matches!(shading, None | Some(EditorShadingMode::Lit | EditorShadingMode::Lighting)) {
			for (frustum, matrix) in local_shadows
				.iter_mut()
				.zip(renderer.local_shadow_view_projections())
			{
				*frustum = Some(Frustum::from_view_projection(matrix)?);
			}
		}
		Ok(Self {
			excluded_meshes: None,
			camera: Some(camera_frustum),
			directional_shadows,
			local_shadows,
		})
	}
}

impl Scene {
	/// Changes when entries are inserted or removed within the same scene load.
	pub fn visibility_topology(&self) -> (usize, u64) {
		(self.entries.len(), self.next_id)
	}

	/// Logical CPU triangle bytes retained by the scene for optional occlusion.
	pub fn occlusion_geometry_bytes(&self) -> usize {
		let mut unique = HashSet::new();
		self.entries
			.iter()
			.filter(|entry| {
				entry.visibility_assets.as_ref().is_some_and(|assets| {
					unique.insert(std::sync::Arc::as_ptr(assets))
				})
			})
			.flat_map(|entry| entry.occlusion_geometry())
			.map(|(positions, indices, _)| size_of_val(positions) + size_of_val(indices))
			.sum()
	}

	pub fn render_objects(&self) -> Vec<RenderObject<'_>> {
		self.try_render_objects()
			.expect("Scene exceeds its rendering budget or has an invalid hierarchy")
	}

	pub fn try_render_objects(&self) -> Result<Vec<RenderObject<'_>>, String> {
		self.try_render_visible(None).map(|(objects, _)| objects)
	}

	pub fn render_visible(
		&self,
		frustum: Option<&crate::visibility::Frustum>,
	) -> (Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats) {
		self.try_render_visible(frustum)
			.expect("Scene exceeds its rendering budget or has an invalid hierarchy")
	}

	/// Fallible rendering entry point for production callers. Check the entire
	/// scene's part count before growing a submission vector, even with culling.
	pub fn try_render_visible(
		&self,
		frustum: Option<&crate::visibility::Frustum>,
	) -> Result<(Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats), String> {
		self.try_render_filtered(frustum, &[], &[], &HashSet::new(), &HashSet::new(), None)
	}

	/// Build an editor submission with vertex markers on the selected mesh objects.
	pub fn try_render_editor_visible(
		&self,
		frustum: Option<&crate::visibility::Frustum>,
		selected: &[engine_core::EntityKey],
	) -> Result<(Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats), String> {
		let selected = selected.iter().collect();
		self.try_render_filtered(frustum, &[], &[], &HashSet::new(), &selected, None)
	}

	pub fn try_render_world_detail<'a>(
		&self,
		frustum: Option<&crate::visibility::Frustum>,
		lods: impl IntoIterator<Item = &'a engine_core::project::WorldLod>,
		eye: [f32; 3],
	) -> Result<(Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats), String> {
		let hidden = self.hidden_world_lods(lods, eye, &[]);
		self.try_render_filtered(frustum, &[], &[], &hidden, &HashSet::new(), None)
	}

	/// Submit camera-visible geometry and casters that intersect the light's view.
	pub fn try_render_view<'a>(
		&self,
		visibility: &RenderVisibility,
		selected: &[engine_core::EntityKey],
		lods: impl IntoIterator<Item = &'a engine_core::project::WorldLod>,
		eye: [f32; 3],
	) -> Result<(Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats), String> {
		self.try_render_world_view(visibility, selected, lods, eye, &[])
	}

	pub fn try_render_world_view<'a>(
		&self,
		visibility: &RenderVisibility,
		selected: &[engine_core::EntityKey],
		lods: impl IntoIterator<Item = &'a engine_core::project::WorldLod>,
		eye: [f32; 3],
		resident_regions: &[engine_core::scene_catalog::SceneId],
	) -> Result<(Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats), String> {
		let mut hidden = self.hidden_world_lods(lods, eye, resident_regions);
		hidden.extend(visibility.excluded_meshes.as_deref().into_iter().flatten());
		let selected = selected.iter().collect();
		self.try_render_filtered(
			visibility.camera.as_ref(),
			&visibility.directional_shadows,
			&visibility.local_shadows,
			&hidden,
			&selected,
			None,
		)
	}

	pub fn try_render_world_view_with_detail<'a>(
		&self,
		visibility: &RenderVisibility,
		selected_markers: &[engine_core::EntityKey],
		lods: impl IntoIterator<Item = &'a engine_core::project::WorldLod>,
		eye: [f32; 3],
		resident_regions: &[engine_core::scene_catalog::SceneId],
		detail: (&mut WorldViewDetailState, WorldViewDetailSettings<'_>),
	) -> Result<(Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats), String> {
		let mut hidden = self.hidden_world_lods(lods, eye, resident_regions);
		hidden.extend(visibility.excluded_meshes.as_deref().into_iter().flatten());
		let markers = selected_markers.iter().collect();
		self.try_render_filtered(
			visibility.camera.as_ref(),
			&visibility.directional_shadows,
			&visibility.local_shadows,
			&hidden,
			&markers,
			Some(detail),
		)
	}

	fn hidden_world_lods<'a>(
		&self,
		lods: impl IntoIterator<Item = &'a engine_core::project::WorldLod>,
		eye: [f32; 3],
		resident_regions: &[engine_core::scene_catalog::SceneId],
	) -> HashSet<&'a engine_core::EntityKey> {
		let mut hidden = HashSet::new();
		for lod in lods {
			if lod.canopy_hidden(resident_regions) {
				hidden.insert(&lod.proxy);
			}
			let Some(detail) = &lod.detail else {
				continue;
			};
			let has_detail = self
				.entity_by_key(detail)
				.is_some_and(|id| self.is_renderable(id));
			let has_proxy = self
				.entity_by_key(&lod.proxy)
				.is_some_and(|id| self.is_renderable(id));
			if has_detail && has_proxy {
				hidden.insert(if lod.prefer_detail(eye) {
					&lod.proxy
				} else {
					detail
				});
			}
		}
		hidden
	}

	fn try_render_filtered(
		&self,
		frustum: Option<&Frustum>,
		directional_shadows: &[Option<Frustum>],
		local_shadows: &[Option<Frustum>],
		hidden: &HashSet<&engine_core::EntityKey>,
		selected: &HashSet<&engine_core::EntityKey>,
		detail: Option<(&mut WorldViewDetailState, WorldViewDetailSettings<'_>)>,
	) -> Result<(Vec<RenderObject<'_>>, crate::visibility::SceneRenderStats), String> {
		let mut part_count = 0usize;
		let effects = self.effect_table()?;
		let mut mirror = false;
		for entry in self.entries.iter().filter(|entry| entry.is_renderable()) {
			// A reflected object may be entirely outside the main camera frustum.
			mirror |= entry.shared_surface.is_some_and(|s| s.planar > 0.)
				&& self.active_surface_owner(entry);
			part_count = part_count
				.checked_add(entry.instance.model().parts().len())
				.ok_or("Scene render-object count overflow")?;
			if part_count > MAX_SCENE_RENDER_OBJECTS {
				return Err(format!(
					"Scene requires more than {MAX_SCENE_RENDER_OBJECTS} render objects"
				));
			}
		}
		let mut objects = Vec::new();
		let mut stats = crate::visibility::SceneRenderStats::default();
		let mut detail_part_budget = MAX_SCENE_RENDER_OBJECTS - part_count;
		let directional_enabled = directional_shadows.iter().any(Option::is_some);

		let world_matrices = self.cached_world_matrices()?;
		let mut lod = None;
		let mut occlusion = None;
		let mut detail_settings = None;
		let mut protected = HashSet::new();
		if let (Some(frustum), Some((state, input))) = (frustum, detail)
			&& state.preparation_error.is_none()
		{
			let matrix = Mat4::from_cols_array(&input.camera.view_projection);
			if state.mesh_lods_enabled && !input.settings.mesh_lods.is_empty() {
				state
					.lod
					.begin_frame(matrix, input.physical, input.scene_revision);
				lod = Some(&mut state.lod);
			} else {
				state.lod.clear();
			}
			if state.occlusion_enabled && !input.settings.occluders.is_empty() {
				let camera = state
					.occlusion
					.get_or_insert_with(|| Box::new(CameraOcclusion::new()));
				camera.build(
					self,
					&world_matrices,
					OcclusionInputs {
						camera: matrix,
						physical: input.physical,
						revision: input.scene_revision,
						settings: input.settings,
						visible: frustum,
						hidden,
					},
					lod.as_deref_mut(),
				);
				occlusion = Some(camera.as_mut());
			} else {
				state.occlusion = None;
			}
			protected.extend(input.protected_selection);
			detail_settings = Some(input.settings);
		}
		for (index, (entry, matrix)) in self
			.entries
			.iter()
			.zip(world_matrices.iter().copied())
			.enumerate()
		{
			let matrix = entry
				.key
				.as_ref()
				.and_then(|key| self.presentation_matrices.get(key))
				.copied()
				.unwrap_or(matrix);
			let instance = &entry.instance;
			if instance.animation_palette().is_some() {
				validate_animation_placement(&entry.name, matrix)?;
			}
			stats.total_entities += 1;
			if !entry.is_renderable() || entry.key.as_ref().is_some_and(|key| hidden.contains(key))
			{
				continue;
			}
			let (saturation, controls) = self.surface_controls(entry);
			let bounds = (frustum.is_some()
				|| directional_enabled
				|| local_shadows.iter().any(Option::is_some))
			.then(|| {
				instance
					.animation_bounds()
					.or_else(|| instance.model().bounds())
			})
			.flatten()
			.and_then(|bounds| bounds.transformed(matrix).ok())
			.and_then(|bounds| bounds.with_vertical_displacement(controls.displacement).ok());
			let camera_visible = frustum
				.zip(bounds)
				.is_none_or(|(view, bounds)| view.intersects(bounds));
			let mut directional_mask = if !directional_enabled && camera_visible {
				0b11
			} else {
				0
			};
			for (index, view) in directional_shadows.iter().enumerate() {
				if view
					.as_ref()
					.is_some_and(|view| bounds.is_none_or(|bounds| view.intersects(bounds)))
				{
					directional_mask |= 1 << index;
				}
			}
			let mut local_mask = if frustum.is_none() && !directional_enabled {
				0b11_1111
			} else {
				0
			};
			for (index, view) in local_shadows.iter().enumerate() {
				if view
					.as_ref()
					.is_some_and(|view| bounds.is_none_or(|bounds| view.intersects(bounds)))
				{
					local_mask |= 1 << index;
				}
			}
			let protected = entry
				.key
				.as_ref()
				.is_some_and(|key| selected.contains(key) || protected.contains(key));
			let level = if camera_visible && !protected {
				lod.as_deref_mut()
					.zip(detail_settings)
					.map_or(0, |(lod, settings)| lod.select(entry, settings, bounds))
			} else {
				0
			};
			let occluded = if camera_visible && !protected {
				occlusion
					.as_deref_mut()
					.filter(|camera| camera.has_coverage())
					.is_some_and(|camera| {
						let start = Instant::now();
						let candidate_bounds = instance.model().bounds().map(|full| {
							entry
								.lod_variant(level)
								.and_then(|variant| variant.bounds())
								.map_or(full, |variant| full.union(variant))
						});
						let hidden = camera.occluded(self, index, entry, matrix, candidate_bounds);
						stats.occlusion_query_us = stats.occlusion_query_us.saturating_add(
							start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64,
						);
						hidden
					})
			} else {
				false
			};
			let visible = camera_visible && !occluded;
			if occluded && !directional_enabled {
				directional_mask = 0;
			}
			if visible {
				stats.visible_entities += 1;
			} else {
				stats.culled_entities += 1;
				if !camera_visible {
					stats.frustum_culled_entities += 1;
				}
				if !mirror && directional_mask == 0 && local_mask == 0 {
					continue;
				}
			}
			let mut constants = ModelPushConstants::identity();
			constants.model = (matrix * instance.animation_mesh_matrix()).to_cols_array();
			if let Some(material) = &entry.material {
				constants.base_color_factor = material.base_color_factor;
				if let Some(surface) = entry.shared_surface {
					for (channel, factor) in constants.base_color_factor.iter_mut().zip(surface.color) {
						*channel *= factor;
					}
				}
			}
			let needs_shadow = directional_enabled && directional_mask != 0 || local_mask != 0;
			let variant = visible
				.then(|| entry.lod_variant(level))
				.flatten()
				.filter(|variant| {
					let variant_parts = variant.parts().len();
					let extra = if needs_shadow {
						variant_parts
					} else {
						variant_parts.saturating_sub(instance.model().parts().len())
					};
					if extra > detail_part_budget {
						false
					} else {
						detail_part_budget -= extra;
						true
					}
				});
			let shadow_parts = if variant.is_some() && needs_shadow {
				instance.model().parts()
			} else {
				&[]
			};
			let camera_parts = variant.unwrap_or(instance.model()).parts();
			let additional = camera_parts.len().saturating_add(shadow_parts.len());
			if objects.len().saturating_add(additional) > MAX_SCENE_RENDER_OBJECTS {
				return Err(format!(
					"Scene requires more than {MAX_SCENE_RENDER_OBJECTS} render objects"
				));
			}
			objects
				.try_reserve(additional)
				.map_err(|error| format!("Cannot reserve scene render objects: {error}"))?;
			let show_vertices =
				visible && entry.key.as_ref().is_some_and(|key| selected.contains(key));
			if visible {
				if variant.is_some() {
					stats.lod_entities += 1;
				} else {
					stats.full_detail_entities += 1;
				}
			}
			let camera_is_base = variant.is_none();
			for part in camera_parts {
				if visible {
					stats.draw_calls += 1;
					stats.triangles += part.mesh().index_count() as usize / 3;
				}
				let mut object = RenderObject::new(part.mesh(), part.material(), constants)
					.with_saturation(saturation)
					.with_material_effect(effects.slot(entry.id))
					.with_surface_controls(controls)
					.with_restoration_weight(entry.shared_surface.map_or(0.0, |surface| surface.mask))
					.with_pass_visibility(visible, false)
					.with_directional_shadow_visibility(if camera_is_base {
						directional_mask
					} else {
						0
					})
					.with_local_shadow_visibility(if camera_is_base { local_mask } else { 0 });
				if let Some(palette) = instance.animation_palette() {
					object = object.with_skin_palette(palette);
				}
				if show_vertices {
					object = object.with_vertex_markers();
				}
				objects.push(object);
			}
			for part in shadow_parts {
				objects.push(
					RenderObject::new(part.mesh(), part.material(), constants)
						.with_surface_controls(controls)
						.with_reflection_visibility(false)
						.with_pass_visibility(false, false)
						.with_directional_shadow_visibility(directional_mask)
						.with_local_shadow_visibility(local_mask),
				);
			}
		}
		if let Some(camera) = occlusion {
			let (grid, indexed, skipped, build_us) = camera.stats();
			stats.occlusion_tested_entities = grid.candidates as usize;
			stats.occluded_entities = grid.occluded_candidates as usize;
			stats.occlusion_cells = grid.covered_cells;
			stats.occlusion_budget_exhausted = grid.budget_exhausted;
			stats.occlusion_indexed = indexed;
			stats.occlusion_index_skipped = skipped;
			stats.occlusion_build_us = build_us;
		}

		Ok((objects, stats))
	}

	pub(crate) fn subtree_render_object_count(&self, id: EntityId) -> Result<usize, String> {
		let root = *self
			.id_indices
			.get(&id)
			.ok_or("Duplicate source entity is missing")?;
		let mut children = vec![Vec::new(); self.entries.len()];
		for (index, entry) in self.entries.iter().enumerate() {
			if let Some(parent) = entry.parent.as_ref() {
				let parent = self
					.key_ids
					.get(parent)
					.and_then(|id| self.id_indices.get(id))
					.copied()
					.ok_or("Duplicate source parent is missing")?;
				children[parent].push(index);
			}
		}
		let mut pending = vec![root];
		let mut visited = vec![false; self.entries.len()];
		let mut count = 0usize;
		while let Some(index) = pending.pop() {
			if visited[index] {
				return Err("Duplicate source hierarchy contains a cycle".into());
			}
			visited[index] = true;
			count = count
				.checked_add(self.entries[index].instance.model().parts().len())
				.ok_or("Render-object count overflow")?;
			pending.extend_from_slice(&children[index]);
		}
		Ok(count)
	}

	pub fn sky_settings(&self) -> Option<&engine_core::components::SkySettings> {
		let key = self.environment.active_sky.as_ref()?;
		let id = self.key_ids.get(key)?;
		let entry = &self.entries[*self.id_indices.get(id)?];
		let sky = entry
			.sky
			.as_ref()
			.filter(|sky| sky.enabled && entry.parent.is_none())?;
		Some(&sky.settings)
	}

	pub fn configure_sky(
		renderer: &mut renderer::WindowRenderer,
		assets: Option<&mut crate::assets::AssetManager>,
		settings: Option<&engine_core::components::SkySettings>,
		environment: &SceneEnvironment,
	) -> Result<(), String> {
		Self::configure_sky_at(renderer, assets, settings, environment, None)
	}

	pub fn configure_sky_at(
		renderer: &mut WindowRenderer,
		assets: Option<&mut crate::assets::AssetManager>,
		settings: Option<&engine_core::components::SkySettings>,
		environment: &SceneEnvironment,
		profile: Option<&RuntimeEnvironment>,
	) -> Result<(), String> {
		let gradient = match profile {
			Some(profile) => Some(renderer::vulkan::SkyGradient {
				zenith: profile.values.sky_zenith,
				horizon: profile.values.sky_horizon,
				yaw_degrees: settings.map_or(0.0, |sky| sky.yaw_degrees),
				exposure_ev: profile.values.sky_exposure_ev,
			}),
			None => settings.map(|sky| renderer::vulkan::SkyGradient {
				zenith: sky.zenith,
				horizon: sky.horizon,
				yaw_degrees: sky.yaw_degrees,
				exposure_ev: environment.sky_exposure_ev,
			}),
		};
		let image = settings.and_then(|sky| sky.background.image());
		let texture = assets.and_then(|assets| assets.sky_texture(renderer, image));
		renderer.set_sky_panorama(texture)?;
		renderer.set_sky(gradient);
		renderer.set_ambient(profile.map_or(environment.ambient_linear, |profile| profile.values.ambient_linear))?;
		let fog = environment.fog.or_else(|| profile.map(|profile| engine_core::components::SceneFog {
			color_linear: profile.values.sky_horizon, density: 0.0, base_height: 0.0,
			height_falloff: 0.0, start_distance: 0.0,
		}));
		renderer.set_fog(fog.map(|fog| renderer::vulkan::Fog {
			color_linear: fog.color_linear,
			density: profile.map_or(fog.density, |profile| profile.values.fog_density),
			base_height: fog.base_height,
			height_falloff: fog.height_falloff,
			start_distance: fog.start_distance,
		}))
	}

	pub fn environment(&self) -> &SceneEnvironment {
		&self.environment
	}

	pub(super) fn active_surface_owner(&self, entry: &super::SceneEntry) -> bool {
		let mut owner = Some(entry);
		while let Some(current) = owner {
			if !current.active {
				return false;
			}
			owner = current.parent.as_ref()
				.and_then(|key| self.key_ids.get(key))
				.and_then(|id| self.id_indices.get(id))
				.and_then(|&index| self.entries.get(index));
		}
		true
	}

	/// Reset adaptation when the host changes scene, run or view mode.
	pub fn apply_renderer_exposure(&self, renderer: &mut WindowRenderer, reset_key: u64) -> Result<(), String> {
		use engine_core::components::ExposureSettings as Authored;
		use renderer::vulkan::{AdaptiveExposure, ExposureSettings};
		let authored = self.environment.lighting.as_ref().map_or(Authored::Legacy, |lighting| lighting.exposure);
		let settings = match authored {
			Authored::Legacy => ExposureSettings::Legacy,
			Authored::Manual { compensation_ev } => ExposureSettings::Manual { compensation_ev },
			Authored::Adaptive { compensation_ev, min_ev, max_ev, brighten_seconds, darken_seconds } => {
				ExposureSettings::Adaptive(AdaptiveExposure {
					compensation_ev, minimum_ev: min_ev, maximum_ev: max_ev, brighten_seconds, darken_seconds,
				})
			}
		};
		renderer.set_exposure(settings, reset_key)?;
		let post = self.environment.post_process.unwrap_or_default();
		renderer.set_post_process(renderer::vulkan::PostProcessSettings {
			saturation: post.saturation,
			contrast: post.contrast,
			tint: post.tint,
			vignette: post.vignette,
			bloom_intensity: post.bloom_intensity,
			bloom_threshold: post.bloom_threshold,
		})?;
		// Volume centers follow the same presentation transforms as the mesh, even offscreen.
		use engine_core::material::definition::MAX_SATURATION_SPHERES;
		use renderer::vulkan::RestorationSphere;
		let mut spheres = [RestorationSphere { center: [0.0; 3], radius: 1.0, feather: 0.0, weight: 0.0 }; MAX_SATURATION_SPHERES];
		let mut count = 0;
		let mut probe = None;
		let mut plane = None;
		let matrices = self.cached_world_matrices()?;
		for (index, entry) in self.entries.iter().enumerate() {
			let Some(surface) = entry.shared_surface else { continue };
			if (surface.probe.is_none() && surface.planar == 0.
				&& (post.saturation == 1. || surface.sphere.is_none()))
				|| !self.active_surface_owner(entry)
			{
				continue;
			}
			let matrix = entry.key.as_ref().and_then(|key| self.presentation_matrices.get(key))
				.unwrap_or(&matrices[index]);
			let center = matrix.w_axis.truncate().to_array();
			if let Some([x, y, z, intensity]) = surface.probe {
				if probe.is_some() {
					return Err("Only one reflection probe may be resident".into());
				}
				probe = Some(renderer::vulkan::ReflectionProbe {
					center,
					half_extents: [x, y, z],
					intensity,
				});
			}
			if surface.planar > 0. && plane.replace(center[1]).is_some() {
				return Err("Only one horizontal reflection surface may be resident".into());
			}
			if post.saturation != 1.
				&& let Some([radius, feather, weight]) = surface.sphere
				&& weight > 0.
			{
				let slot = spheres.get_mut(count).ok_or("Too many resident saturation spheres")?;
				*slot = RestorationSphere { center, radius, feather, weight };
				count += 1;
			}
		}
		renderer.set_material_effects(&self.effect_table()?.programs)?;
		renderer.set_reflection_probe(probe, None)?;
		renderer.set_planar_reflection(plane)?;
		renderer.set_restoration_spheres(&spheres[..count])
	}

	pub fn apply_renderer_probe_grid(&self, renderer: &mut WindowRenderer, assets: Option<&mut crate::assets::AssetManager>) -> Result<(), String> {
		let selection = self.environment.lighting.as_ref().and_then(|lighting| lighting.probe_grid.as_ref());
		match assets {
			Some(assets) => assets.configure_probe_grid(renderer, selection),
			None => renderer.set_probe_grid(None),
		}
	}

	pub fn apply_renderer_atmosphere(&self, renderer: &mut WindowRenderer) -> Result<(), String> {
		self.apply_renderer_atmosphere_at(renderer, None)
	}

	pub fn apply_renderer_atmosphere_at(&self, renderer: &mut WindowRenderer, profile: Option<&RuntimeEnvironment>) -> Result<(), String> {
		use engine_core::components::VolumetricQuality as AuthoredQuality;
		use renderer::vulkan::{VolumetricFog, VolumetricQuality};
		renderer.set_volumetric_fog(self.environment.volumetric_fog.map(|fog| VolumetricFog {
			tint_linear: fog.tint_linear,
			density: profile.map_or(fog.density, |profile| profile.values.fog_density),
			height_falloff: fog.height_falloff,
			base_height: fog.base_height,
			start_distance: fog.start_distance,
			end_distance: fog.end_distance,
			scattering_intensity: fog.scattering_intensity,
			phase_anisotropy: fog.phase_anisotropy,
			quality: match fog.quality {
				AuthoredQuality::Low => VolumetricQuality::Low,
				AuthoredQuality::High => VolumetricQuality::High,
			},
		}))
	}

	pub fn renderer_lights(&self) -> Vec<renderer::vulkan::Light> {
		self.renderer_lighting(None).0
	}

	pub fn apply_renderer_lights(&self, renderer: &mut WindowRenderer) -> Result<(), String> {
		self.apply_renderer_lights_at(renderer, None)
	}

	pub fn apply_renderer_lights_at(&self, renderer: &mut WindowRenderer, profile: Option<&RuntimeEnvironment>) -> Result<(), String> {
		let (lights, local) = self.renderer_lighting(profile);
		renderer.set_lights_with_local_shadow(&lights, local)
	}

	fn renderer_lighting(&self, profile: Option<&RuntimeEnvironment>) -> (Vec<renderer::vulkan::Light>, Option<usize>) {
		let key = self.environment.lighting.as_ref().and_then(|lighting| lighting.local_shadow_light.as_ref());
		let mut output = Vec::with_capacity(engine_core::scene_data::MAX_SCENE_LIGHTS);
		let mut local = None;
		for light in &self.lights {
			if Some(&light.key) == key {
				local = Some(output.len());
			}
			output.push(profile_light(Some(&light.key), renderer_light(light), profile));
		}
		if !self.has_light_objects() {
			return (output, local);
		}
		if let Ok(matrices) = self.cached_world_matrices() {
			let lights = self.light_objects.iter().filter_map(|id| {
				let index = *self.id_indices.get(id)?;
				let entry = &self.entries[index];
				let light = entry.light.as_ref().filter(|light| light.enabled)?;
				let mut ancestor = Some(entry);
				while let Some(current) = ancestor {
					if !current.active {
						return None;
					}
					ancestor = current
						.parent
						.as_ref()
						.and_then(|key| self.key_ids.get(key))
						.and_then(|id| self.id_indices.get(id))
						.and_then(|&index| self.entries.get(index));
				}
				let settings = light.settings;
				let matrix = matrices[index];
				let rendered = match settings.kind {
					LightKind::Directional => renderer::vulkan::Light::Directional {
						direction: engine_core::components::LightSettings::world_direction(matrix),
						color: settings.color,
						intensity: settings.intensity,
					},
					LightKind::Point => renderer::vulkan::Light::Point {
						position: matrix.w_axis.truncate().to_array(),
						color: settings.color,
						intensity: settings.intensity,
						range: settings.range,
					},
					LightKind::Spot => spot_light(matrix.w_axis.truncate().to_array(), engine_core::components::LightSettings::world_direction(matrix), settings.color, settings.intensity, settings.range, settings.spot?),
				};
				Some((entry.key.as_ref(), rendered))
			});
			for (light_key, light) in lights {
				if key.is_some() && light_key == key {
					local = Some(output.len());
				}
				output.push(profile_light(light_key, light, profile));
			}
		}
		(output, local)
	}

	pub fn project_renderer_lights(lights: &[LightData]) -> Vec<renderer::vulkan::Light> {
		lights.iter().map(renderer_light).collect()
	}
}

fn profile_light(key: Option<&engine_core::EntityKey>, light: renderer::vulkan::Light, profile: Option<&RuntimeEnvironment>) -> renderer::vulkan::Light {
	if let Some(profile) = profile.filter(|profile| profile.sun.is_some() && profile.sun.as_ref() == key) {
		if matches!(light, renderer::vulkan::Light::Directional { .. }) {
			return renderer::vulkan::Light::Directional {
				direction: profile.values.sun_direction,
				color: profile.values.sun_color,
				intensity: profile.values.sun_intensity,
			};
		}
	}
	light
}

fn renderer_light(light: &LightData) -> renderer::vulkan::Light {
	match light.kind {
		LightKind::Directional => renderer::vulkan::Light::Directional {
			direction: light.direction,
			color: light.color,
			intensity: light.intensity,
		},
		LightKind::Point => renderer::vulkan::Light::Point {
			position: light.position,
			color: light.color,
			intensity: light.intensity,
			range: light.range,
		},
		LightKind::Spot => spot_light(light.position, light.direction, light.color, light.intensity, light.range, light.spot.unwrap_or_default()),
	}
}

fn spot_light(position: [f32; 3], direction: [f32; 3], color: [f32; 3], intensity: f32, range: f32, cone: engine_core::components::SpotCone) -> renderer::vulkan::Light {
	renderer::vulkan::Light::Spot {
		position, direction, color, intensity, range,
		inner_half_angle: cone.inner_degrees.to_radians(),
		outer_half_angle: cone.outer_degrees.to_radians(),
	}
}
