//! Preserve sparse variant edits while sharing the isolated Prop draft workflow.

use super::*;
use runtime::linked_prefab::{VariantRecovery, VariantRecoveryDestination, VariantRecoveryTarget};
use runtime::{
	assets::project_assets::{prepare_new_prefab_variant, variant_fingerprint},
	linked_prefab::{PrefabVariant, PrefabVariantOverride, PrefabVariantStructure},
};

#[derive(Clone)]
pub(super) struct VariantBase {
	pub(super) path: String,
	pub(super) fingerprint: String,
	pub(super) inherited: Arc<PrefabData>,
}

#[derive(Serialize)]
pub struct PrefabVariantDraftDto {
	base_asset_id: AssetId,
	base_path: String,
	base_fingerprint: String,
	overrides: Vec<PrefabVariantOverride>,
	structure: PrefabVariantStructure,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub(super) recovery: Option<VariantRecovery>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	removed_children: Vec<RemovedVariantChild>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	removed_components: Vec<RemovedVariantComponent>,
}

#[derive(Serialize)]
struct RemovedVariantChild {
	key: EntityKey,
	name: String,
	parent: Option<EntityKey>,
}

#[derive(Serialize)]
struct RemovedVariantComponent {
	source_entity: EntityKey,
	component_id: ComponentId,
	kind: &'static str,
}

impl Capture {
	pub(super) fn require_standalone(&self) -> Result<(), String> {
		if self.variant.is_some() {
			return Err("Edit this variant through its property overrides".into());
		}
		Ok(())
	}

	pub(super) fn variant_document(&self) -> Result<PrefabVariant, String> {
		if self.variant.is_none() {
			return Err("Only a prefab variant can store inherited overrides".into());
		}
		PrefabVariant::from_json(self.history.document())
	}

	pub(super) fn resolved_prefab(&self) -> Result<PrefabData, String> {
		if let Some(base) = &self.variant {
			self.variant_document()?.apply(&base.inherited)
		} else {
			PrefabData::from_json(self.history.document())
		}
	}

	pub(super) fn resolved_document(&self) -> Result<Arc<str>, String> {
		if self.variant.is_some() {
			Ok(self.resolved_prefab()?.to_json()?.into())
		} else {
			Ok(Arc::clone(self.history.document()))
		}
	}

	pub(super) fn display_document(&self) -> Result<(Arc<str>, Option<VariantRecovery>), String> {
		if let Some(base) = &self.variant {
			let (prefab, recovery) = self.variant_document()?.review_recovery(&base.inherited)?;
			Ok((prefab.to_json()?.into(), recovery))
		} else {
			Ok((Arc::clone(self.history.document()), None))
		}
	}

	pub(super) fn variant_dto(
		&self,
		recovery: Option<VariantRecovery>,
	) -> Result<Option<PrefabVariantDraftDto>, String> {
		let Some(base) = &self.variant else {
			return Ok(None);
		};
		let document = self.variant_document()?;
		let removed_children = base
			.inherited
			.entities
			.iter()
			.filter(|entity| document.structure.removed_entities.contains(&entity.key))
			.map(|entity| RemovedVariantChild {
				key: entity.key.clone(),
				name: entity.name.clone(),
				parent: entity.parent.clone(),
			})
			.collect();
		let removed_components = document
			.structure
			.components
			.iter()
			.filter(|item| item.value.is_none())
			.filter_map(|item| {
				let entity = base
					.inherited
					.entities
					.iter()
					.find(|e| e.key == item.source_entity)?;
				let record = entity
					.component_records()
					.into_iter()
					.find(|c| c.id == item.component_id)?;
				Some(RemovedVariantComponent {
					source_entity: item.source_entity.clone(),
					component_id: item.component_id.clone(),
					kind: record
						.type_id()
						.strip_prefix("engine.")
						.unwrap_or(record.type_id()),
				})
			})
			.collect();
		Ok(Some(PrefabVariantDraftDto {
			base_asset_id: document.base_asset_id,
			base_path: base.path.clone(),
			base_fingerprint: base.fingerprint.clone(),
			overrides: document.overrides,
			structure: document.structure,
			recovery,
			removed_children,
			removed_components,
		}))
	}
}

