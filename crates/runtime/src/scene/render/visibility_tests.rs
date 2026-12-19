use std::sync::Arc;

use bridge::visibility_asset::OpaqueMeshPart;
use engine_core::{
	Bounds3, EntityKey,
	asset_catalog::{AssetId, MeshSubassetId},
	visibility::{LodMesh, MeshLodChain, MeshLodVariant},
};
use renderer::vulkan::{
	Vertex, VulkanDevice, VulkanInstance, VulkanMaterial, VulkanMaterialLayout, VulkanMesh,
	VulkanTexture,
};

use super::*;
use crate::{
	Transform,
	assets::{Model, model::ModelPart},
	model_instance::ModelInstance,
	scene::mesh_visibility::MeshVisibilityAssets,
};

#[test]
fn undo_restores_authored_entity_without_stale_visibility_assets() {
	let mut scene = Scene::default();
	let model = Arc::new(Model::new(Vec::new()));
	let id = scene.spawn(ModelInstance::new(model, Transform::default()));
	let index = scene.id_indices[&id];
	scene.entries[index].visibility_assets =
		Some(MeshVisibilityAssets::for_test(Vec::new(), Vec::new()));
	let snapshot = scene.snapshot(id).unwrap();
	assert!(snapshot.entry.visibility_assets.is_none());
	assert!(scene.remove(id).is_some());
	scene.prepared_mesh_visibility = Some(VisibilitySettings::default());
	scene.restore(&snapshot).unwrap();
	assert!(scene.prepared_mesh_visibility.is_none());
	assert!(
		scene.entries[scene.id_indices[&id]]
			.visibility_assets
			.is_none()
	);
}

