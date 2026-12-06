//! Shared residency accounting and typed admission failure.

use std::{collections::HashSet, fmt, sync::Arc};

use engine_core::{
	animation::AnimationBank, project::WorldResidencyLimits, scene_catalog::SceneId,
};
use serde::Serialize;

use crate::assets::AssetManager;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ResidencyUsage {
	pub resident_cells: usize,
	pub retained_cpu_bytes: usize,
	pub live_gpu_bytes: usize,
}

impl ResidencyUsage {
	pub fn measure(
		assets: &AssetManager,
		resident_cells: usize,
		animations: Option<&AnimationBank>,
	) -> Self {
		Self::measure_with_transition(
			assets,
			resident_cells,
			animations
				.into_iter()
				.flat_map(AnimationBank::source_assets),
			None,
		)
	}

	pub(crate) fn measure_with_transition<'a>(
		assets: &'a AssetManager,
		resident_cells: usize,
		live: impl Iterator<Item = &'a Arc<engine_core::animation::AnimationAsset>>,
		candidate: Option<&'a AnimationBank>,
	) -> Self {
		let mut sources = HashSet::new();
		let source_bytes = live
			.chain(candidate.into_iter().flat_map(AnimationBank::source_assets))
			.chain(assets.retained_animation_sources())
			.filter(|asset| sources.insert(Arc::as_ptr(asset)))
			.map(|asset| asset.retained_bytes())
			.fold(0usize, usize::saturating_add);
		Self {
			resident_cells,
			retained_cpu_bytes: assets.retained_source_bytes().saturating_add(source_bytes),
			live_gpu_bytes: assets.gpu_logical_bytes(),
		}
	}

	pub(super) fn blocking_next_cell(
		self,
		limits: WorldResidencyLimits,
	) -> Option<ResidencyBudget> {
		let cells = self.resident_cells.saturating_add(1);
		let max = limits.resident_cells();
		if cells > max {
			return Some(ResidencyBudget {
				kind: ResidencyBudgetKind::Cells,
				required: cells,
				limit: max,
			});
		}
		self.exceeds_memory(limits)
	}

	pub(crate) fn exceeds_memory(self, limits: WorldResidencyLimits) -> Option<ResidencyBudget> {
		[
			(
				ResidencyBudgetKind::CpuBytes,
				self.retained_cpu_bytes,
				limits.max_retained_cpu_bytes,
			),
			(
				ResidencyBudgetKind::GpuBytes,
				self.live_gpu_bytes,
				limits.max_live_gpu_bytes,
			),
		]
		.into_iter()
		.find_map(|(kind, required, limit)| {
			let limit = limit.filter(|limit| required > *limit)?;
			Some(ResidencyBudget {
				kind,
				required,
				limit,
			})
		})
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResidencyBudgetKind {
	Cells,
	CpuBytes,
	GpuBytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ResidencyBudget {
	pub kind: ResidencyBudgetKind,
	pub required: usize,
	pub limit: usize,
}

impl fmt::Display for ResidencyBudget {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		let unit = match self.kind {
			ResidencyBudgetKind::Cells => "resident cells",
			ResidencyBudgetKind::CpuBytes => "retained CPU source bytes",
			ResidencyBudgetKind::GpuBytes => "live logical GPU bytes",
		};
		write!(
			formatter,
			"requires {} {unit}, with a limit of {}",
			self.required, self.limit
		)
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegionBudgetBlock {
	pub scene_id: SceneId,
	pub budget: ResidencyBudget,
}

#[derive(Debug)]
pub enum RegionApplyError {
	Budget(ResidencyBudget),
	Preparation(String),
}

impl From<String> for RegionApplyError {
	fn from(error: String) -> Self {
		Self::Preparation(error)
	}
}

impl From<&str> for RegionApplyError {
	fn from(error: &str) -> Self {
		Self::Preparation(error.into())
	}
}

impl fmt::Display for RegionApplyError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Budget(budget) => write!(formatter, "World streaming budget {budget}"),
			Self::Preparation(error) => formatter.write_str(error),
		}
	}
}

impl std::error::Error for RegionApplyError {}
