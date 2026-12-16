//! Small editable characters and trail markers made of the editor's unit cube.
use runtime::{
	asset_catalog::AssetId,
	editor::game_builder::BUILDER_CUBE_PATH,
	scene_data::{EntityData, MaterialOverrideData, TransformData},
	EntityKey, SceneData,
};
type V = [f32; 3];
const PINE: V = [0.055, 0.14, 0.135];
const WOOD: V = [0.24, 0.10, 0.045];
const IRON: V = [0.048, 0.068, 0.085];
const BRASS: V = [0.91, 0.46, 0.055];
const CLOTH: V = [0.71, 0.095, 0.027];
const IVORY: V = [0.98, 0.78, 0.49];

struct Cast<'a> {
	scene: &'a mut SceneData,
	mesh: AssetId,
	serial: u32,
}

impl Cast<'_> {
	fn part(
		&mut self,
		parent: Option<&EntityKey>,
		name: &str,
		position: V,
		scale: V,
		color: V,
	) -> Result<EntityKey, String> {
		self.serial += 1;
		// Character models look down their local negative Z axis.
		let position = if parent.is_some() {
			[position[0], position[1], -position[2]]
		} else {
			position
		};
		let key = EntityKey::new(format!("crossroads-{}", self.serial))?;
		self.scene.entities.push(
			EntityData::new(key.clone(), name, BUILDER_CUBE_PATH)
				.with_asset_id(Some(self.mesh.clone()))
				.with_mesh_index(Some(0))
				.with_transform(TransformData {
					position,
					scale,
					..Default::default()
				})
				.with_parent(parent.cloned())
				.with_material(Some(MaterialOverrideData {
					base_color_factor: [color[0], color[1], color[2], 1.],
					binding: None,
					saturation: None,
					source_graph: None,
					pbr: None,
				})),
		);
		Ok(key)
	}

	fn actor(&mut self, role: &str, name: &str, position: V) -> Result<EntityKey, String> {
		let key = EntityKey::new(format!("crossroads-{role}"))?;
		self.scene.entities.push(
			EntityData::new(key.clone(), name, runtime::components::NO_MESH_PATH)
				.with_renderable(false)
				.with_transform(TransformData {
					position,
					rotation: [0., std::f32::consts::PI, 0.],
					..Default::default()
				}),
		);
		self.scene.bindings.insert(role.into(), key.clone());
		Ok(key)
	}

	fn villager(
		&mut self,
		role: &str,
		name: &str,
		position: V,
		coat: V,
		scarf: V,
	) -> Result<(), String> {
		let key = self.actor(role, name, position)?;
		let p = Some(&key);
		self.part(p, "Wool coat", [0., -0.085, 0.], [0.48, 0.72, 0.32], coat)?;
		self.part(p, "Belt", [0., -0.19, 0.], [0.51, 0.11, 0.35], WOOD)?;
		self.part(p, "Buckle", [0., -0.19, 0.18], [0.12, 0.085, 0.04], BRASS)?;
		self.part(
			p,
			"Face",
			[0., 0.48, 0.02],
			[0.36, 0.4, 0.32],
			[0.69, 0.36, 0.19],
		)?;
		self.part(p, "Hair", [0., 0.43, -0.115], [0.4, 0.52, 0.135], WOOD)?;
		self.part(p, "Hat brim", [0., 0.65, 0.], [0.55, 0.075, 0.49], coat)?;
		self.part(p, "Hat", [0., 0.755, 0.], [0.38, 0.155, 0.35], coat)?;
		self.part(p, "Scarf", [0., 0.285, 0.], [0.48, 0.135, 0.415], scarf)?;
		self.part(
			p,
			"Scarf tail",
			[0.137, 0.055, 0.19],
			[0.13, 0.38, 0.05],
			scarf,
		)?;
		for s in [-1., 1.] {
			self.part(
				p,
				"Eye",
				[s * 0.086, 0.51, 0.185],
				[0.039, 0.052, 0.02],
				IRON,
			)?;
			self.part(p, "Sleeve", [s * 0.315, 0., 0.], [0.14, 0.5, 0.24], coat)?;
			self.part(p, "Glove", [s * 0.315, -0.3, 0.], [0.15, 0.16, 0.22], WOOD)?;
			self.part(
				p,
				"Boot",
				[s * 0.138, -0.72, 0.02],
				[0.18, 0.56, 0.28],
				IRON,
			)?;
		}
		Ok(())
	}

	fn deer(&mut self) -> Result<(), String> {
		let key = self.actor("deer", "Forest deer", [3., 0.75, -17.])?;
		let p = Some(&key);
		let fur = [0.45, 0.17, 0.065];
		self.part(p, "Body", [0.; 3], [0.41, 0.45, 1.04], fur)?;
		self.part(p, "Neck", [0., 0.31, 0.416], [0.23, 0.53, 0.27], fur)?;
		self.part(p, "Head", [0., 0.61, 0.54], [0.25, 0.285, 0.37], fur)?;
		self.part(p, "Muzzle", [0., 0.544, 0.765], [0.2, 0.14, 0.1], IRON)?;
		self.part(p, "Tail", [0., 0.12, -0.535], [0.15, 0.21, 0.09], IVORY)?;
		for s in [-1., 1.] {
			self.part(p, "Ear", [s * 0.15, 0.76, 0.48], [0.09, 0.21, 0.09], fur)?;
			self.part(p, "Eye", [s * 0.126, 0.64, 0.63], [0.02, 0.04, 0.045], IRON)?;
			for z in [-0.35, 0.35] {
				self.part(p, "Leg", [s * 0.135, -0.46, z], [0.08, 0.57, 0.08], WOOD)?;
			}
		}
		Ok(())
	}
}

