use super::*;
use bridge::viewport::{
	SceneWarmingMode, SceneWarmingResultDto, WarmingCacheDto, WarmingCacheState,
	WarmingLoadIdentityDto, WarmingSessionRowDto, WarmingViewportDto,
};
#[cfg(feature = "native-examples")]
use native_game_examples::{castle_offense::VisorProgress, presentation::HelmetOverlay};
use runtime::{
	particle_draw::ParticleDraw,
	scene::{RenderVisibility, WorldViewDetailSettings, WorldViewDetailState},
};

impl Worker {
	pub(super) fn draw(&mut self) -> Result<(), String> {
		let _profile = renderer::profile_frame(self.profile_pending_update_us.take());
		let result = self.draw_frame();
		if result.is_err() {
			if let Some(load) = self.authored_load.take() {
				load.timing.finish(LoadOutcome::Failed);
			}
			if let Some((_, _, _, timing)) = self.play_load.take() {
				timing.finish(LoadOutcome::Failed);
			}
		}
		result
	}

	fn draw_frame(&mut self) -> Result<(), String> {
		if !self.active() {
			return Ok(());
		}
		if self.try_draw_prop_preview()? {
			return Ok(());
		}
		let preparation = renderer::profile_scene_preparation();
		let measurement_started = self.warm_measurement.then(Instant::now);
		let was_captured = self.interaction.captured();
		let packet = loop {
			let captured = {
				let mut workspace = self
					.shared
					.lock()
					.map_err(|_| "Editor document lock is poisoned")?;
				let Some(workspace) = workspace.as_mut() else {
					self.authored_load = None;
					self.play_load = None;
					return Ok(());
				};
				self.interaction.sync(workspace)?;
				if self
					.gpu
					.as_ref()
					.is_some_and(|gpu| gpu.asset_root != workspace.asset_root)
				{
					None
				} else {
					let session = workspace.backend.session();
					let revision = session.scene_revision();
					let generation = workspace.generation;
					let cursor = workspace.backend.change_cursor();
					let exposure_world_changed = self.gpu.as_ref().is_none_or(|gpu| gpu.revision != revision || gpu.assets_invalidated);
					let mut synchronized = false;
					let mut lights_changed = false;
					// Only CPU metadata/matrices are touched under the workspace
					// lock. Descriptor uploads, waits, acquisition and presentation
					// happen after this packet has released the lock.
					if let Some(gpu) = self.gpu.as_mut() {
						if gpu.asset_root == workspace.asset_root
							&& gpu.generation == generation
							&& !gpu.assets_invalidated
						{
							if gpu.revision == revision {
								synchronized = true;
							} else {
								let page = workspace
									.backend
									.changes_since(gpu.change_cursor)
									.map_err(|error| error.to_string())?;
								let mut changes = runtime::world::WorldChange {
									full_resync: page.resync_required,
									..runtime::world::WorldChange::default()
								};
								for event in page.events {
									match event.event {
										runtime::events::BackendEventKind::DocumentChanged {
											changes: delta,
										}
										| runtime::events::BackendEventKind::SimulationAdvanced {
											changes: delta,
											..
										} => changes.merge(delta),
										runtime::events::BackendEventKind::RuntimeSceneChanged { .. } => {
											changes.full_resync = true;
										}
										runtime::events::BackendEventKind::StateChanged
										| runtime::events::BackendEventKind::ProjectChanged => {}
									}
								}
								if changes.is_empty() {
									changes.full_resync = true;
								}
								let had_light_objects = gpu.scene.has_light_objects();
								// Shared material edits can leave the authored binding UUID unchanged.
								// Reload definitions outside the workspace lock on an asset resync.
								synchronized = if changes.full_resync && !session.is_playing()
									&& gpu.scene.has_shared_materials()
								{
									gpu.assets_invalidated = true;
									false
								} else if let Some(world) = session.render_world() {
									{
										if changes.topology_changed
											|| !changes.removed_entities.is_empty()
											|| changes.full_resync
										{
											gpu.renderer.wait_idle()?;
										}
										let synchronized =
											gpu.scene.synchronize_world(world, &changes)?;
										if synchronized
											&& (changes.topology_changed
												|| !changes.removed_entities.is_empty())
										{
											gpu.assets.prune_unused();
										}
										synchronized
									}
								} else {
									gpu.scene.synchronize_authored(
										session.validated_authored_document(),
										&changes,
									)?
								};
								lights_changed = changes.lights_changed || changes.environment_changed
									|| changes.full_resync || ((had_light_objects
									|| gpu.scene.has_light_objects())
									&& (!changes.changed_entities.is_empty()
										|| !changes.removed_entities.is_empty()));
							}
							if synchronized {
								gpu.revision = revision;
								gpu.change_cursor = cursor;
							}
						}
					}
					let document = if synchronized {
						None
					} else {
						Some(session.render_document())
					};
					let game_camera = self.interaction.game_camera(workspace);
					#[cfg(feature = "native-examples")]
					let visor_amount = game_camera
						.as_ref()
						.and(session.play_progress::<VisorProgress>())
						.map(VisorProgress::closed_amount);
					let animation_preview = workspace.active_animation_preview();
					let settings = &self.interaction.settings;
					let editor_shading = (game_camera.is_none()
						&& animation_preview.is_none()
						&& settings.view == bridge::viewport::ViewportView::Scene)
						.then(|| {
							editor_shading_mode(settings.shading, settings.slope_limit_degrees)
						});
					let selected_mesh = if editor_shading.is_some() && !session.is_playing() {
						match session.selection() {
							[key] => Some(key.clone()),
							_ => None,
						}
					} else {
						None
					};
					// Play can transition independently of the scene that owns the selection.
					let protected_entities = if editor_shading.is_some()
						&& session
							.play_scene_id()
							.is_none_or(|id| id == session.active_scene_id())
					{
						session.selection().to_vec()
					} else {
						Vec::new()
					};
					let marked_entities = if settings.show_vertices && !settings.hide_overlays {
						protected_entities.clone()
					} else {
						Vec::new()
					};
					let scene_id = (!session.is_playing()
						&& self.interaction.settings.view == bridge::viewport::ViewportView::Scene)
						.then(|| session.active_scene_id().clone());
					let warm_requested =
						self.warm_measurement && workspace.scene_warming.is_requested();
					let warmed = match (&scene_id, &document) {
						(Some(scene), Some(document)) => {
							workspace.scene_warming.claim(generation, scene, document)
						}
						_ => crate::editor::scene_warming::WarmClaim::Unrequested,
					};
					self.particle_samples.clear();
					self.particle_samples.extend(session.particles());
					let particle_preview = scene_id.as_ref()
						.and_then(|_| workspace.append_particle_preview(&mut self.particle_samples));
					let exposure_key = {
						use std::hash::{Hash, Hasher};
						let mut hash = std::hash::DefaultHasher::new();
						generation.hash(&mut hash);
						game_camera.is_some().hash(&mut hash);
						workspace.camera_capture_epoch.hash(&mut hash);
						session.play_scene_id().unwrap_or_else(|| session.active_scene_id()).hash(&mut hash);
						if let Some(status) = session.play_status() {
							status.run_id.hash(&mut hash);
							status.scene_generation.hash(&mut hash);
						}
						hash.finish()
					};
					let preview = workspace.active_environment_preview();
					let mut surface_weather = preview.map_or_else(|| session.surface_weather(), |preview| runtime::editor::SurfaceWeather {
						elapsed_seconds: f64::from(preview.phase_ticks) / f64::from(session.project().fixed_hz),
						rain_intensity: preview.values.wet_intensity,
					});
					let mut environment_profile = session.play_environment().or(preview).cloned();
					if environment_profile.is_none() && session.play_scene_id() == Some(&session.project().startup_scene_id) {
						if let Some(progress) = session.play_progress::<gameplay_catalog::expedition::ExpeditionProgress>() {
							surface_weather.rain_intensity = progress.environment().rain;
							gameplay_catalog::expedition_environment::rain(progress, session.render_world(),
								surface_weather.elapsed_seconds, &mut self.particle_samples);
							environment_profile = Some(gameplay_catalog::expedition_environment::sky(progress));
						}
					}
					Some(RenderPacket {
						surface_weather,
						exposure_key,
						exposure_world_changed,
						environment_profile,
						warm_requested,
						warming: workspace.scene_warming.context(),
						warmed,
						animations: session.animations().cloned(),
						materials: session.play_materials(),
						animation_preview,
						particle_preview,
						document,
						authored_ui: if settings.view == bridge::viewport::ViewportView::Game
							&& !self.interaction.preview_active()
						{
							super::game_ui::UiFrame::for_session(session)
						} else {
							None
						},
						game_camera,
						#[cfg(feature = "native-examples")]
						visor_amount,
						editor_shading,
						selected_mesh,
						marked_entities,
						protected_entities,
						revision,
						generation,
						scene_id,
						switch_clock: workspace.scene_switch,
						change_cursor: cursor,
						asset_root: workspace.asset_root.clone(),
						lights_changed,
					})
				}
			};
			if let Some(packet) = captured {
				break packet;
			}
			// Source-root retirement can wait on the GPU. No workspace
			// lock or strong document snapshot survives into that wait.
			self.gpu = None;
			self.prepared_extent = None;
		};
		self.release_ended_scene_capture(was_captured);
		let RenderPacket {
			surface_weather,
			exposure_key,
			exposure_world_changed,
			environment_profile,
			warmed,
			warm_requested,
			warming,
			animations,
			materials,
			animation_preview,
			particle_preview,
			mut document,
			game_camera,
			authored_ui,
			#[cfg(feature = "native-examples")]
			visor_amount,
			editor_shading,
			selected_mesh,
			marked_entities,
			protected_entities,
			revision,
			generation,
			scene_id,
			switch_clock,
			change_cursor,
			asset_root,
			lights_changed,
		} = packet;
		let key = scene_id.as_ref().map(|scene_id| AuthoredLoadKey {
			generation,
			revision,
			scene_id: scene_id.clone(),
		});
		let previous = key.as_ref().and_then(|key| {
			self.status.lock().ok().and_then(|status| {
				status.scene_load.as_ref().and_then(|progress| {
					(progress.workspace_generation == key.generation
						&& progress.scene_id == key.scene_id
						&& switch_clock
							.is_none_or(|(accepted, _, _)| progress.scene_revision >= accepted))
					.then_some(progress.stage)
				})
			})
		});
		let loading = key.is_some() && previous != Some(ViewportSceneLoadStage::Presented);
		if !loading
			|| self
				.authored_load
				.as_ref()
				.is_some_and(|load| Some(&load.key) != key.as_ref())
		{
			self.authored_load = None;
		}
		let new_load = loading && self.authored_load.is_none();
		if let Some(key) = key.as_ref().filter(|_| new_load) {
			let now = Instant::now();
			let (_, requested, ready) = switch_clock.unwrap_or((revision, now, now));
			let mut timing = SceneLoadTiming::new("editor", LoadScope::Authored, requested);
			timing.cpu_ready_at(ready);
			self.authored_load = Some(AuthoredLoad {
				key: key.clone(),
				timing,
				warming: None,
			});
		}
		let request_id = self
			.authored_load
			.as_ref()
			.map(|load| load.timing.id().to_string());
		let (warmed, warm_outcome) = warmed.into_scene();
		let (mut warm_references, warm_models) = warmed
			.map(|scene| (Some(scene.references), scene.models))
			.unwrap_or_default();
		let model_measurement = (self.warm_measurement && new_load)
			.then(|| request_id.as_ref().zip(scene_id.as_ref()))
			.flatten();
		let mut model_attempt = ModelWarmAttempt {
			batch: warm_models,
			measurement: model_measurement,
			mode: warming.mode,
			references_hit: warm_outcome == "hit",
			requested: warm_outcome != "unrequested",
		};
		if self.warm_measurement && new_load {
			if let (Some(request_id), Some(scene)) = (&request_id, &scene_id) {
				log_warm(serde_json::json!({
					"schema_version": 1, "kind": "load", "request_id": request_id,
					"scene_id": scene.as_str(), "outcome": warm_outcome,
				}));
			}
		}
		let load_identity = new_load.then(|| {
			let source_scene_id =
				self.last_authored_present
					.as_ref()
					.and_then(|(previous, scene)| {
						(*previous == generation && Some(scene) != scene_id.as_ref())
							.then(|| scene.clone())
					});
			WarmingLoadIdentityDto {
				source_scene_id,
				workspace_generation: generation,
				pre_switch_cache: warming_cache(
					self.gpu.as_ref(),
					generation,
					warming.asset_generation,
				),
				viewport: warming_viewport(self.extent(), &self.interaction.settings),
			}
		});
		if self.warm_measurement {
			if let (Some(identity), Some(request_id), Some(scene)) =
				(&load_identity, &request_id, &scene_id)
			{
				let event = serde_json::json!({
					"schema_version": 1, "request_id": request_id, "scene_id": scene,
					"scene_revision": revision,
					"mode": warming.mode, "mode_revision": warming.mode_revision, "identity": identity,
				});
				engine_logger::info!(target: "editor_warming_session", "{event}");
			}
		}
		let (parent, control, status, shared) =
			(&self.parent, &self.control, &self.status, &self.shared);
		let is_current = || {
			key.as_ref().is_none_or(|key| {
				shared.lock().ok().is_some_and(|slot| {
					slot.as_ref()
						.is_some_and(|workspace| key.matches(workspace))
				})
			})
		};
		let report = |stage, count: Option<(usize, usize)>| {
			if let (Some(key), Some(request_id)) = (key.as_ref(), request_id.as_ref()) {
				let Ok(workspace) = shared.lock() else { return };
				if !workspace
					.as_ref()
					.is_some_and(|workspace| key.matches(workspace))
				{
					return;
				}
				let (completed, total) = count.unzip();
				publish_scene_load(
					parent,
					control,
					status,
					ViewportSceneLoadDto {
						request_id: request_id.clone(),
						workspace_generation: key.generation,
						scene_id: key.scene_id.clone(),
						scene_revision: key.revision,
						stage,
						completed,
						total,
					},
				);
			}
		};
		if new_load {
			report(ViewportSceneLoadStage::Preparing, None);
		}
		if let Some(load) = self.authored_load.as_mut() {
			load.timing.gpu_started();
		}
		let mut last_count = None;
		let mut count_prepared = |completed, total| {
			if !loading {
				return;
			}
			let now = Instant::now();
			if completed == total
				|| last_count.is_none_or(|last| now.duration_since(last) >= SCENE_LOAD_INTERVAL)
			{
				report(ViewportSceneLoadStage::Preparing, Some((completed, total)));
				last_count = Some(now);
			}
		};
		if self.gpu.is_none() {
			let window = Arc::clone(
				self.window
					.as_ref()
					.ok_or("Native viewport window is not initialized")?,
			);
			let [width, height] = self.extent();
			let mut renderer = WindowRenderer::new_editor(Arc::clone(&window), width, height)?;
			let mut assets = AssetManager::new(&asset_root).map_err(|error| error.to_string())?;
			let data = document
				.take()
				.ok_or("Initial viewport packet is missing scene data")?;
			let candidate = scene_io::instantiate_with_warming(
				&data,
				&mut assets,
				&renderer,
				warm_references.take(),
				model_attempt.batch.as_mut(),
				&mut count_prepared,
				|| !is_current(),
			)?;
			renderer.wait_idle()?;
			let Some((scene, _)) = candidate else {
				self.authored_load = None;
				self.dirty = true;
				return Ok(());
			};
			let lighting = scene.apply_renderer_lights(&mut renderer);
			let install_guard = shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let current = key.as_ref().is_none_or(|key| {
				install_guard
					.as_ref()
					.is_some_and(|workspace| key.matches(workspace))
			});
			if !current {
				self.authored_load = None;
				self.dirty = true;
				return Ok(());
			}
			lighting?;
			engine_logger::debug!(target: "editor_viewport", "Viewport GPU state created: generation={generation}, width={width}, height={height}, entities={}, lights={}", data.entities.len(), data.lights.len());
			drop(data);
			self.gpu = Some(GpuState {
				scene,
				world_detail: WorldViewDetailState::from_environment(),
				project_visibility: Default::default(),
				prop_preview: None,
				edit_regions: None,
				particle_draw: None,
				authored_ui: Default::default(),
				#[cfg(feature = "native-examples")]
				helmet_overlay: None,
				assets: ManuallyDrop::new(assets),
				renderer,
				asset_root,
				revision,
				generation,
				change_cursor,
				assets_invalidated: false,
				environment_profile_active: false,
			});
			drop(install_guard);
		}
		let gpu = self
			.gpu
			.as_mut()
			.ok_or("Viewport GPU state is not initialized")?;
		gpu.renderer
			.set_surface_weather(surface_weather.elapsed_seconds, surface_weather.rain_intensity);
		let generation_changed = gpu.generation != generation;
		if gpu.revision != revision || generation_changed || gpu.assets_invalidated {
			let data = document
				.take()
				.ok_or("Full viewport synchronization packet is missing scene data")?;
			let replacement =
				if loading || gpu.assets_invalidated || !gpu.scene.synchronize(&data)? {
					let (scene, _) = match scene_io::instantiate_with_warming(
						&data,
						&mut gpu.assets,
						&gpu.renderer,
						warm_references.take(),
						model_attempt.batch.as_mut(),
						&mut count_prepared,
						|| !is_current(),
					) {
						Ok(Some(candidate)) => candidate,
						Ok(None) => {
							gpu.renderer.wait_idle()?;
							gpu.assets.prune_unused();
							self.authored_load = None;
							self.dirty = true;
							return Ok(());
						}
						Err(error) => {
							drop(data);
							gpu.renderer.wait_idle().map_err(|wait_error| {
								format!(
								"{error}; failed to retire rejected candidate GPU resources: {wait_error}"
							)
							})?;
							gpu.assets.prune_unused();
							return Err(error);
						}
					};
					Some(scene)
				} else {
					None
				};
			drop(data);
			if let Some(scene) = replacement {
				gpu.renderer.wait_idle()?;
				let install_guard = shared
					.lock()
					.map_err(|_| "Editor document lock is poisoned")?;
				if key.as_ref().is_some_and(|key| {
					!install_guard
						.as_ref()
						.is_some_and(|workspace| key.matches(workspace))
				}) {
					drop(install_guard);
					drop(scene);
					gpu.assets.prune_unused();
					self.authored_load = None;
					self.dirty = true;
					return Ok(());
				}
				let retired_scene = std::mem::replace(&mut gpu.scene, scene);
				drop(install_guard);
				drop(retired_scene);
				gpu.assets.prune_unused();
			} else if generation_changed {
				gpu.renderer.wait_idle()?;
				gpu.assets.prune_unused();
			}
			gpu.scene.apply_renderer_lights(&mut gpu.renderer)?;
			gpu.revision = revision;
			gpu.generation = generation;
			gpu.change_cursor = change_cursor;
			gpu.assets_invalidated = false;
		} else if lights_changed {
			gpu.scene.apply_renderer_lights(&mut gpu.renderer)?;
		}
		if let (Some(load), Some(request_id), Some(identity)) = (
			self.authored_load.as_mut(),
			request_id.as_ref(),
			load_identity,
		) {
			load.warming = Some((
				warming,
				WarmingSessionRowDto {
					identity,
					outcome: warm_outcome.into(),
					result: model_attempt.result(
						&load.key,
						request_id.clone(),
						warming.mode_revision,
					),
				},
			));
		}
		drop(model_attempt);
		if !is_current() {
			self.authored_load = None;
			self.dirty = true;
			return Ok(());
		}
		if let Some(load) = self.authored_load.as_mut() {
			load.timing.installed();
		}
		let play_is_current = |expected_generation: u64, run_id: &str, scene_generation: u64| {
			shared.lock().ok().is_some_and(|slot| {
				slot.as_ref().is_some_and(|workspace| {
					workspace.generation == expected_generation
						&& workspace
							.backend
							.session()
							.owns_play_scene(run_id, scene_generation)
				})
			})
		};
		if self
			.play_load
			.as_ref()
			.is_some_and(|(generation, run_id, scene_generation, _)| {
				!play_is_current(*generation, run_id, *scene_generation)
			}) {
			self.play_load = None;
		}
		gpu.scene.synchronize_materials(materials);
		gpu.scene.reset_animation_overrides();
		if let Some(bank) = &animations {
			gpu.scene.synchronize_animation(bank)?;
		} else {
			gpu.scene.restore_authored_animation();
		}
		if game_camera.is_none() {
			if let Some((key, pose)) = &animation_preview {
				gpu.scene.set_animation_pose(key, Some(pose))?;
			}
		}
		// Do not hold a strong document snapshot across frame fences or
		// presentation. Play can mutate its uniquely owned Arc in place.
		drop(document);
		if loading {
			report(ViewportSceneLoadStage::Rendering, None);
		}
		let Some([width, height]) = gpu.renderer.prepare()? else {
			self.prepared_extent = None;
			if let Ok(mut status) = self.status.lock() {
				status.width = 0;
				status.height = 0;
			}
			return Ok(());
		};
		if self.prepared_extent != Some([width, height]) {
			self.last_status = Instant::now() - Duration::from_secs(1);
		}
		self.prepared_extent = Some([width, height]);
		let (uniform, game_rect) = if let Some(camera) = &game_camera {
			let rect = GameContentRect::fit(width, height).ok_or("Invalid Game viewport extent")?;
			(
				CameraUniform::from_view_projection(camera.view_projection(rect.aspect())?),
				Some(rect),
			)
		} else {
			self.interaction.synchronize_targets(
				&gpu.scene,
				generation,
				revision,
				[width, height],
				selected_mesh.as_ref(),
			)?;
			(
				CameraUniform::from_view_projection(
					self.interaction
						.camera
						.view_projection([width, height], self.interaction.settings.projection)?,
				),
				None,
			)
		};
		let mut visuals = if game_rect.is_some() {
			Default::default()
		} else {
			let mut slot = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			let workspace = slot.as_mut().ok_or("No scene is open")?;
			self.interaction.publish_diagnostic_geometry(workspace);
			self.interaction
				.visuals(workspace, [width, height], self.dpi)?
		};
		let edit_region_visible = editor_shading.is_some()
			&& !self.interaction.isolating()
			&& gpu
				.edit_regions
				.as_ref()
				.is_some_and(|preview| preview.matches(generation, scene_id.as_ref()));
		if let Some(preview) = gpu
			.edit_regions
			.as_ref()
			.filter(|_| edit_region_visible && !self.interaction.settings.hide_overlays)
		{
			preview.append_boundaries(&mut visuals, self.interaction.camera.pivot.y);
		}
		gpu.renderer.set_editor_visuals(&visuals)?;
		if environment_profile.is_some() || gpu.environment_profile_active {
			gpu.scene.apply_renderer_lights_at(&mut gpu.renderer, environment_profile.as_ref())?;
			gpu.environment_profile_active = environment_profile.is_some();
		}
		gpu.scene.apply_renderer_exposure(&mut gpu.renderer, exposure_key)?;
		if exposure_world_changed {
			gpu.renderer.invalidate_exposure_measurement();
		}
		gpu.scene.apply_renderer_probe_grid(&mut gpu.renderer, Some(&mut gpu.assets))?;
		gpu.scene.apply_renderer_atmosphere_at(&mut gpu.renderer, environment_profile.as_ref())?;
		Scene::configure_sky_at(
			&mut gpu.renderer,
			Some(&mut gpu.assets),
			gpu.scene.sky_settings(),
			gpu.scene.environment(),
			environment_profile.as_ref(),
		)?;
		let mut visibility = RenderVisibility::from_camera(&gpu.renderer, &uniform, editor_shading)?;
		if editor_shading.is_some() {
			visibility.excluded_meshes = self.interaction.hidden_meshes();
		}
		if let Err(error) = ParticleDraw::prepare(
			&mut gpu.particle_draw,
			&gpu.renderer,
			&uniform,
			&self.particle_samples,
			Some(&mut gpu.assets),
		) {
			let Some(token) = &particle_preview else {
				return Err(error);
			};
			let stopped = self.shared.lock().map_err(|_| "Editor document lock is poisoned")?
				.as_mut().is_some_and(|workspace| workspace.stop_particle_preview(token));
			if stopped {
				self.interaction.report(format!("Particle preview stopped: {error}"));
			}
			self.particle_samples.clear();
			ParticleDraw::prepare(&mut gpu.particle_draw, &gpu.renderer, &uniform, &[], None)?;
		}
		if let (Some(frame), Some(rect)) = (authored_ui, game_rect) {
			if let Err(error) = frame.prepare(gpu, rect, warming.asset_generation, &self.shared) {
				if gpu.authored_ui.report_error(error.clone()) {
					self.interaction.report(format!("Game UI: {error}"));
				}
			}
		} else {
			gpu.authored_ui.hide();
		}
		let (lods, resident) = {
			let shared = self
				.shared
				.lock()
				.map_err(|_| "Editor document lock is poisoned")?;
			if let Some(workspace) = shared.as_ref() {
				let authored = &workspace.backend.session().project().visibility;
				if &gpu.project_visibility != authored {
					gpu.project_visibility.clone_from(authored);
				}
			}
			let lods = shared
				.as_ref()
				.into_iter()
				.filter(|_| game_camera.is_some())
				.flat_map(|workspace| {
					let session = workspace.backend.session();
					session
						.project()
						.world_lods
						.iter()
						.filter(move |lod| session.play_scene_id() == Some(&lod.world))
				})
				.cloned()
				.collect::<Vec<_>>();
			let resident = shared.as_ref().filter(|_| game_camera.is_some()).map_or_else(Vec::new, |workspace| {
				workspace.backend.session().resident_regions()
			});
			(lods, resident)
		};
		let use_detail = !gpu.project_visibility.is_empty() && animation_preview.is_none()
			&& !(editor_shading.is_some() && self.interaction.isolating())
			&& editor_shading.is_none_or(|mode| mode == EditorShadingMode::Lit);
		let eye = game_camera.as_ref().map_or([0.0;3], |camera| camera.position);
		if use_detail || (gpu.project_visibility.is_empty() && gpu.world_detail.has_prepared_assets()) {
			gpu.world_detail.prepare_scene_assets(
				&mut gpu.scene, Some(&mut gpu.assets), &gpu.renderer, &gpu.project_visibility,
			);
		}
		let (mut objects, visibility_stats) = if use_detail {
			let scene_revision = {
				use std::hash::{Hash, Hasher};
				let mut hash = std::hash::DefaultHasher::new();
				exposure_key.hash(&mut hash);
				if game_camera.is_none() {
					revision.hash(&mut hash);
				}
				gpu.scene.visibility_topology().hash(&mut hash);
				warming.asset_generation.hash(&mut hash);
				resident.hash(&mut hash);
				visibility.excluded_meshes.hash(&mut hash);
				hash.finish()
			};
			gpu.scene.try_render_world_view_with_detail(
				&visibility, &marked_entities, &lods, eye, &resident,
				(&mut gpu.world_detail, WorldViewDetailSettings {
					settings: &gpu.project_visibility,
					camera: &uniform,
					physical: game_rect.map_or([width, height], GameContentRect::extent),
					scene_revision,
					protected_selection: &protected_entities,
				}),
			)?
		} else {
			gpu.scene.try_render_world_view(&visibility, &marked_entities, &lods, eye, &resident)?
		};
		// Neighbor regions may reuse an entity key from the editable scene.
		visibility.excluded_meshes = None;
		if let Some(preview) = gpu.edit_regions.as_ref().filter(|_| edit_region_visible) {
			for neighbor in preview.scenes() {
				if let Ok((nearby_objects, _)) =
					neighbor.try_render_view(&visibility, &[], std::iter::empty(), [0.0; 3])
				{
					if objects.len() + nearby_objects.len()
						<= runtime::scene::MAX_SCENE_RENDER_OBJECTS
					{
						objects.extend(nearby_objects);
					}
				}
			}
		}
		objects.extend(gpu.particle_draw.iter().flat_map(ParticleDraw::objects));
		#[cfg(feature = "native-examples")]
		if let (Some(amount), Some(camera)) = (visor_amount, &game_camera) {
			let light = gpu
				.renderer
				.aperture_light(camera.position, camera.target());
			HelmetOverlay::prepare(&mut gpu.helmet_overlay, &gpu.renderer, amount, light)?;
			objects.extend(gpu.helmet_overlay.iter().flat_map(HelmetOverlay::objects));
		}
		objects.extend(gpu.authored_ui.objects());
		drop(preparation);
		let frame_status = match (game_rect, editor_shading) {
			(Some(rect), _) => gpu
				.renderer
				.draw_in_rect(&uniform, &objects, rect.pixels())?,
			(None, Some(mode)) => {
				gpu.renderer
					.draw_editor_in_rect(&uniform, &objects, [0, 0, width, height], mode)?
			}
			(None, None) => gpu.renderer.draw(&uniform, &objects)?,
		};
		let presented_at = (frame_status == DrawStatus::Rendered).then(Instant::now);
		if !loading {
			if let (Some(when), Some(started), Some(scene)) =
				(presented_at, measurement_started, &scene_id)
			{
				log_warm(serde_json::json!({
					"schema_version": 2, "kind": "active_frame", "scene_id": scene.as_str(),
					"warming_requested": warm_requested,
					"elapsed_us": when.saturating_duration_since(started).as_micros().min(u64::MAX as u128) as u64,
					"workspace_generation": generation, "mode": warming.mode,
					"pre_switch_cache": warming_cache(Some(gpu), generation, warming.asset_generation),
					"viewport": warming_viewport([width, height], &self.interaction.settings),
				}));
			}
		}
		match frame_status {
			DrawStatus::NeedsRedraw => {
				self.dirty = true;
				self.redraw_retry = Some(Instant::now() + FRAME);
			}
			DrawStatus::Rendered | DrawStatus::Suspended => {
				self.redraw_retry = None;
			}
		}
		let metrics = gpu.renderer.last_metrics();
		if let Ok(mut status) = self.status.lock() {
			if status.attached {
				status.width = width;
				status.height = height;
				status.draw_calls = metrics.draw_calls as usize;
				status.water_draw_calls = metrics.water_draw_calls as usize;
				status.atmosphere_dispatches = metrics.atmosphere_integration_dispatches;
				status.atmosphere_resolution = metrics.atmosphere_resolution;
				status.atmosphere_diagnostic = gpu.renderer.volumetric_fog_diagnostic().map(str::to_owned);
				status.render_visibility = Some(visibility_stats);
				status.visibility_diagnostic = use_detail.then(|| gpu.world_detail.preparation_error()).flatten().map(str::to_owned);
				status.instances = metrics.instances as usize;
				status.triangles = metrics.triangles as usize;
				status.gpu_time_ms = metrics.gpu_time_ms;
				status.gpu_timestamps_supported = metrics.gpu_timestamps_supported;
				if !loading && frame_status == DrawStatus::Rendered {
					self.status_pending |= advance_presented_revision(
						&mut status,
						generation,
						scene_id.as_ref(),
						revision,
					);
				}
			}
		}
		if let Some(when) = presented_at {
			let previous = self
				.last_authored_present
				.as_ref()
				.map(|(owner, scene)| (*owner, scene));
			let current = scene_id.as_ref().map(|scene| (generation, scene));
			if current != previous {
				self.last_authored_present = current.map(|(owner, scene)| (owner, scene.clone()));
			}
			if let Some(load) = self.authored_load.take() {
				let accepted = {
					let mut slot = shared
						.lock()
						.map_err(|_| "Editor document lock is poisoned")?;
					if let Some(workspace) = slot.as_mut().filter(|w| load.key.matches(w)) {
						load.timing.finish_at(LoadOutcome::Presented, when);
						if let Some((context, mut row)) = load.warming {
							row.identity.viewport =
								warming_viewport([width, height], &self.interaction.settings);
							workspace.scene_warming.record_presented(context, row);
							self.interaction.sync_scene_warming(workspace);
						}
						true
					} else {
						false
					}
				};
				if accepted {
					report(ViewportSceneLoadStage::Presented, None);
				}
			}
			if let Some((generation, run_id, scene_generation, timing)) = self.play_load.take() {
				if play_is_current(generation, &run_id, scene_generation) {
					timing.finish_at(LoadOutcome::Presented, when);
				}
			}
		}
		self.publish_editor(false);
		Ok(())
	}
}

