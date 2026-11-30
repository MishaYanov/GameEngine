use super::*;

pub(super) struct SurfaceSnapDrag {
	excluded: HashSet<String>,
	bounds: Vec<Bounds3>,
	pivot: Vec3,
	start: [f64; 2],
}

impl SurfaceSnapDrag {
	pub(super) fn delta(
		&self,
		camera: &EditorCamera,
		extent: [u32; 2],
		projection: ViewportProjection,
		point: [f64; 2],
		targets: &[PickTarget],
	) -> Option<Vec3> {
		if (point[0] - self.start[0]).hypot(point[1] - self.start[1]) < 1.0 {
			return Some(Vec3::ZERO);
		}
		let ray = camera.ray(point, extent, projection).ok()?;
		let (contact, normal) = tools::pick_contact(ray, targets, &self.excluded)?;
		contact_delta(&self.bounds, self.pivot, contact, normal)
	}
}

impl ViewportInteraction {
	pub(super) fn surface_snap_drag(
		&self,
		workspace: &EditorWorkspace,
		roots: &[MoveTarget],
		pivot: Vec3,
		start: [f64; 2],
	) -> Option<SurfaceSnapDrag> {
		let document = workspace.backend.session().authored_document();
		let parents: HashMap<_, _> = document
			.entities
			.iter()
			.filter_map(|entity| Some((entity.key.as_str(), entity.parent.as_ref()?.as_str())))
			.collect();
		let roots: HashSet<_> = roots.iter().map(|target| target.key.as_str()).collect();
		let moving = self.targets.iter().filter(|target| {
			let mut entity = target.key.as_str();
			loop {
				if roots.contains(entity) {
					return true;
				}
				let Some(&parent) = parents.get(entity) else {
					return false;
				};
				entity = parent;
			}
		});
		let (excluded, bounds): (HashSet<_>, Vec<_>) = moving
			.map(|target| (target.key.clone(), target.bounds))
			.unzip();
		(!bounds.is_empty()).then_some(SurfaceSnapDrag {
			excluded,
			bounds,
			pivot,
			start,
		})
	}
}

/// Touch the hit plane with the nearest support of the moving bounds while preserving rotation.
fn contact_delta(bounds: &[Bounds3], pivot: Vec3, hit: Vec3, normal: Vec3) -> Option<Vec3> {
	let support = bounds
		.iter()
		.map(|bounds| {
			let a = Vec3::from_array(bounds.min());
			let b = Vec3::from_array(bounds.max());
			let corner = Vec3::select(normal.cmpge(Vec3::ZERO), a, b);
			(corner - pivot).dot(normal)
		})
		.reduce(f32::min)?;
	let delta = hit - pivot - normal * support;
	delta.is_finite().then_some(delta)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn group_contacts_both_floor_and_wall_without_moving_individual_members() {
		let bounds = [
			Bounds3::from_points([[-1., -2., -1.], [1., 0., 1.]])
				.unwrap()
				.unwrap(),
			Bounds3::from_points([[1., -1., -1.], [2., 1., 1.]])
				.unwrap()
				.unwrap(),
		];
		let floor = contact_delta(&bounds, Vec3::ZERO, Vec3::new(4., 3., 5.), Vec3::Y);
		assert_eq!(floor, Some(Vec3::new(4., 5., 5.)));
		let wall = contact_delta(&bounds, Vec3::ZERO, Vec3::new(4., 3., 5.), -Vec3::X);
		assert_eq!(wall, Some(Vec3::new(2., 3., 5.)));
	}
}
