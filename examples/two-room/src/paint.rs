use engine_core::{
	EntityKey,
	collision::CollisionWorld,
	game_progress::{GameProgress, ProgressView},
	scene_catalog::SceneId,
	scene_data::MaterialOverrideData,
	simulation_session::{
		ActionWriter, GameModule, GameplayContext, GameplayStatus, InputFrame, SimulationAction,
	},
	triggers::TriggerPhase,
	world::RuntimeWorld,
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Paint {
	Azure,
}

impl Paint {
	fn color(self) -> [f32; 4] {
		match self {
			Self::Azure => [0.03, 0.38, 0.95, 1.0],
		}
	}
}

#[derive(Clone, PartialEq, Default, Debug)]
pub(super) struct Progress {
	sample: Option<Paint>,
	seal: Option<Paint>,
	rewards: u8,
	visited: bool,
}

pub(super) enum Change {
	Sample,
	PaintSeal,
	Arrive,
}

impl GameProgress for Progress {
	type Action = Change;
	fn retained_bytes(&self) -> usize {
		size_of::<Self>()
	}
	fn action_bytes(_: &Change) -> usize {
		size_of::<Change>()
	}
	fn validate(&self) -> Result<(), String> {
		if self.rewards != u8::from(self.seal.is_some())
			|| self.seal.is_some() && self.seal != self.sample
			|| self.visited && self.seal.is_none()
		{
			return Err("Inconsistent seal progress".into());
		}
		Ok(())
	}

	fn apply(&mut self, change: &Change) -> Result<(), String> {
		match change {
			Change::Sample => self.sample = Some(Paint::Azure),
			Change::PaintSeal if self.sample.is_some() && self.seal.is_none() => {
				self.seal = self.sample;
				self.rewards += 1;
			}
			Change::PaintSeal => return Err("A fresh seal and sample are required".into()),
			Change::Arrive => self.visited = true,
		}
		Ok(())
	}
}

pub(super) struct Room {
	studio: bool,
	bucket: EntityKey,
	seal: EntityKey,
}

impl Room {
	pub(super) fn new(scene: &SceneId) -> Result<Self, String> {
		let studio = match scene.as_str() {
			"studio" => true,
			"hall" => false,
			_ => return Err("Unknown room".into()),
		};
		Ok(Self {
			studio,
			bucket: EntityKey::new("bucket")?,
			seal: EntityKey::new("seal")?,
		})
	}

	fn color(world: &RuntimeWorld, key: &EntityKey) -> Option<[f32; 4]> {
		world.data().entities[world.entity_index(key)?]
			.material
			.as_ref()
			.map(|m| m.base_color_factor)
	}

	fn restore(&self, paint: Paint, out: &mut ActionWriter<'_>) -> Result<(), String> {
		// The host validates both targets and progress in one fixed-step transaction.
		for (key, color) in [
			(&self.bucket, [0.2, 0.2, 0.2, 1.0]),
			(&self.seal, paint.color()),
		] {
			out.push(SimulationAction::SetMaterial {
				entity: key.clone(),
				material: Some(MaterialOverrideData {
					base_color_factor: color,
					binding: None,
					saturation: None,
					source_graph: None,
					pbr: None,
				}),
			})?;
		}
		Ok(())
	}
}

impl GameModule for Room {
	fn needs_tick(&self, input: &InputFrame) -> bool {
		!input.is_idle()
	}

	fn plan(
		&self,
		_: &RuntimeWorld,
		_: &InputFrame,
		_: f32,
		_: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		Err("Room requires run progress".into())
	}

	fn plan_with_progress(
		&self,
		ctx: GameplayContext<'_>,
		out: &mut ActionWriter<'_>,
	) -> Result<(), String> {
		let run = ctx
			.progress
			.get::<Progress>()
			.ok_or("Missing room progress")?;
		if ctx.triggers.iter().any(|edge| {
			edge.phase == TriggerPhase::Enter
				&& edge.sensor.as_str() == "arrival"
				&& edge.other.as_str() == "actor"
		}) {
			if self.studio {
				if let Some(paint) = run.seal {
					self.restore(paint, out)?;
				}
			} else if run.seal.is_some() && !run.visited {
				out.push_progress::<Progress>(Change::Arrive)?;
			}
		}
		if ctx.input.action_pressed("interact") {
			if !self.studio || run.seal.is_some() {
				return out.push(SimulationAction::RequestScene {
					scene_id: SceneId::new(if self.studio { "hall" } else { "studio" })?,
				});
			}
			if ctx.world.binding_key("paint_azure") != Some(&self.bucket)
				|| ctx.runtime_handle(&self.bucket).is_none()
			{
				return Err("Studio requires the paint_azure bucket".into());
			}
			out.push_progress::<Progress>(Change::Sample)?;
		} else if self.studio
			&& ctx.input.action_pressed("apply")
			&& run.seal.is_none()
			&& let Some(paint) = run.sample
		{
			out.push_progress::<Progress>(Change::PaintSeal)?;
			self.restore(paint, out)?;
		}
		Ok(())
	}

	fn status_in_world(
		&self,
		world: &RuntimeWorld,
		_: &CollisionWorld,
		progress: ProgressView<'_>,
	) -> Option<GameplayStatus> {
		let run = progress.get::<Progress>()?;
		let label = match run.sample {
			Some(Paint::Azure) => "Azure",
			None => "Empty",
		};
		let seal = Self::color(world, &self.seal);
		let detail = if !self.studio {
			if run.visited { "Hall arrived" } else { "Hall" }
		} else {
			match seal {
				Some(color) if color == Paint::Azure.color() => "Seal Azure",
				Some([0.5, 0.5, 0.5, 1.0]) => "Seal gray",
				_ => "Seal unavailable",
			}
		};
		Some(GameplayStatus {
			objective: format!("Paint {label}"),
			detail: Some(detail.into()),
			score: Some(run.rewards.into()),
			completed: run.visited && self.studio && seal == run.seal.map(Paint::color),
		})
	}
}
