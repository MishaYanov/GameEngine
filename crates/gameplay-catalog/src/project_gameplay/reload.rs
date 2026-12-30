//! An Editor Play run owns its own worker and code slot, shared across scene changes.
//! Only the simulation thread adopts compiled code, for an entire fixed-step batch.
use crate::project_scripts::GameplaySources;
use engine_core::{
	BackendError, Engine,
	editor::EditorSession,
	simulation_session::{GameplayContext, SimulationAction, TickOutcome},
};
use engine_script_runtime::GameplayModule;
use std::{
	path::{Path, PathBuf},
	sync::{Arc, Mutex, Weak},
	thread,
	time::Duration,
};

const POLL: Duration = Duration::from_millis(300);

#[derive(Clone)]
pub(super) struct Live(Arc<Mutex<State>>);

impl Live {
	pub(super) fn new(root: &Path) -> Result<Self, String> {
		let initial = GameplaySources::read(root)?;
		let active = GameplayModule::load(&initial.compile()?)?;
		Ok(Self(Arc::new(Mutex::new(State {
			initial: Some((root.to_owned(), initial)),
			active,
			pending: Pending::Idle,
			trial: None,
			count: 0,
			sample: None,
			committed: None,
		}))))
	}

	// Only called by the Editor's ordinary Play loop. Project validation,
	// recording and replay must never start the worker.
	fn begin(&self) {
		let Ok(mut state) = self.0.lock() else { return };
		if let Some((root, baseline)) = state.initial.take() {
			let owner = Arc::downgrade(&self.0);
			if let Err(error) = thread::Builder::new()
				.name("gameplay-reload".into())
				.spawn(move || watch(owner, root, baseline))
			{
				state.pending = Pending::Failed(error.to_string());
			}
		}
		if matches!(state.pending, Pending::Ready(_))
			&& let Pending::Ready(candidate) = std::mem::replace(&mut state.pending, Pending::Idle)
		{
			state.trial = Some(Trial {
				candidate,
				started: false,
			});
		}
	}

	pub(super) fn invoke(
		&self,
		context: Option<&GameplayContext<'_>>,
		run: impl Fn(
			&GameplayModule,
			Option<&GameplayContext<'_>>,
		) -> Result<Vec<SimulationAction>, String>,
	) -> Result<Vec<SimulationAction>, String> {
		let mut state = self
			.0
			.lock()
			.map_err(|_| "Gameplay reload state is unavailable")?;
		let active = state.active.clone();
		let Some(trial) = state.trial.as_mut().filter(|_| context.is_some()) else {
			drop(state);
			return run(&active, context);
		};
		let first = !std::mem::replace(&mut trial.started, true);
		let candidate = trial.candidate.clone();
		drop(state);
		if !first {
			return run(&candidate, context);
		}
		// Validate the new entry hook against this scene without reapplying
		// entry effects to the running world. Admit updates only on success.
		match run(&candidate, None).and_then(|_| run(&candidate, context)) {
			Ok(actions) => Ok(actions),
			Err(error) => {
				self.finish(Some(error));
				run(&active, context)
			}
		}
	}

	pub(super) fn sample(&self, used: u64, limit: u64, ray: Option<super::TargetRay>) {
		if let Ok(mut state) = self.0.lock() {
			state.sample = Some(([used, limit], ray));
		}
	}
	fn finish(&self, error: Option<String>) {
		let Ok(mut state) = self.0.lock() else { return };
		if let Some(sample) = state.sample.take()
			&& error.is_none()
		{
			state.committed = Some(sample);
		}
		let Some(trial) = state.trial.take() else {
			return;
		};
		// A newer edit can arrive during this frame. Never overwrite its status.
		let current = matches!(state.pending, Pending::Idle);
		if let Some(error) = error {
			if current {
				state.pending = Pending::Failed(error);
			}
		} else if trial.started {
			state.active = trial.candidate;
			state.count = state.count.saturating_add(1);
		} else if current {
			// Fractional frame or pause. Wait for a real fixed step.
			state.pending = Pending::Ready(trial.candidate);
		}
	}
}

