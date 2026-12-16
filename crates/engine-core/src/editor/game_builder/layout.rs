//! Build editable geometry in the active scene. Streaming cell documents are untouched.
use super::*;
use crate::{
	components::NO_MESH_PATH,
	scene_data::{MaterialOverrideData, TransformData},
};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

mod sketch;

pub(super) const MAP_BINDING: &str = "game_builder_map";
const FLOOR: [f32; 4] = [0.42, 0.50, 0.54, 1.];
const WALL: [f32; 4] = [0.66, 0.72, 0.77, 1.];
const ACCENT: [f32; 4] = [0.88, 0.39, 0.14, 1.];

impl GameBuilderDraft {
	pub(super) fn validate_layout(&self) -> Result<(), String> {
		if !matches!(
			self.preset.as_str(),
			"room" | "courtyard" | "course" | "connected" | "platform" | "sketch" | "selection"
		) {
			return Err("Choose a supported layout preset".into());
		}
		if !(4.0..=512.).contains(&self.width)
			|| !(4.0..=512.).contains(&self.depth)
			|| !(0.1..=64.).contains(&self.wall_height)
			|| !(0.5..=32.).contains(&self.cell_size)
			|| !(0.1..=10.).contains(&self.scale)
		{
			return Err(
				"Use dimensions 4–512 m, walls 0.1–64 m, cells 0.5–32 m and scale 0.1–10".into(),
			);
		}
		if !self.grid.is_empty() || self.includes("map") && self.preset == "sketch" {
			sketch::validate_grid(&self.grid, self.includes("map") && self.preset == "sketch")?;
		}
		capture::validate_objects(&self.objects)?;
		if self.includes("map") && self.preset == "selection" && self.objects.is_empty() {
			return Err("Capture selected objects before applying the layout".into());
		}
		Ok(())
	}

	/// Static parts only. A world placement supplies its own parent, transform and identity.
	pub fn world_layout(&self) -> Result<Vec<CapturedObject>, String> {
		self.validate()?;
		Ok(match self.preset.as_str() {
			"selection" => self.objects.clone(),
			"sketch" => sketch::generate(self).0,
			_ => self.preset_parts(),
		})
	}

	pub(super) fn build_map(
		&self,
		scene: &mut SceneData,
		cube: Option<AssetId>,
		review: &mut GameBuilderReview,
	) -> Result<Vec3, String> {
		let (parts, spawn) = match self.preset.as_str() {
			"selection" => (self.objects.clone(), None),
			"sketch" => sketch::generate(self),
			_ => (self.preset_parts(), None),
		};
		let transform = TransformData {
			position: self.origin,
			rotation: [0., self.rotation_degrees.to_radians(), 0.],
			scale: [self.scale; 3],
		};
		let point = transform
			.matrix()
			.transform_point3(spawn.unwrap_or_else(|| Vec3::from_array(self.spawn)));
		let old = scene.bindings.get(MAP_BINDING).cloned();
		let root = old.clone().unwrap_or_else(EntityKey::generate);
		if uuid::Uuid::parse_str(root.as_str()).is_err() {
			return Err("The game_builder_map binding already belongs to another object".into());
		}
		let group = EntityData::new(root.clone(), "Game Builder Map", NO_MESH_PATH)
			.with_renderable(false)
			.with_transform(transform);
		let prefix = format!("gb-{}-", root.as_str());
		let previous: Vec<_> = scene
			.entities
			.iter()
			.filter(|e| e.key.as_str().starts_with(&prefix))
			.collect();
		// During preview a newly staged cube has no asset ID yet. Existing entries
		// carry the stable asset identity needed to detect a no-op.
		let cube = cube.or_else(|| {
			previous
				.iter()
				.find(|e| e.model_path == BUILDER_CUBE_PATH)
				.and_then(|e| e.asset_id.clone())
		});
		// Parts from a different layout must not inherit gameplay references
		// merely because they happened to occupy the same position in the list.
		let signature = format!(
			"{:x}",
			Sha256::digest(serde_json::to_vec(&parts).map_err(|e| e.to_string())?)
		);
		let keys = (0..parts.len())
			.map(|index| EntityKey::new(format!("{prefix}{}-{index}", &signature[..16])))
			.collect::<Result<Vec<_>, _>>()?;
		let objects: Vec<_> = parts
			.iter()
			.enumerate()
			.map(|(index, part)| part.instantiate(index, &keys, &root, cube.as_ref()))
			.collect();
		if let Some(existing) = old {
			let original = scene
				.entities
				.iter()
				.find(|e| e.key == existing)
				.ok_or("The setup map was removed")?;
			if previous.is_empty()
				|| original.has_mesh_component()
				|| original.parent.is_some()
				|| !capture::static_layout_part(original)
				|| previous.iter().any(|e| {
					!capture::static_layout_part(e)
						|| e.parent.as_ref().is_none_or(|parent| {
							*parent != existing && !parent.as_str().starts_with(&prefix)
						})
				}) {
				return Err("The map binding, gameplay components or detached parts need manual review before regenerating".into());
			}
			let generated: HashMap<_, _> =
				objects.iter().map(|object| (&object.key, object)).collect();
			if original == &group
				&& previous.len() == objects.len()
				&& previous
					.iter()
					.all(|object| generated.get(&object.key) == Some(object))
			{
				review
					.changes
					.push("Keep the existing Game Builder map".into());
				return Ok(point);
			}
			if !self.replace_map {
				return Err("A Game Builder map already exists. Skip Map or enable Replace Map to review changes".into());
			}
			if npc::has_generated_navigation(scene) && !self.includes("npc") {
				return Err("Include NPC when replacing this map to refresh its navigation".into());
			}
			let owned: HashSet<_> = previous.iter().map(|e| &e.key).collect();
			if scene.entities.iter().any(|e| {
				!owned.contains(&e.key)
					&& e.parent
						.as_ref()
						.is_some_and(|parent| parent == &root || owned.contains(parent))
			}) || scene.bindings.values().any(|key| owned.contains(key))
			{
				return Err("Detach external children and bindings from generated map parts before replacing".into());
			}
			review.warnings.push(format!(
				"Replace {} generated parts and their manual edits",
				previous.len()
			));
			scene
				.entities
				.retain(|e| !e.key.as_str().starts_with(&prefix));
			let index = scene
				.entities
				.iter()
				.position(|e| e.key == root)
				.ok_or("Map root missing")?;
			scene.entities[index] = group;
		} else {
			if scene
				.entities
				.iter()
				.any(|e| !e.is_local_player() && e.collider.is_some())
			{
				review.warnings.push(
					"Existing scene geometry will remain. Check the new layout for overlap".into(),
				);
			}
			scene.bindings.insert(MAP_BINDING.into(), root);
			scene.entities.push(group);
		}
		review.changes.push(format!(
			"Place {} {} parts at {:?} · {}° · {}×",
			objects.len(),
			self.preset,
			self.origin,
			self.rotation_degrees,
			self.scale
		));
		if self.preset == "sketch"
			&& !self.includes("npc")
			&& self.grid.iter().any(|row| row.contains(['n', 'g']))
		{
			review.warnings.push("NPC and objective markers are placement guides. Configure their behavior separately".into());
		}
		scene.entities.extend(objects);
		Ok(point)
	}

