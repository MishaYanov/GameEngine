use std::{
	env,
	path::{Path, PathBuf},
	process::Command,
};

fn main() {
	println!("cargo:rerun-if-changed=shaders/triangle.vert");
	println!("cargo:rerun-if-changed=shaders/triangle.frag");
	println!("cargo:rerun-if-changed=shaders/normal-map.glsl");
	println!("cargo:rerun-if-changed=shaders/surface-coverage.glsl");
	println!("cargo:rerun-if-changed=shaders/surface-displacement.glsl");
	println!("cargo:rerun-if-changed=shaders/reflection.glsl");
	println!("cargo:rerun-if-changed=shaders/material-effect.glsl");
	println!("cargo:rerun-if-changed=shaders/wet-surface.glsl");
	println!("cargo:rerun-if-changed=shaders/local-shadow.glsl");
	println!("cargo:rerun-if-changed=shaders/local-shadow-uniform.glsl");
	println!("cargo:rerun-if-changed=shaders/water-surface.glsl");
	println!("cargo:rerun-if-changed=shaders/metallic-roughness.glsl");
	println!("cargo:rerun-if-changed=shaders/exposure-curve.glsl");
	println!("cargo:rerun-if-changed=shaders/atmosphere-medium.glsl");
	println!("cargo:rerun-if-changed=shaders/atmosphere-view.glsl");
	println!("cargo:rerun-if-changed=shaders/probe-grid.glsl");

	compile_shader("shaders/triangle.vert", "triangle.vert.spv", &[]);

	compile_shader("shaders/triangle.frag", "triangle.frag.spv", &[]);
	compile_shader(
		"shaders/triangle.frag",
		"pbr.frag.spv",
		&["-DPHYSICALLY_BASED"],
	);
	compile_shader(
		"shaders/triangle.frag",
		"water.frag.spv",
		&["-DFLOWING_WATER"],
	);
	for shader in [
		"skinned.vert",
		"shadow.frag",
		"water.vert",
		"editor-grid.vert",
		"editor-grid.frag",
		"editor-lines.vert",
		"editor-lines.frag",
		"sky.vert",
		"sky.frag",
		"sky_panorama.frag",
		"exposure-meter.comp",
		"exposure-present.vert",
		"exposure-present.frag",
		"atmosphere-integrate.comp",
		"atmosphere-resolve.frag",
	] {
		println!("cargo:rerun-if-changed=shaders/{shader}");
		compile_shader(&format!("shaders/{shader}"), &format!("{shader}.spv"), &[]);
	}
	println!("cargo:rerun-if-changed=shaders/editor-vertex-marker.glsl");
	for mesh in ["triangle", "skinned"] {
		compile_shader(
			&format!("shaders/{mesh}.vert"),
			&format!("{mesh}-shadow.vert.spv"),
			&["-DDIRECTIONAL_SHADOW"],
		);
		compile_shader(
			&format!("shaders/{mesh}.vert"),
			&format!("{mesh}-markers.vert.spv"),
			&["-DEDITOR_VERTEX_MARKERS"],
		);
	}
}

fn compile_shader(source: &str, output_name: &str, options: &[&str]) {
	let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is not set"));

	let output = out_dir.join(output_name);

	let glslc = find_glslc();

	let status = Command::new(&glslc)
		.args(options)
		.arg(source)
		.arg("-o")
		.arg(&output)
		.status()
		.unwrap_or_else(|error| panic!("failed to execute glslc at {:?}: {}", glslc, error));

	if !status.success() {
		panic!("failed to compile shader: {}", source);
	}
}

fn find_glslc() -> PathBuf {
	if let Ok(vulkan_sdk) = env::var("VULKAN_SDK") {
		let executable = if cfg!(windows) {
			Path::new(&vulkan_sdk).join("Bin").join("glslc.exe")
		} else {
			Path::new(&vulkan_sdk).join("bin").join("glslc")
		};

		if executable.exists() {
			return executable;
		}
	}

	if cfg!(windows) {
		PathBuf::from("glslc.exe")
	} else {
		PathBuf::from("glslc")
	}
}
