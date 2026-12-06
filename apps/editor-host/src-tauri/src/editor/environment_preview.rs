//! Optional paused sampling of the authored environment profile.

use runtime::{environment_profile::RuntimeEnvironment, scene_catalog::SceneId};
use serde::Deserialize;

use super::EditorWorkspace;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentPreviewRequest {
	scene_id: SceneId,
	expected_generation: u64,
	expected_revision: u64,
	phase_ticks: Option<u32>,
}

pub(super) struct EnvironmentPreview {
	scene: SceneId,
	revision: u64,
	value: RuntimeEnvironment,
}

impl EditorWorkspace {
	pub(crate) fn edit_environment_preview(
		&mut self,
		request: EnvironmentPreviewRequest,
	) -> Result<Option<RuntimeEnvironment>, String> {
		self.check_terrain_scope(
			request.expected_generation,
			&request.scene_id,
			request.expected_revision,
		)?;
		let session = self.backend.session();
		let Some(phase) = request.phase_ticks else {
			self.environment_preview = None;
			return Ok(None);
		};
		let profile = session
			.project()
			.environment_profile_for(&request.scene_id)
			.ok_or("The active scene has no environment profile")?;
		if phase >= profile.duration_ticks {
			return Err("Preview phase must be inside the authored cycle".into());
		}
		let value = RuntimeEnvironment::evaluate(session.project(), &request.scene_id, phase)
			.ok_or("Could not evaluate the environment preview")?;
		self.environment_preview = Some(EnvironmentPreview {
			scene: request.scene_id,
			revision: request.expected_revision,
			value: value.clone(),
		});
		Ok(Some(value))
	}

	pub(crate) fn active_environment_preview(&self) -> Option<&RuntimeEnvironment> {
		let session = self.backend.session();
		self.environment_preview
			.as_ref()
			.filter(|preview| {
				!session.is_playing()
					&& preview.revision == session.revision()
					&& &preview.scene == session.active_scene_id()
			})
			.map(|preview| &preview.value)
	}

	pub(crate) fn discard_stale_environment_preview(&mut self) -> bool {
		if self.environment_preview.is_some() && self.active_environment_preview().is_none() {
			self.environment_preview = None;
			return true;
		}
		false
	}
}
