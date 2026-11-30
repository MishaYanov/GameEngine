//! Read-only observations from the fixed-step actor used by world route verification.

use crate::editor::EditorSession;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RouteFocus {
	pub tick: u64,
	pub position: [f32; 3],
	pub grounded: Option<bool>,
}

impl EditorSession {
	/// Reports the same focus and ground contact that the streaming world uses.
	pub fn play_route_focus(&self) -> Option<RouteFocus> {
		let active = self.play_simulation()?;
		self.project().regions_for(active.scene_id()).next()?;
		Some(RouteFocus {
			tick: active.tick_index(),
			position: active.streaming_focus()?,
			grounded: active.local_player_grounded(),
		})
	}
}