	fn preset_parts(&self) -> Vec<CapturedObject> {
		let (w, d, h) = (self.width, self.depth, self.wall_height);
		let mut parts = vec![block("Floor", [0., -0.125, 0.], [w, 0.25, d], FLOOR)];
		if self.preset == "platform" {
			return parts;
		}
		let wall = if self.preset == "courtyard" {
			h.min(1.2)
		} else {
			h
		};
		for side in [-1., 1.] {
			parts.push(block(
				"Side wall",
				[side * (w / 2. + 0.125), wall / 2., 0.],
				[0.25, wall, d],
				WALL,
			));
			parts.push(block(
				"End wall",
				[0., wall / 2., side * (d / 2. + 0.125)],
				[w + 0.5, wall, 0.25],
				WALL,
			));
		}
		match self.preset.as_str() {
			"connected" => {
				let wing = (w - 2.) / 2.;
				for side in [-1., 1.] {
					parts.push(block(
						"Connecting doorway",
						[side * (1. + wing / 2.), h / 2., 0.],
						[wing, h, 0.25],
						WALL,
					));
				}
			}
			"course" => {
				for (i, fraction) in [-0.32, -0.12, 0.12, 0.32].into_iter().enumerate() {
					let side = if i % 2 == 0 { 1. } else { -1. };
					let height = 0.3 + i as f32 * 0.2;
					parts.push(block(
						"Obstacle",
						[w * 0.26 * side, height / 2., fraction * d],
						[w * 0.31, height, d * 0.1],
						ACCENT,
					));
				}
			}
			"courtyard" => {
				for x in [-0.3, 0.3] {
					for z in [-0.3, 0.3] {
						parts.push(block(
							"Courtyard pillar",
							[x * w, h / 2., z * d],
							[0.7, h, 0.7],
							WALL,
						));
					}
				}
			}
			_ => {}
		}
		parts
	}
}

fn block(name: &str, position: [f32; 3], scale: [f32; 3], color: [f32; 4]) -> CapturedObject {
	CapturedObject {
		name: name.into(),
		model_path: BUILDER_CUBE_PATH.into(),
		asset_id: None,
		mesh_index: Some(0),
		mesh_id: None,
		parent: None,
		transform: TransformData {
			position,
			scale,
			..Default::default()
		},
		material: Some(MaterialOverrideData {
			base_color_factor: color,
			binding: None,
			saturation: None,
			source_graph: None,
			pbr: None,
		}),
		collider: Some(ColliderData::OrientedBox {
			half_extents: [0.5; 3],
			offset: [0.; 3],
			interaction: Default::default(),
		}),
		renderable: true,
		active: true,
		collision_enabled: true,
	}
}
