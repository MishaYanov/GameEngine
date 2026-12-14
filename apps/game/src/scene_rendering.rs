use super::*;
#[cfg(feature = "native-examples")]
use gameplay_catalog::cinder_oath::Phase;
#[cfg(feature = "native-examples")]
use gameplay_catalog::{castle_offense::VisorProgress, presentation::HelmetOverlay};
use renderer::ui::{ScreenOverlay, ScreenOverlayLayout};
use runtime::{
	particle_draw::ParticleDraw,
	scene::{RenderVisibility, WorldViewDetailSettings, WorldViewDetailState},
};

impl GameApp {
	pub(super) fn render(&mut self) -> Result<renderer::DrawStatus, String> {
		let result = self.render_frame();
		let outcome = match result {
			Ok(renderer::DrawStatus::Rendered) => Some(SceneLoadOutcome::Presented),
			Err(_) => Some(SceneLoadOutcome::Failed),
			_ => None,
		};
		if let Some(outcome) = outcome
			&& let Some(timing) = self.scene_load_timing.take()
		{
			timing.finish(outcome);
		}
		if matches!(result, Ok(renderer::DrawStatus::Rendered))
			&& let Some(transition) = &mut self.scene_transition
		{
			transition.waiting_frame_drawn = true;
		}
		if matches!(result, Ok(renderer::DrawStatus::Rendered))
			&& self.scene_transition.is_none()
			&& let (Some(prefetch), Some(current), Some(project)) = (
				&mut self.scene_prefetch,
				self.editor.play_scene_id(),
				self.project.as_ref(),
			) {
			prefetch.prime(current, project);
		}
		result
	}

	#[cfg(feature = "native-examples")]
	pub(super) fn exercise_visor(&mut self) -> Result<(), String> {
		if self.editor.play_progress::<VisorProgress>().is_none() {
			return Ok(());
		}
		let Some(project) = &self.project else {
			return Ok(());
		};
		let hz = project.fixed_hz;
		let Some(key) = self.effective_input_profile().and_then(|profile| {
			profile
				.actions
				.iter()
				.find(|binding| binding.id == "helmet")
				.map(|binding| binding.key)
		}) else {
			return Ok(());
		};
		let fixed_seconds = (1.0 / hz as f32) * 1.001;
		for (phase, expected) in [("closed", 1.0), ("open", 0.0)] {
			self.input.press(key);
			self.submit_play_controls()?;
			self.tick_play(fixed_seconds)?;
			self.input.release(key);
			self.submit_play_controls()?;
			for _ in 0..hz {
				self.tick_play(fixed_seconds)?;
				if self.render()? == renderer::DrawStatus::Rendered {
					self.wait_for_gpu()?;
				}
			}
			if self
				.editor
				.play_progress::<VisorProgress>()
				.map(VisorProgress::closed_amount)
				!= Some(expected)
			{
				return Err(format!(
					"Player smoke test could not reach visor state {phase}"
				));
			}
			println!("CASTLE_VISOR_SMOKE_OK phase={phase}");
		}
		Ok(())
	}

