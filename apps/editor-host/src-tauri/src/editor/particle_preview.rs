//! A scoped Edit-mode emitter that shares runtime sampling and collision.

use std::{sync::Arc, time::Instant};

use runtime::{
	EntityKey,
	components::ParticleEmitterSettings,
	particle_draw::{ParticlePreview, ParticleSample},
	scene_catalog::SceneId,
	time::FrameClock,
};
use serde::Deserialize;

use super::EditorWorkspace;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticlePreviewRequest {
	expected_generation: u64,
	expected_revision: u64,
	scene_id: SceneId,
	key: EntityKey,
	component_id: String,
	settings: Option<ParticleEmitterSettings>,
	running: bool,
	restart: u32,
}

pub(super) struct SceneParticlePreview {
	token: Arc<()>,
	scene: SceneId,
	scene_revision: u64,
	key: EntityKey,
	component_id: String,
	settings: ParticleEmitterSettings,
	preview: ParticlePreview,
	running: bool,
	restart: u32,
	clock: FrameClock,
	credit: f64,
}

impl SceneParticlePreview {
	fn owns(&self, request: &ParticlePreviewRequest) -> bool {
		self.scene == request.scene_id
			&& self.key == request.key
			&& self.component_id == request.component_id
	}

	fn advance(&mut self, now: Instant) -> bool {
		let hz = f64::from(self.preview.fixed_hz());
		self.credit += self.clock.tick(now).as_secs_f64() * hz;
		let steps = (self.credit as u32).min(4);
		self.credit -= self.credit.floor();
		let mut changed = false;
		for _ in 0..steps {
			changed |= self.preview.step();
		}
		changed
	}
}

impl EditorWorkspace {
	pub(crate) fn edit_particle_preview(
		&mut self,
		mut request: ParticlePreviewRequest,
	) -> Result<(), String> {
		if self.generation != request.expected_generation {
			return Err("The particle preview belongs to a different project".into());
		}
		let Some(settings) = request.settings.take() else {
			if self
				.particle_preview
				.as_ref()
				.is_some_and(|preview| preview.owns(&request))
			{
				self.particle_preview = None;
			}
			return Ok(());
		};
		self.check_revision(request.expected_revision)?;
		let session = self.backend.session();
		let document = session.authored_document();
		let selection_matches = session.selection() == [request.key.clone()];
		if session.is_playing()
			|| session.has_transaction()
			|| session.active_scene_id() != &request.scene_id
			|| !selection_matches
			|| !document.entities.iter().any(|entity| {
				entity.key == request.key
					&& entity
						.particle_emitter
						.as_ref()
						.is_some_and(|emitter| emitter.id.as_str() == request.component_id)
			}) {
			return Err("Select the original emitter in Edit mode to preview particles".into());
		}
		settings.validate()?;
		let scene_revision = session.scene_revision();
		let existing = self
			.particle_preview
			.as_mut()
			.filter(|preview| preview.owns(&request) && preview.scene_revision == scene_revision);
		if let Some(preview) = existing {
			if preview.settings != settings || preview.restart != request.restart {
				validate_sprite(&self.asset_root, &settings)?;
				preview.preview.restart(&settings)?;
				preview.credit = 0.0;
				preview.clock.reset();
				preview.settings = settings;
				preview.restart = request.restart;
				preview.token = Arc::new(());
			}
			if preview.running != request.running {
				preview.clock.reset();
				preview.running = request.running;
			}
			return Ok(());
		}
		validate_sprite(&self.asset_root, &settings)?;
		let preview = session.prepare_particle_preview(&request.key, &settings)?;
		self.particle_preview = Some(SceneParticlePreview {
			token: Arc::new(()),
			scene: request.scene_id,
			scene_revision,
			key: request.key,
			component_id: request.component_id,
			settings,
			preview,
			running: request.running,
			restart: request.restart,
			clock: FrameClock::default(),
			credit: 0.0,
		});
		Ok(())
	}

	pub(crate) fn discard_stale_particle_preview(&mut self) -> bool {
		let session = self.backend.session();
		let stale = self.particle_preview.as_ref().is_some_and(|preview| {
			session.is_playing()
				|| session.scene_revision() != preview.scene_revision
				|| session.active_scene_id() != &preview.scene
				|| session.selection() != std::slice::from_ref(&preview.key)
		});
		if stale {
			self.particle_preview = None;
		}
		stale
	}

	/// Returns whether to wake for another frame and whether the current samples changed.
	pub(crate) fn tick_particle_preview(
		&mut self,
		active: bool,
		tick: Option<Instant>,
	) -> (bool, bool) {
		let removed = self.discard_stale_particle_preview();
		let Some(preview) = &mut self.particle_preview else {
			return (false, removed);
		};
		if !active || !preview.running {
			preview.clock.reset();
			return (false, false);
		}
		(true, tick.is_some_and(|now| preview.advance(now)))
	}

	pub(crate) fn append_particle_preview(
		&self,
		samples: &mut Vec<ParticleSample>,
	) -> Option<Arc<()>> {
		let preview = self.particle_preview.as_ref()?;
		samples.extend(preview.preview.samples());
		Some(Arc::clone(&preview.token))
	}

	pub(crate) fn stop_particle_preview(&mut self, token: &Arc<()>) -> bool {
		if self
			.particle_preview
			.as_ref()
			.is_none_or(|preview| !Arc::ptr_eq(&preview.token, token))
		{
			return false;
		}
		self.particle_preview = None;
		true
	}
}

fn validate_sprite(
	root: &std::path::Path,
	settings: &ParticleEmitterSettings,
) -> Result<(), String> {
	let Some(id) = &settings.sprite_asset_id else {
		return Ok(());
	};
	let (_, sprite) = bridge::particle_sprite::read_project(root, id)?;
	if settings.sprite_sheet.is_some_and(|sheet| {
		u32::from(sheet.columns) > sprite.width || u32::from(sheet.rows) > sprite.height
	}) {
		return Err("The sprite sheet grid exceeds the PNG dimensions".into());
	}
	Ok(())
}