struct ModelWarmAttempt<'a> {
	batch: Option<runtime::assets::PreparedModelBatch>,
	measurement: Option<(&'a String, &'a SceneId)>,
	mode: SceneWarmingMode,
	references_hit: bool,
	requested: bool,
}

impl ModelWarmAttempt<'_> {
	fn result(
		&self,
		key: &AuthoredLoadKey,
		request_id: String,
		mode_revision: u64,
	) -> SceneWarmingResultDto {
		let batch = self.batch.as_ref();
		SceneWarmingResultDto {
			scene_id: key.scene_id.clone(),
			scene_revision: key.revision,
			request_id,
			mode: self.mode,
			mode_revision,
			references_hit: self.references_hit,
			prepared_models: batch.map_or(0, runtime::assets::PreparedModelBatch::prepared_count),
			adopted_models: batch.map_or(0, runtime::assets::PreparedModelBatch::consumed_count),
			retained_bytes: batch.map_or(0, runtime::assets::PreparedModelBatch::retained_bytes),
		}
	}
}

impl Drop for ModelWarmAttempt<'_> {
	fn drop(&mut self) {
		let Some((request_id, scene)) = self.measurement else {
			return;
		};
		let batch = self.batch.as_ref();
		let attempt = match (self.requested, self.mode) {
			(true, SceneWarmingMode::References) => "references",
			(true, SceneWarmingMode::Models) => "decode",
			_ => "off",
		};
		let event = serde_json::json!({
			"schema_version": 2, "kind": "model_load",
			"request_id": request_id, "scene_id": scene.as_str(), "mode": attempt,
			"configured_mode": self.mode,
			"batch_matched": batch.is_some(),
			"prepared_models": batch.map_or(0, runtime::assets::PreparedModelBatch::prepared_count),
			"consumed_models": batch.map_or(0, runtime::assets::PreparedModelBatch::consumed_count),
			"retained_bytes": batch.map_or(0, runtime::assets::PreparedModelBatch::retained_bytes),
		});
		engine_logger::info!(target: "editor_model_warming", "{event}");
	}
}

fn warming_cache(
	gpu: Option<&GpuState>,
	generation: u64,
	asset_generation: u64,
) -> WarmingCacheDto {
	let state = match gpu {
		None => WarmingCacheState::Fresh,
		Some(gpu) if gpu.generation != generation || gpu.assets_invalidated => {
			WarmingCacheState::Invalidated
		}
		Some(_) => WarmingCacheState::Retained,
	};
	WarmingCacheDto {
		state,
		asset_generation,
		loaded_models: gpu.map_or(0, |gpu| gpu.assets.loaded_model_count()),
		gpu_resources: gpu.map_or(0, |gpu| gpu.assets.gpu_resource_count()),
		gpu_bytes: gpu.map_or(0, |gpu| gpu.assets.gpu_logical_bytes()),
	}
}

fn warming_viewport(
	extent: [u32; 2],
	settings: &bridge::viewport::ViewportSettingsDto,
) -> WarmingViewportDto {
	WarmingViewportDto {
		width: extent[0],
		height: extent[1],
		projection: settings.projection,
		grid: settings.grid,
		colliders: settings.colliders,
	}
}

fn log_warm(message: serde_json::Value) {
	engine_logger::info!(target: "editor_scene_warming", "{message}");
}