pub(super) fn populate(scene: &mut SceneData, mesh: AssetId) -> Result<(), String> {
	let mut c = Cast {
		scene,
		mesh,
		serial: 0,
	};
	c.villager(
		"keeper",
		"Mira, village keeper",
		[1.4, 1., -1.5],
		PINE,
		CLOTH,
	)?;
	c.villager(
		"ranger",
		"West cottage ranger",
		[-10., 1.1, -8.],
		[0.19, 0.27, 0.081],
		BRASS,
	)?;
	c.deer()?;
	for (role, name, pos, size, color) in [
		(
			"timber",
			"Split timber",
			[-1.25, 0.5, -7.],
			[0.88, 0.35, 0.44],
			[0.75, 0.32, 0.068],
		),
		(
			"oil",
			"Lamp oil",
			[1.25, 0.5, -14.],
			[0.34, 0.59, 0.34],
			BRASS,
		),
		(
			"herbs",
			"Wild herbs",
			[2., 0.5, -10.],
			[0.33, 0.51, 0.32],
			[0.19, 0.74, 0.27],
		),
		(
			"beacon",
			"Signal lantern",
			[0., 1.6, -21.],
			[0.74, 0.84, 0.74],
			IRON,
		),
		(
			"camp",
			"Trail camp",
			[-2., 0.6, -1.],
			[0.45, 0.44, 0.45],
			CLOTH,
		),
	] {
		let key = c.part(None, name, pos, size, color)?;
		c.scene.bindings.insert(role.into(), key);
		let [x, y, z] = pos;
		let height = y - size[1] * 0.5;
		c.part(
			None,
			"Plinth",
			[x, height * 0.5, z],
			[0.59, height, 0.59],
			WOOD,
		)?;
		c.part(
			None,
			"Rim",
			[x, height - 0.04, z],
			[0.81, 0.085, 0.81],
			IRON,
		)?;
	}
	for side in [-1., 1.] {
		for z in [-0.48, 0.48] {
			c.part(
				None,
				"Beacon post",
				[side * 0.48, 1.13, z - 21.],
				[0.12, 2.26, 0.12],
				WOOD,
			)?;
		}
		for z in [-5., -12., -19.] {
			c.part(
				None,
				"Trail marker",
				[side * 2.42, 0.51, z],
				[0.14, 1.02, 0.14],
				WOOD,
			)?;
			c.part(
				None,
				"Gold band",
				[side * 2.42, 0.94, z],
				[0.155, 0.113, 0.155],
				BRASS,
			)?;
			c.part(
				None,
				"Trail flag",
				[side * 2.55, 0.75, z],
				[0.39, 0.22, 0.07],
				CLOTH,
			)?;
		}
	}
	c.part(
		None,
		"Beacon cap",
		[0., 2.24, -21.],
		[1.34, 0.16, 1.34],
		IRON,
	)?;
	c.part(
		None,
		"Signal pennant",
		[0., 2.88, -21.],
		[0.09, 1.2, 0.09],
		WOOD,
	)?;
	c.part(
		None,
		"Signal flag",
		[0.61, 3.15, -21.],
		[1.2, 0.54, 0.09],
		CLOTH,
	)?;
	Ok(())
}