pub fn script_budget(session: &EditorSession) -> Option<[u64; 2]> {
	session
		.play_module_tools::<Live>()?
		.0
		.lock()
		.ok()?
		.committed
		.as_ref()
		.map(|s| s.0)
}

pub fn target_ray(session: &EditorSession) -> Option<super::TargetRay> {
	let live = session.play_module_tools::<Live>()?;
	live.0.lock().ok()?.committed.as_ref()?.1.clone()
}

pub fn finish_step(session: &EditorSession, error: Option<String>) {
	if let Some(live) = session.play_module_tools::<Live>() {
		live.finish(error);
	}
}

type Sample = ([u64; 2], Option<super::TargetRay>);

struct State {
	sample: Option<Sample>,
	committed: Option<Sample>,
	initial: Option<(PathBuf, GameplaySources)>,
	active: GameplayModule,
	pending: Pending,
	trial: Option<Trial>,
	count: u32,
}

struct Trial {
	candidate: GameplayModule,
	started: bool,
}

enum Pending {
	Idle,
	Compiling,
	Ready(GameplayModule),
	Failed(String),
}

/// Read the current run's compilation diagnostics without triggering any file I/O.
pub fn reload_status(session: &EditorSession) -> (&'static str, u32, Option<String>) {
	let Some(live) = session.play_module_tools::<Live>() else {
		return ("idle", 0, None);
	};
	let Ok(state) = live.0.lock() else {
		return (
			"error",
			0,
			Some("Gameplay reload state is unavailable".into()),
		);
	};
	let status = match &state.pending {
		Pending::Failed(error) => return ("error", state.count, Some(error.clone())),
		Pending::Compiling | Pending::Ready(_) => "compiling",
		Pending::Idle if state.count > 0 => "applied",
		Pending::Idle => "idle",
	};
	(status, state.count, None)
}

/// Tick ordinary Editor Play. Portable recording and replay use Engine::tick directly.
pub fn tick_editor(engine: &mut Engine, elapsed: f64) -> Result<TickOutcome, BackendError> {
	let Some(live) = engine.session().play_module_tools::<Live>().cloned() else {
		return engine.tick(elapsed);
	};
	if engine.pending_play_scene().is_some() {
		return engine.tick(elapsed);
	}
	live.begin();
	let result = engine.tick(elapsed);
	// Commit code only after engine validation accepts the full action batch.
	live.finish(result.as_ref().err().map(ToString::to_string));
	result
}

fn watch(owner: Weak<Mutex<State>>, root: PathBuf, initial: GameplaySources) {
	let publish = |pending| {
		if let Some(state) = owner.upgrade()
			&& let Ok(mut state) = state.lock()
		{
			state.pending = pending;
		}
	};
	let mut previous = Some(Ok(initial));
	loop {
		thread::sleep(POLL);
		if owner.strong_count() == 0 {
			return;
		}
		let next = GameplaySources::read(&root);
		if Some(&next) == previous.as_ref() {
			continue;
		}
		// Debounce editor saves, including atomic renames and multi-file updates.
		publish(Pending::Compiling);
		thread::sleep(POLL);
		if owner.strong_count() == 0 {
			return;
		}
		let stable = GameplaySources::read(&root);
		if next != stable {
			previous = None;
			continue;
		}
		let result = match &stable {
			Ok(snapshot) => snapshot
				.compile()
				.and_then(|bytes| GameplayModule::load(&bytes)),
			Err(error) => Err(error.clone()),
		};
		if owner.strong_count() == 0 {
			return;
		}
		if GameplaySources::read(&root) != stable {
			previous = None;
			continue;
		}
		previous = Some(stable);
		publish(match result {
			Ok(module) => Pending::Ready(module),
			Err(error) => Pending::Failed(error),
		});
	}
}