	fn render_frame(&mut self) -> Result<renderer::DrawStatus, String> {
		let _profile = renderer::profile_frame(None);
		let preparation = renderer::profile_scene_preparation();
		if let Some(camera) = self.editor.play_rig_camera() {
			self.camera = camera;
		}
		let dirty = !self.standalone_runtime && self.is_dirty();
		#[cfg(feature = "native-examples")]
		let cinder_phase = if self.standalone_runtime && !self.player_controls.is_open() {
			self.cinder_phase()
		} else {
			None
		};
		#[cfg(feature = "native-examples")]
		let cinder_duel = cinder_phase == Some(Phase::Duel);
		#[cfg(not(feature = "native-examples"))]
		let cinder_duel = false;
		#[cfg(feature = "native-examples")]
		let mouse_captured = self.mouse_captured;
		#[cfg(feature = "native-examples")]
		let visor_amount = self
			.editor
			.play_progress::<VisorProgress>()
			.map(VisorProgress::closed_amount);
		let replaying_playtest = self.replaying_playtest();
		let checkpoint_prompt = self.active_expedition().map(|_| {
			self.expedition.prompt(
				!self.editor.play_input_binds_key(Key::F5),
				!self.editor.play_input_binds_key(Key::F9),
			)
		});
		let Some(renderer) = self.renderer.as_mut() else {
			return Ok(renderer::DrawStatus::Suspended);
		};
		let Some([width, height]) = renderer.prepare()? else {
			return Ok(renderer::DrawStatus::Suspended);
		};
		let mut weather = self.editor.surface_weather();
		let expedition = self.editor
			.play_progress::<engine_gameplay_catalog::expedition::ExpeditionProgress>()
			.filter(|_| {
				self.editor.play_environment().is_none() && self.editor.play_scene_id()
					== self.project.as_ref().map(|project| &project.startup_scene_id)
			});
		if let Some(progress) = expedition {
			weather.rain_intensity = progress.environment().rain;
		}
		renderer.set_surface_weather(weather.elapsed_seconds, weather.rain_intensity);
		let game_rect = if self.standalone_runtime || self.editor.is_playing() {
			Some(
				GameContentRect::fit(width, height)
					.ok_or("Game viewport extent is out of range")?,
			)
		} else {
			None
		};
		let content_extent = game_rect.map_or([width, height], GameContentRect::extent);
		let display = self.player_controls.display();
		self.authored_ui.set_text_scale(display.overlay_style().text_scale)?;
		if let Err(error) = Self::prepare_authored_ui(
			&mut self.authored_ui,
			&self.editor,
			renderer,
			self.asset_manager.as_mut(),
			game_rect,
			self.player_controls.is_open(),
		) {
			self.authored_ui.report_error(error);
		}
		#[cfg(feature = "native-examples")]
		let has_authored_hud = self
			.editor
			.project()
			.is_some_and(|project| project.game_hud.is_some());
		let scale = self
			.window
			.as_ref()
			.map_or(1.0, |window| window.scale_factor());
		let style = self
			.player_controls
			.caption_preview_style()
			.unwrap_or_else(|| display.overlay_style());
		let mut hud_rows = Vec::new();
		if self.standalone_runtime {
			let capacity = ScreenOverlay::capacity_with_style(content_extent, scale, style);
			if capacity.rows > 0 {
				hud_rows = self
					.player_controls
					.rows_with_feedback(
						capacity.rows,
						capacity.columns,
						&self.feedback_audio,
						&self.project_sound,
					)
					.unwrap_or_else(|| {
						let mut rows = gameplay_hud_rows(self.editor.play_status().as_ref());
						if let Some(prompt) = checkpoint_prompt.filter(|text| !text.is_empty()) {
							rows.push(prompt);
						}
						if self.authored_ui.last_error().is_some() {
							rows.insert(0, "Custom HUD could not load. See the Player log.".into());
						}
						if let Some(transition) = &self.scene_transition {
							rows.retain(|row| !row.starts_with("Scene ") && row != "Paused");
							rows.insert(
								0,
								format!(
									"Loading {}  /  F7: Cancel",
									transition.attempt.scene_id().as_str()
								),
							);
						} else if self.failed_scene_transition.is_some() {
							rows.insert(0, "Could not load scene  /  F8: Retry".into());
						}
						if let Some(message) = &self.world_streaming_status {
							rows.insert(0, message.clone());
						}
						#[cfg(feature = "native-examples")]
						if cinder_phase.is_some() {
							rows.retain(|row| !row.starts_with("Score "));
						}
						#[cfg(feature = "native-examples")]
						if cinder_phase == Some(Phase::Intro) {
							rows.truncate(capacity.rows);
							return rows;
						}
						#[cfg(feature = "native-examples")]
						if cinder_duel {
							rows.push(
								if mouse_captured {
									"WASD Move  /  Mouse Aim"
								} else {
									"Click to aim  /  WASD Move"
								}
								.into(),
							);
							rows.push("LMB or F Strike".into());
						}
						#[cfg(feature = "native-examples")]
						if cinder_phase == Some(Phase::Defeat) {
							rows.push("F10 to restart".into());
						}
						rows.truncate(capacity.rows);
						if display.cue_captions {
							let required = usize::from(!rows.is_empty());
							insert_captions(
								&mut rows,
								required,
								capacity.rows,
								self.feedback_captions.rows(Instant::now(), display),
							);
						}
						if rows.len() < capacity.rows
							&& let Some(trace) = &self.play_trace
						{
							rows.push(if trace.is_full() {
								"Playtrace full. Quit to save".into()
							} else {
								"Recording playtrace".into()
							});
						}
						if rows.len() < capacity.rows && self.portable_playtest.is_some() {
							use runtime::playtest_trace::PlaytestRecordingStatus;
							let label = if replaying_playtest {
								"Replaying playtest. Esc to cancel"
							} else if self.editor.playtest_recording_status() == PlaytestRecordingStatus::LimitReached {
								"Playtest full. Quit to save"
							} else if self.editor.playtest_recording_status() == PlaytestRecordingStatus::Interrupted {
								"Playtest recording interrupted"
							} else {
								"Recording playtest. Quit to save"
							};
							rows.push(label.into());
						}
						if !replaying_playtest && rows.len() < capacity.rows {
							rows.push(if cfg!(windows) {
								"Esc / Menu: Controls".into()
							} else {
								"Esc: Controls".into()
							});
						}
						rows
					});
			}
		}
		let aspect = game_rect.map_or(width as f32 / height as f32, GameContentRect::aspect);
		let camera_uniform = CameraUniform::from_view_projection(self.camera.view_projection(aspect)?);

		let sky = expedition.map(engine_gameplay_catalog::expedition_environment::sky);
		let environment_profile = self.editor.play_environment().or(sky.as_ref());
		self.scene.apply_renderer_lights_at(renderer, environment_profile)?;
		let exposure_key = {
			use std::hash::{Hash, Hasher};
			let mut hash = std::hash::DefaultHasher::new();
			self.editor.play_scene_id().hash(&mut hash);
			if let Some(status) = self.editor.play_status() {
				status.run_id.hash(&mut hash);
				status.scene_generation.hash(&mut hash);
			}
			hash.finish()
		};
		self.scene.apply_renderer_exposure(renderer, exposure_key)?;
		self.scene.apply_renderer_probe_grid(renderer, self.asset_manager.as_mut())?;
		self.scene.apply_renderer_atmosphere_at(renderer, environment_profile)?;
		runtime::scene::Scene::configure_sky_at(
			renderer,
			self.asset_manager.as_mut(),
			self.scene.sky_settings(),
			self.scene.environment(),
			environment_profile,
		)?;
		let visibility = if self.tools.culling {
			RenderVisibility::from_camera(renderer, &camera_uniform, None)?
		} else {
			RenderVisibility::default()
		};
		self.particle_samples.clear();
		self.particle_samples.extend(self.editor.play_particles());
		if let Some(progress) = expedition {
			engine_gameplay_catalog::expedition_environment::rain(
				progress, self.editor.play_world(), weather.elapsed_seconds, &mut self.particle_samples,
			);
		}
		ParticleDraw::prepare(
			&mut self.particle_draw,
			renderer,
			&camera_uniform,
			&self.particle_samples,
			self.asset_manager.as_mut(),
		)?;
		let world = self.editor.play_scene_id();
		let lods = self
			.project
			.iter()
			.flat_map(|project| &project.world_lods)
			.filter(|lod| world == Some(&lod.world));
		let resident = self.editor.resident_regions();
		let (mut objects, mut stats) = if self.tools.culling
			&& let Some(settings) = self.project.as_ref().map(|project| &project.visibility).filter(|settings| !settings.is_empty())
		{
			let detail = self.world_detail.get_or_insert_with(WorldViewDetailState::from_environment);
			detail.prepare_scene_assets(&mut self.scene, self.asset_manager.as_mut(), renderer, settings);
			let scene_revision = {
				use std::hash::{Hash, Hasher};
				let mut hash = std::hash::DefaultHasher::new();
				exposure_key.hash(&mut hash);
				self.scene.visibility_topology().hash(&mut hash);
				resident.hash(&mut hash);
				hash.finish()
			};
			let protected = self.editor.selected_entity().and_then(|id| self.scene.key(id));
			let protected = protected.into_iter().cloned().collect::<Vec<_>>();
			self.scene.try_render_world_view_with_detail(
				&visibility, &[], lods, self.camera.position, &resident,
				(detail, WorldViewDetailSettings { settings, camera: &camera_uniform,
					physical: content_extent, scene_revision, protected_selection: &protected }),
			)?
		} else {
			self.scene.try_render_world_view(&visibility, &[], lods, self.camera.position, &resident)?
		};
		for object in self.particle_draw.iter().flat_map(ParticleDraw::objects) {
			stats.draw_calls += 1;
			stats.triangles += object.index_range().len() / 3;
			objects.push(object);
		}
		if !self.standalone_runtime
			&& self.authored.is_none()
			&& let Some(object) = self
				.selection_overlay
				.as_ref()
				.and_then(|overlay| overlay.object(&self.scene, &self.editor))
		{
			stats.draw_calls += 1;
			stats.triangles += object.mesh().index_count() as usize / 3;
			objects.push(object);
		}

		if !self.standalone_runtime {
			if self.authored.is_none()
				&& let Some(transform) = self
					.editor
					.selected_entity()
					.map(|id| runtime::gizmo::GizmoPose::from_scene(&self.scene, id))
					.transpose()?
				&& let Some(gizmo) = self.tools.gizmo.as_mut()
			{
				gizmo.prepare(
					renderer,
					&self.camera,
					content_extent,
					transform,
					self.tools.panel.mode,
					self.tools.drag.as_ref().map(|drag| drag.axis),
				)?;
				let object = gizmo.object();
				stats.draw_calls += 1;
				stats.triangles += object.mesh().index_count() as usize / 3;
				objects.push(object);
			}
			// The panel is one batched draw. Include its previous geometry in
			// displayed totals; the current text has the same quad count.
			if let Some(panel) = self.tools.panel.object() {
				stats.draw_calls += 1;
				stats.triangles += panel.mesh().index_count() as usize / 3;
			}
			self.tools.panel.prepare(
				renderer,
				content_extent,
				scale,
				PanelView {
					scene: &self.scene,
					editor: &self.editor,
					models: &self.tools.models,
					playing: self.authored.is_some(),
					dirty,
					stats,
					frame_ms: self.tools.metrics.frame_ms,
					cpu_ms: self.tools.metrics.cpu_ms,
					culling: self.tools.culling,
				},
			)?;
			if let Some(panel) = self.tools.panel.object() {
				objects.push(panel);
			}
		}
		#[cfg(feature = "native-examples")]
		if let Some(amount) = visor_amount {
			let light = renderer.aperture_light(self.camera.position, self.camera.target());
			HelmetOverlay::prepare(&mut self.helmet_overlay, renderer, amount, light)?;
			objects.extend(self.helmet_overlay.iter().flat_map(HelmetOverlay::objects));
		}
		if self.standalone_runtime && (!hud_rows.is_empty() || cinder_duel) {
			if self.game_hud.is_none() {
				self.game_hud = Some(ScreenOverlay::new(renderer)?);
			}
			let hud = self.game_hud.as_mut().expect("initialized HUD");
			#[cfg(feature = "native-examples")]
			let panel = match cinder_phase {
				Some(phase) => ScreenOverlayLayout::Compact {
					bottom: phase == Phase::Intro,
					aim: cinder_duel && !has_authored_hud,
				},
				None => ScreenOverlayLayout::Standard,
			};
			#[cfg(not(feature = "native-examples"))]
			let panel = ScreenOverlayLayout::Standard;
			hud.prepare_with_layout(renderer, content_extent, scale, &hud_rows, style, panel)?;
			if let Some(object) = hud.object() {
				objects.push(object);
			}
		}
		objects.extend(self.authored_ui.objects());
		self.tools.stats = stats;

		drop(preparation);
		let result = match game_rect {
			Some(rect) => renderer.draw_in_rect(&camera_uniform, &objects, rect.pixels()),
			None => renderer.draw(&camera_uniform, &objects),
		};
		if result.as_ref().is_ok_and(|status| *status == renderer::DrawStatus::Rendered)
			&& self.project.as_ref().is_some_and(|project| !project.visibility.is_empty())
			&& self.last_visibility_profile.is_none_or(|last| last.elapsed().as_secs() >= 5)
		{
			let visibility = self.tools.stats;
			let gpu = renderer.last_metrics();
			engine_logger::info!(target: "game_visibility",
				"full_detail={}, lod={}, frustum={}, occluded={}, occlusion_cells={}, build_us={}, query_us={}, exhausted={}, draws={}, triangles={}, directional_shadow_draws={}, local_shadow_draws={}",
				visibility.full_detail_entities, visibility.lod_entities, visibility.frustum_culled_entities,
				visibility.occluded_entities, visibility.occlusion_cells, visibility.occlusion_build_us,
				visibility.occlusion_query_us, visibility.occlusion_budget_exhausted, gpu.draw_calls,
				gpu.triangles, gpu.directional_shadow_draw_calls, gpu.local_shadow_draw_calls);
			if let Some(error) = self.world_detail.as_ref().and_then(WorldViewDetailState::preparation_error) {
				engine_logger::warn!(target: "game_visibility", "{error}");
			}
			self.last_visibility_profile = Some(Instant::now());
		}
		result
	}
}

