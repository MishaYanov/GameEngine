//! Pin one definition per identity and check overrides for each owner.

use engine_core::{
	asset_catalog::{AssetId, AssetKind, PersistentAsset},
	material::definition::MaterialBinding,
};

use super::{Closure, Path};

impl Closure<'_> {
	pub(super) fn record_material_binding(
		&mut self,
		binding: &MaterialBinding,
	) -> Result<(), String> {
		self.record_expected(&binding.asset_id, AssetKind::Material)?;
		self.materials
			.get(&binding.asset_id)
			.ok_or("Missing prepared Material definition")?
			.resolve(binding)?;
		for texture in binding.texture_dependencies() {
			self.record_material_texture(&texture)?;
		}
		Ok(())
	}

	pub(super) fn record_material(&mut self, asset: &PersistentAsset) -> Result<(), String> {
		let relative = self.key(Path::new(&asset.path))?;
		self.check_budget(&relative, asset.bytes)?;
		let (bytes, definition) = bridge::material_asset::read_definition(self.root, asset)?;
		self.record_bytes(relative, &bytes)?;
		for texture in &asset.dependencies {
			self.record_material_texture(texture)?;
		}
		self.materials.insert(asset.id.clone(), definition);
		Ok(())
	}

	fn record_material_texture(&mut self, id: &AssetId) -> Result<(), String> {
		let texture = bridge::material_asset::texture_entry(&self.catalog, id)?.clone();
		self.record_png_revision(texture, bridge::material_asset::read_texture)
	}
}
