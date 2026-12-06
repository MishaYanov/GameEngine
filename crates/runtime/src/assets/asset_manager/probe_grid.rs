//! Retain the validated CPU receipt for the probe grid used by this viewport.

use engine_core::{
	asset_catalog::{AssetId, AssetKind},
	probe_grid::ProbeGrid,
};
use renderer::{WindowRenderer, vulkan::ProbeGridInput};
use sha2::{Digest, Sha256};

use super::AssetManager;

pub(super) struct LoadedProbeGrid {
	id: AssetId,
	digest: [u8; 32],
	grid: ProbeGrid,
}

impl AssetManager {
	pub(crate) fn configure_probe_grid(
		&mut self,
		renderer: &mut WindowRenderer,
		id: Option<&AssetId>,
	) -> Result<(), String> {
		let Some(id) = id else {
			return renderer.set_probe_grid(None);
		};
		if self.probe_grid.as_ref().is_none_or(|grid| &grid.id != id) {
			let (bytes, grid) = read_scene_probe_grid(&self.root, id)?;
			self.probe_grid = Some(LoadedProbeGrid {
				id: id.clone(),
				digest: Sha256::digest(bytes).into(),
				grid,
			});
		}
		let grid = self
			.probe_grid
			.as_ref()
			.expect("validated selected probe grid");
		let layout = grid.grid.layout();
		let origin = layout.bounds().min();
		let dimensions = layout.dimensions().map(u32::from);
		let spacing = layout.spacing();
		renderer.set_probe_grid(Some((
			grid.digest,
			ProbeGridInput {
				origin,
				spacing,
				dimensions,
				irradiance: grid.grid.irradiance(),
			},
		)))
	}
}

pub fn read_scene_probe_grid(
	root: &std::path::Path,
	id: &AssetId,
) -> Result<(Vec<u8>, ProbeGrid), String> {
	let catalog = crate::assets::project_assets::load_catalog(root)?;
	let asset = catalog
		.by_id(id)
		.filter(|asset| asset.kind == AssetKind::ProbeGrid)
		.ok_or("Scene lighting requires a catalogued Probe Grid")?;
	bridge::probe_bake_scene::read(root, asset)
}
