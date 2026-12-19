fn main() {
	let _logging =
		engine_logger::init_application("compiler").expect("failed to initialize compiler logger");
	let args: Vec<String> = std::env::args().skip(1).collect();
	if args
		.first()
		.is_some_and(|operation| operation == "--run-export")
	{
		let result = match args.as_slice() {
			[_, directory] => run_export(directory, false),
			[_, directory, flag] if flag == "--fresh-profile" => run_export(directory, true),
			_ => Err(
				"Usage: compiler --run-export <completed-package-folder> [--fresh-profile]".into(),
			),
		};
		if let Err(error) = result {
			eprintln!("{error}");
			drop(_logging);
			std::process::exit(1);
		}
		return;
	}
	if let [operation, directory] = args.as_slice()
		&& operation == "--verify-export"
	{
		match compiler::verify_exported_project(std::path::Path::new(directory)) {
			Ok(()) => println!("Export verified at {directory}"),
			Err(error) => {
				eprintln!("{error}");
				drop(_logging);
				std::process::exit(1);
			}
		}
		return;
	}
	if let Some(report) = authoring_review(&args) {
		match report {
			Ok(report) => println!("{report}"),
			Err(error) => {
				eprintln!("{error}");
				drop(_logging);
				std::process::exit(1);
			}
		}
		return;
	}
	let stage = args.first().is_some_and(|argument| argument == "--stage");
	let export = args.first().is_some_and(|argument| argument == "--export");
	if !matches!(args.as_slice(), [name, _] if !name.starts_with("--"))
		&& !((stage || export) && args.len() == 3)
	{
		eprintln!(
			"Usage: compiler <project-name> <destination-folder>\n       compiler --stage <project.json> <destination-folder>\n       compiler --export <project.json> <destination-folder>\n       compiler --verify-export <completed-package-folder>\n       compiler --run-export <completed-package-folder> [--fresh-profile]\n       compiler --diff-scene|--diff-prefab <before.json> <after.json>\n       compiler --check-scene-conflicts|--check-prefab-conflicts <base.json> <left.json> <right.json>\n       compiler --merge-scene|--merge-prefab <base.json> <left.json> <right.json>\n       compiler --retarget-animation <source.glb> <target.glb> <mapping.json> <new-output.glb>"
		);
		std::process::exit(2);
	}
	engine_logger::info!(target: "compiler", "Project build/install started");
	let result = if stage {
		stage_manifest(std::path::Path::new(&args[1]), &args[2])
	} else if export {
		compiler::install_project_from_manifest(std::path::Path::new(&args[1]), &args[2])
	} else {
		compiler::install_project(&args[0], &args[1])
	};
	match result {
		Ok(path) => {
			engine_logger::info!(target: "compiler", "Project build/install completed");
			let operation = if stage { "staged" } else { "installed" };
			println!("Project {operation} at {}", path.display());
		}
		Err(error) => {
			engine_logger::error!(target: "compiler", "Project build/install failed: operation=install_project");
			eprintln!("{error}");
			drop(_logging); // process::exit does not run the logging guard.
			std::process::exit(1);
		}
	}
}

fn authoring_review(args: &[String]) -> Option<Result<String, String>> {
	use compiler::authoring_diff::{DocumentKind, compare, conflicts, merge};
	use std::path::Path;
	let (operation, paths) = args.split_first()?;
	if let ("--retarget-animation", [source, target, mapping, output]) = (operation.as_str(), paths)
	{
		return Some(
			compiler::retarget_animation(
				Path::new(source),
				Path::new(target),
				Path::new(mapping),
				Path::new(output),
			)
			.map(|()| format!("Retargeted animation written to {output}")),
		);
	}
	let kind = match operation.as_str() {
		"--diff-scene" | "--check-scene-conflicts" | "--merge-scene" => DocumentKind::Scene,
		"--diff-prefab" | "--check-prefab-conflicts" | "--merge-prefab" => DocumentKind::Prefab,
		_ => return None,
	};
	match (operation.as_str(), paths) {
		("--diff-scene" | "--diff-prefab", [before, after]) => Some(
			compare(kind, Path::new(before), Path::new(after)).map(|report| format!("{report:#}")),
		),
		("--check-scene-conflicts" | "--check-prefab-conflicts", [base, left, right]) => Some(
			conflicts(kind, Path::new(base), Path::new(left), Path::new(right))
				.map(|report| format!("{report:#}")),
		),
		("--merge-scene" | "--merge-prefab", [base, left, right]) => Some(merge(
			kind,
			Path::new(base),
			Path::new(left),
			Path::new(right),
		)),
		_ => None,
	}
}

fn stage_manifest(
	manifest: &std::path::Path,
	destination: &str,
) -> Result<std::path::PathBuf, String> {
	let project = engine_core::project::ProjectData::load(manifest)?;
	let assets = manifest
		.parent()
		.ok_or("Project manifest has no parent folder")?
		.join("assets");
	let prepared = compiler::prepare_project(&project, &assets)?;
	let staged = compiler::stage_prepared_project(&prepared, destination)?;
	Ok(staged.path().to_path_buf())
}

fn run_export(directory: &str, fresh_profile: bool) -> Result<(), String> {
	let mut command = compiler::export_launch_command(std::path::Path::new(directory))?;
	let profile = fresh_profile
		.then(|| compiler::isolated_playtest_profile(&mut command))
		.transpose()?;
	let result = command
		.status()
		.map_err(|error| format!("Could not launch exported game: {error}"));
	if let Some(profile) = profile {
		profile
			.close()
			.map_err(|error| format!("Could not clean isolated playtest profile: {error}"))?;
	}
	let status = result?;
	if !status.success() {
		return Err(format!("Exported game exited with {status}"));
	}
	Ok(())
}