impl EditorWorkspace {
	pub(super) fn repair_variant_conflict(
		&self,
		draft: &mut Capture,
		revision: u64,
		target: &VariantRecoveryTarget,
		replacement: Option<&VariantRecoveryDestination>,
	) -> Result<(), String> {
		let mut variant = draft.variant_document()?;
		let base = draft.variant.as_ref().ok_or("Missing variant base")?;
		variant.resolve_conflict(&base.inherited, target, replacement)?;
		let (resolved, remaining) = variant.review_recovery(&base.inherited)?;
		if remaining.is_none() {
			resolved.validate_linked_player_components()?;
			self.validate_prefab_audio_clips(&resolved)?;
		}
		draft.history.apply(revision, variant.to_json()?.into())
	}

	pub(super) fn check_variant_capture(
		&self,
		draft: &Capture,
	) -> Result<runtime::assets::project_assets::ResolvedPrefabSource, String> {
		let current = runtime::assets::project_assets::load_prefab_source_for_authoring(
			&self.asset_root,
			&draft.path,
		)?;
		if current.source_id.as_ref() != Some(&draft.source_id)
			|| current.path != draft.path
			|| current.fingerprint != draft.fingerprint
		{
			return Err("The variant or its base changed after opening this draft. Reopen it to review the changes.".into());
		}
		Ok(current)
	}

	pub(super) fn change_variant_structure(
		&self,
		draft: &mut Capture,
		revision: u64,
		edit: impl FnOnce(&mut PrefabVariant, &PrefabData) -> Result<(), String>,
	) -> Result<(), String> {
		let mut variant = draft.variant_document()?;
		let base = draft.variant.as_ref().ok_or("Missing variant base")?;
		edit(&mut variant, &base.inherited)?;
		self.accept_variant_edit(draft, revision, variant)
	}

	pub(super) fn accept_variant_edit(
		&self,
		draft: &mut Capture,
		revision: u64,
		variant: PrefabVariant,
	) -> Result<(), String> {
		let base = draft.variant.as_ref().ok_or("Missing variant base")?;
		let resolved = variant.apply(&base.inherited)?;
		resolved.validate_linked_player_components()?;
		self.validate_prefab_audio_clips(&resolved)?;
		draft.history.apply(revision, variant.to_json()?.into())
	}

	pub fn create_prefab_variant(
		&mut self,
		base_asset_id: AssetId,
		expected_base_fingerprint: &str,
		destination: &str,
		revision: u64,
	) -> Result<PrefabSourceSaveDto, String> {
		self.prefab_edit_context(revision)?;
		self.scene_output(destination, None)?;
		if self.prefab_source_drafts.captures.len() >= 4 {
			return Err("Close a Prop source draft before creating another".into());
		}
		let catalog = runtime::assets::project_assets::load_catalog(&self.asset_root)?;
		let base_asset = catalog
			.by_id(&base_asset_id)
			.filter(|asset| asset.kind == AssetKind::Prefab)
			.ok_or("Choose a registered prefab as the base")?;
		let base = load_prefab_source(&self.asset_root, &base_asset.path)?;
		if base.source_id.as_ref() != Some(&base_asset_id)
			|| (base.file_fingerprint != expected_base_fingerprint
				&& base.fingerprint != expected_base_fingerprint)
		{
			return Err("The selected base changed. Refresh Assets and select it again.".into());
		}
		let variant = PrefabVariant::new(base_asset_id);
		let prepared = prepare_new_prefab_variant(&self.asset_root, destination, &variant)?;
		if self.prefab_source(&base.path)?.fingerprint != base.fingerprint {
			return Err("The base changed while preparing the variant. Review it again.".into());
		}
		let snapshot = self.backend.snapshot().map_err(|error| error.to_string())?;
		let asset = prepared.asset();
		let id = AssetId::generate().as_str().to_owned();
		let saved: Arc<str> = variant.to_json()?.into();
		let capture = Capture {
			source_id: asset.id.clone(),
			path: asset.path.clone(),
			fingerprint: variant_fingerprint(&asset.fingerprint, &base.fingerprint),
			file_fingerprint: asset.fingerprint.clone(),
			variant: Some(VariantBase {
				path: base.path,
				fingerprint: base.fingerprint,
				inherited: Arc::new(base.prefab),
			}),
			revision,
			generation: self.generation,
			saved: Arc::clone(&saved),
			history: DraftHistory::new(saved),
		};
		let draft = self.source_dto(id.clone(), &capture)?;
		prepared.publish()?;
		self.prefab_source_drafts.captures.insert(id, capture);
		Ok(PrefabSourceSaveDto { draft, snapshot })
	}
}
