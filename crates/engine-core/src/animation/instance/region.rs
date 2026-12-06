//! Prepare animation for an additive region while retaining the live instances.

use super::{
	AnimationBank, AnimationPlayback, Arc, EntityKey, Instance, MAX_ANIMATION_ELAPSED_TICKS,
	MAX_ANIMATION_INSTANCES, MotionMode, PreparedAnimationBindings, RuntimeWorld,
	check_asset_budget, clip_time, make_pose, sample_local,
};
use crate::runtime_lifecycle::RuntimeLifecycle;

impl AnimationBank {
	pub(crate) fn prepare_region_loops(
		&self,
		world: &RuntimeWorld,
		lifecycle: &RuntimeLifecycle,
		bindings: &PreparedAnimationBindings,
		incoming: &[(usize, u64)],
		fixed_hz: u32,
	) -> Result<Self, String> {
		check_asset_budget(bindings)?;
		let mut next = self.clone();
		next.prune(world);
		if incoming.is_empty() {
			return Ok(next);
		}
		if next.instances.len() + next.animators.len() + incoming.len() > MAX_ANIMATION_INSTANCES {
			return Err("World exceeds 64 animated instances".into());
		}
		let revision = self
			.revision
			.checked_add(1)
			.ok_or("Animation revision overflow")?;
		for &(index, elapsed_ticks) in incoming {
			let entity = &world.data().entities[index];
			let component = entity
				.animation
				.as_ref()
				.filter(|component| component.enabled)
				.ok_or("Region loop requires an enabled Animation component")?;
			let settings = &component.settings;
			let AnimationPlayback::SingleClip {
				clip_index,
				looping: true,
			} = settings.playback
			else {
				return Err("Region Animation must use one looping clip".into());
			};
			if fixed_hz == 0 || elapsed_ticks > MAX_ANIMATION_ELAPSED_TICKS {
				return Err("Region Animation has invalid fixed rate or elapsed ticks".into());
			}
			let asset = Arc::clone(
				bindings
					.get(&entity.key)
					.ok_or("Prepare the region's animation source")?,
			);
			asset.validate_settings(settings)?;
			let clip_index = asset.resolve_clip_index(&settings.source, clip_index)?;
			let duration = asset.clips[clip_index as usize].duration_seconds;
			let seconds = elapsed_ticks as f64 * f64::from(settings.speed_numerator)
				/ (f64::from(fixed_hz) * f64::from(settings.speed_denominator));
			let local = sample_local(
				&asset,
				clip_index as usize,
				clip_time(seconds, duration, true)?,
			)?;
			let pose = make_pose(
				asset,
				local,
				world.world_matrices()[index],
				elapsed_ticks,
				clip_index,
				MotionMode::Idle,
				revision,
			)?;
			let owner = lifecycle
				.handle(&entity.key)
				.ok_or("Region animation has no runtime owner")?;
			next.instances.insert(
				entity.key.clone(),
				Instance {
					owner,
					component: component.clone(),
					runtime_playback: None,
					pose,
					fade: None,
					active: duration > 0.0,
					region_loop: true,
				},
			);
		}
		next.revision = revision;
		Ok(next)
	}

	/// Read ordinary playback even if another view is sampling a presentation pose.
	pub(crate) fn region_loop_pose(&self, key: &EntityKey) -> Option<&super::AnimationPose> {
		self.instances
			.get(key)
			.filter(|instance| instance.region_loop)
			.map(|instance| &instance.pose)
	}

	pub(crate) fn has_region_loops(&self) -> bool {
		self.instances.values().any(|instance| instance.region_loop)
	}
}