fn insert_captions(
	rows: &mut Vec<String>,
	mut after_required: usize,
	capacity: usize,
	captions: impl Iterator<Item = &'static str>,
) {
	for caption in captions {
		if after_required >= capacity {
			break;
		}
		if rows.iter().any(|row| {
			let status = row
				.rsplit_once(": ")
				.map_or(row.as_str(), |(_, suffix)| suffix);
			status.eq_ignore_ascii_case(caption)
		}) {
			continue;
		}
		rows.insert(after_required, caption.into());
		rows.truncate(capacity);
		after_required += 1;
	}
}

pub(super) fn gameplay_hud_rows(
	status: Option<&runtime::editor::command::PlayStatusDto>,
) -> Vec<String> {
	let Some(status) = status else {
		return Vec::new();
	};
	let mut rows = Vec::new();
	if let Some(gameplay) = &status.gameplay {
		rows.push(gameplay.objective.clone());
		if let Some(detail) = &gameplay.detail {
			rows.push(detail.clone());
		}
		if let Some(score) = gameplay.score {
			rows.push(format!("Score {score}"));
		}
		if gameplay.completed {
			rows.push("F10 to restart".into());
		}
	}
	if let Some(sequence) = &status.sequence {
		if let Some(subtitle) = &sequence.subtitle {
			rows.insert(0, subtitle.clone());
		}
		rows.push("Enter: Skip cutscene".into());
	}
	if status.paused {
		rows.push("Paused".into());
	}
	if let Some(scene) = &status.pending_scene_id {
		rows.push(format!("Scene {} pending. F8 to retry", scene.as_str()));
	}
	rows
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn captions_keep_objective_and_prompt_before_optional_rows() {
		let mut rows = vec![
			"Find gate".to_owned(),
			"E: Open gate".to_owned(),
			"Score 1".to_owned(),
		];
		insert_captions(
			&mut rows,
			2,
			3,
			["Key collected", "Gate opened"].into_iter(),
		);
		assert_eq!(rows, ["Find gate", "E: Open gate", "Key collected"]);

		let mut rows = vec!["Reach exit".to_owned(), "Garden: Key collected".to_owned()];
		insert_captions(&mut rows, 1, 3, ["Key collected"].into_iter());
		assert_eq!(rows, ["Reach exit", "Garden: Key collected"]);
	}
}