#[test]
#[ignore = "requires headless Vulkan mesh uploads"]
fn occlusion_and_lod_route_camera_draws_and_keep_original_casters() {
	let instance = VulkanInstance::new().unwrap();
	let device = VulkanDevice::new(instance.raw()).unwrap();
	let layout = Arc::new(VulkanMaterialLayout::new(device.raw()).unwrap());
	let white = Arc::new(
		VulkanTexture::from_rgba8(instance.raw(), &device, layout, 1, 1, &[255; 4]).unwrap(),
	);
	let material = VulkanMaterial::new(white, true, [1.0; 4]);
	let make_model = |positions: [[f32; 3]; 3], indices: &[u32]| {
		let vertices = positions.map(|position| Vertex::new(position, [0.0; 2]));
		let mesh = VulkanMesh::new(instance.raw(), &device, &vertices, indices).unwrap();
		Arc::new(Model::with_bounds(
			vec![ModelPart::new(Arc::new(mesh), material.clone())],
			Bounds3::from_points(positions).unwrap(),
		))
	};
	let wall_positions = [[-0.85, -0.89, 0.2], [0.87, -0.9, 0.2], [0.0, 0.85, 0.2]];
	let objects = [
		[-0.016, -0.014, 0.0],
		[0.017, -0.014, 0.0],
		[0.0, 0.02, 0.0],
	];
	let wall = make_model(wall_positions, &[0, 1, 2]);
	let full = make_model(objects, &[0, 1, 2, 0, 1, 2]);
	let simplified = make_model(objects, &[0, 1, 2]);
	let wall_asset = LodMesh {
		model: AssetId::generate(),
		mesh: MeshSubassetId::generate(),
	};
	let object_asset = LodMesh {
		model: AssetId::generate(),
		mesh: MeshSubassetId::generate(),
	};
	let wall_cpu = MeshVisibilityAssets::for_test(
		Vec::new(),
		vec![OpaqueMeshPart {
			positions: Box::new(wall_positions),
			indices: Box::new([0, 1, 2]),
			double_sided: true,
		}],
	);
	let object_cpu =
		MeshVisibilityAssets::for_test(vec![Some(Arc::clone(&simplified))], Vec::new());
	let mut scene = Scene::default();
	for (name, model, asset, position, prepared) in [
		("wall", &wall, &wall_asset, [0.0; 3], &wall_cpu),
		("hidden", &full, &object_asset, [0.1, 0.0, 0.6], &object_cpu),
		(
			"visible",
			&full,
			&object_asset,
			[0.65, 0.45, 0.6],
			&object_cpu,
		),
	] {
		let key = EntityKey::new(name).unwrap();
		let transform = Transform {
			position,
			..Default::default()
		};
		let id = scene
			.spawn_keyed_model(
				key,
				name,
				format!("{name}.glb"),
				ModelInstance::new(Arc::clone(model), transform),
			)
			.unwrap();
		let entry = &mut scene.entries[scene.id_indices[&id]];
		entry.asset_id = Some(asset.model.clone());
		entry.mesh_id = Some(asset.mesh.clone());
		entry.visibility_assets = Some(Arc::clone(prepared));
	}
	let visibility = RenderVisibility {
		excluded_meshes: None,
		camera: Some(Frustum::from_view_projection(Mat4::IDENTITY).unwrap()),
		directional_shadows: [Some(Frustum::from_view_projection(Mat4::IDENTITY).unwrap()), None],
		local_shadows: std::array::from_fn(|index| {
			(index == 0).then(|| Frustum::from_view_projection(Mat4::IDENTITY).unwrap())
		}),
	};
	let camera = CameraUniform::from_view_projection(Mat4::IDENTITY);
	let settings = VisibilitySettings {
		occluders: vec![wall_asset],
		mesh_lods: vec![MeshLodChain {
			base: object_asset,
			variants: vec![MeshLodVariant {
				source: LodMesh {
					model: AssetId::generate(),
					mesh: MeshSubassetId::generate(),
				},
				below_height_px: 48.0,
			}],
		}],
	};
	let scene_pass = |visibility: &RenderVisibility,
	                  state: &mut WorldViewDetailState,
	                  settings: &VisibilitySettings,
	                  selection: &[EntityKey]| {
		scene
			.try_render_world_view_with_detail(
				visibility,
				&[],
				std::iter::empty(),
				[0.0; 3],
				&[],
				(
					state,
					WorldViewDetailSettings {
						settings,
						camera: &camera,
						physical: [1280, 720],
						scene_revision: 1,
						protected_selection: selection,
					},
				),
			)
			.unwrap()
	};
	let (legacy, legacy_stats) = scene_pass(
		&visibility,
		&mut WorldViewDetailState::new(false, false),
		&settings,
		&[],
	);
	assert_eq!(
		(
			legacy.len(),
			legacy_stats.draw_calls,
			legacy_stats.triangles
		),
		(3, 3, 5)
	);
	assert_eq!(legacy_stats.occlusion_cells, 0);
	let mut active = WorldViewDetailState::new(true, true);
	let (optimized, stats) = scene_pass(&visibility, &mut active, &settings, &[]);
	assert_eq!(
		(
			stats.occluded_entities,
			stats.lod_entities,
			stats.draw_calls,
			stats.triangles
		),
		(1, 1, 2, 2)
	);
	assert_eq!(
		optimized.len(),
		4,
		"Both originals survive as separate submissions to light views"
	);
	assert!(std::ptr::eq(optimized[1].mesh(), full.parts()[0].mesh()));
	assert!(std::ptr::eq(
		optimized[2].mesh(),
		simplified.parts()[0].mesh()
	));
	assert!(std::ptr::eq(optimized[3].mesh(), full.parts()[0].mesh()));
	let near_only = RenderVisibility {
		excluded_meshes: None,
		camera: Some(Frustum::from_view_projection(Mat4::IDENTITY).unwrap()),
		directional_shadows: [
			Some(Frustum::from_view_projection(Mat4::from_translation(glam::Vec3::X * 100.0)).unwrap()),
			Some(Frustum::from_view_projection(Mat4::IDENTITY).unwrap()),
		],
		local_shadows: std::array::from_fn(|_| None),
	};
	let (near_casters, _) = scene_pass(&near_only, &mut active, &settings, &[]);
	assert_eq!(near_casters.len(), 4, "near light volume retains original shadow-only geometry");
	assert!(std::ptr::eq(near_casters[1].mesh(), full.parts()[0].mesh()));
	assert!(std::ptr::eq(near_casters[3].mesh(), full.parts()[0].mesh()));
	let (selected, stats) = scene_pass(
		&visibility,
		&mut active,
		&settings,
		&[EntityKey::new("hidden").unwrap()],
	);
	assert_eq!(
		(
			stats.occluded_entities,
			stats.full_detail_entities,
			stats.draw_calls
		),
		(0, 2, 3)
	);
	assert!(std::ptr::eq(selected[1].mesh(), full.parts()[0].mesh()));
	let excluded = RenderVisibility {
		excluded_meshes: Some(Arc::new(
			[EntityKey::new("wall").unwrap()].into_iter().collect(),
		)),
		..visibility
	};
	let (_, stats) = scene_pass(&excluded, &mut active, &settings, &[]);
	assert_eq!(
		(
			stats.occluded_entities,
			stats.occlusion_cells,
			stats.draw_calls
		),
		(0, 0, 2),
		"An excluded source cannot prove anything even when the frame retains the same revision"
	);
	let replacement = VisibilitySettings {
		occluders: vec![LodMesh {
			model: AssetId::generate(),
			mesh: MeshSubassetId::generate(),
		}],
		..settings
	};
	let unfiltered = RenderVisibility {
		excluded_meshes: None,
		..excluded
	};
	let (_, stats) = scene_pass(&unfiltered, &mut active, &replacement, &[]);
	assert_eq!(
		(
			stats.occluded_entities,
			stats.occlusion_cells,
			stats.draw_calls
		),
		(0, 0, 3)
	);
}
