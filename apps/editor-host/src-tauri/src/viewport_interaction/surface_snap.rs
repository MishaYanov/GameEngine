use super::*;

pub(super) struct SurfaceSnapDrag {
	excluded: HashSet<String>,
	moving: Vec<PickTarget>,
	pivot: Vec3,
	start: [f64; 2],
	pivot_offset: [f64; 2],
	snap_step: Option<f32>,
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
		let ray = camera
			.ray(self.pivot_pixel(point), extent, projection)
			.ok()?;
		let (contact, normal) = tools::pick_contact(ray, targets, &self.excluded)?;
		contact_delta(&self.moving, self.pivot, contact, normal, self.snap_step)
	}

	fn pivot_pixel(&self, pointer: [f64; 2]) -> [f64; 2] {
		[
			pointer[0] + self.pivot_offset[0],
			pointer[1] + self.pivot_offset[1],
		]
	}
}

impl ViewportInteraction {
	pub(super) fn surface_snap_drag(
		&self,
		workspace: &EditorWorkspace,
		roots: &[MoveTarget],
		pivot: Vec3,
		start: [f64; 2],
		snap_step: Option<f32>,
	) -> Option<SurfaceSnapDrag> {
		let matrix = self
			.camera
			.view_projection(self.last_extent, self.settings.projection)
			.ok()?;
		let center = tools::project(matrix, self.last_extent, pivot)?;
		let pivot_offset = [
			f64::from(center.x) - start[0],
			f64::from(center.y) - start[1],
		];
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
		// Capture the moving meshes and transforms before their first preview changes the scene.
		let (excluded, moving): (HashSet<_>, Vec<_>) = moving
			.map(|target| (target.key.clone(), target.clone()))
			.unzip();
		(!moving.is_empty()).then_some(SurfaceSnapDrag {
			excluded,
			moving,
			pivot,
			start,
			pivot_offset,
			snap_step,
		})
	}
}

/// Touch the hit plane with the nearest point on the moving geometry while preserving rotation.
fn contact_delta(
	moving: &[PickTarget],
	pivot: Vec3,
	hit: Vec3,
	normal: Vec3,
	snap_step: Option<f32>,
) -> Option<Vec3> {
	let support = moving
		.iter()
		.map(|target| target.minimum_support(pivot, normal))
		.reduce(f64::min)?;
	tools::snap_in_plane(hit - pivot - normal * support as f32, normal, snap_step)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn group_contacts_both_floor_and_wall_without_moving_individual_members() {
		let moving = [
			Bounds3::from_points([[-1., -2., -1.], [1., 0., 1.]])
				.unwrap()
				.unwrap(),
			Bounds3::from_points([[1., -1., -1.], [2., 1., 1.]])
				.unwrap()
				.unwrap(),
		]
		.map(|bounds| PickTarget::new(String::new(), bounds));
		let floor = contact_delta(&moving, Vec3::ZERO, Vec3::new(4., 3., 5.), Vec3::Y, None);
		assert_eq!(floor, Some(Vec3::new(4., 5., 5.)));
		let wall = contact_delta(&moving, Vec3::ZERO, Vec3::new(4., 3., 5.), -Vec3::X, None);
		assert_eq!(wall, Some(Vec3::new(2., 3., 5.)));
	}

	#[test]
	fn surface_cursor_keeps_the_offset_from_an_off_center_grab() {
		let drag = SurfaceSnapDrag {
			excluded: HashSet::new(),
			moving: Vec::new(),
			pivot: Vec3::ZERO,
			start: [404.0, 298.0],
			pivot_offset: [-4.0, 2.0],
			snap_step: None,
		};
		assert_eq!(drag.pivot_pixel(drag.start), [400.0, 300.0]);
		assert_eq!(drag.pivot_pixel([624.0, 351.0]), [620.0, 353.0]);
	}

	#[test]
	fn surface_and_grid_snap_quantize_drag_increments_without_leaving_the_plane() {
		let pivot = Vec3::new(0.13, 0.2, -0.1);
		let half_size = Vec3::splat(0.5);
		let bounds = Bounds3::new(
			(pivot - half_size).to_array(),
			(pivot + half_size).to_array(),
		)
		.unwrap();
		let moving = [PickTarget::new("cube".into(), bounds)];
		let hit = Vec3::new(1.53, 2.31, 0.31);
		let normal = Vec3::new(0.3, 0.7, -0.2).normalize();
		let delta = contact_delta(&moving, pivot, hit, normal, Some(0.25)).unwrap();
		let support = Vec3::select(normal.cmpge(Vec3::ZERO), -half_size, half_size);
		assert!((pivot + delta + support - hit).dot(normal).abs() < 1e-6);
		assert_eq!(delta.x, 1.75);
		assert_eq!(delta.z, 0.25);
	}
}
