use std::env;

fn main() {
	// Unoptimized Vulkan startup can exhaust the 1 MiB MSVC main stack.
	// Reserve additional address space only for the debug Player executable.
	if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
		&& env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
		&& env::var("PROFILE").as_deref() == Ok("debug")
	{
		println!("cargo::rustc-link-arg-bin=game=/STACK:4194304");
	}
}
