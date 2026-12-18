use engine_core::{
	command::GameplayModuleDescriptorDto,
	game_progress::ProgressState,
	project::ProjectData,
	scene_catalog::SceneId,
	simulation_session::{GameModule, GameModuleFactory},
};

mod paint;
#[cfg(test)]
mod tests;

pub const ID: &str = "two_room";

pub fn descriptor() -> GameplayModuleDescriptorDto {
	GameplayModuleDescriptorDto {
		id: ID.into(),
		label: "Paint Rooms".into(),
		description: "W samples paint or changes rooms. S paints the seal.".into(),
		default_roles: Vec::new(),
		scene_roles: Default::default(),
	}
}

pub struct Factory;

impl GameModuleFactory for Factory {
	fn create_progress(&self) -> Result<ProgressState, String> {
		ProgressState::new(paint::Progress::default())
	}

	fn create(&self, _: &ProjectData, scene: &SceneId) -> Result<Box<dyn GameModule>, String> {
		Ok(Box::new(paint::Room::new(scene)?))
	}
}
