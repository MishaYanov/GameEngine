//! Loads verified project audio clips away from the native refill loop.

use std::{
	io,
	path::PathBuf,
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
		mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
	},
	thread,
};

use bridge::audio_clip::AudioClip;
use engine_core::{asset_catalog::AssetId, scene_audio::MAX_SCENE_VOICES};

use super::SceneAudioOwner;
use crate::assets::project_assets::{load_audio_clip, load_catalog};

/// One worker per native audio host. The host keeps one batch outstanding.
pub(super) struct ClipLoader {
	requests: SyncSender<ClipBatch>,
	results: Receiver<LoadedBatch>,
	stopping: Arc<AtomicBool>,
}

impl ClipLoader {
	pub(super) fn spawn() -> io::Result<Self> {
		let (requests, work) = mpsc::sync_channel::<ClipBatch>(1);
		let (delivery, results) = mpsc::sync_channel(1);
		let stopping = Arc::new(AtomicBool::new(false));
		let worker_stopping = Arc::clone(&stopping);
		// Dropping the host disconnects the channels. The detached worker exits
		// after any in-flight bounded read, without delaying host shutdown.
		thread::Builder::new()
			.name("scene-audio-assets".into())
			.spawn(move || {
				while let Ok(batch) = work.recv() {
					let Some(loaded) = batch.load(&worker_stopping) else {
						break;
					};
					if delivery.send(loaded).is_err() {
						break;
					}
				}
			})?;
		Ok(Self {
			requests,
			results,
			stopping,
		})
	}

	pub(super) fn submit(&self, batch: ClipBatch) -> Result<(), TrySendError<ClipBatch>> {
		self.requests.try_send(batch)
	}

	pub(super) fn poll(&self) -> Result<Option<LoadedBatch>, TryRecvError> {
		match self.results.try_recv() {
			Ok(batch) => Ok(Some(batch)),
			Err(TryRecvError::Empty) => Ok(None),
			Err(error) => Err(error),
		}
	}
}

impl Drop for ClipLoader {
	fn drop(&mut self) {
		self.stopping.store(true, Ordering::Relaxed);
	}
}

#[derive(Debug)]
pub(super) struct ClipBatch {
	owner: SceneAudioOwner,
	root: PathBuf,
	clips: Vec<AssetId>,
}

impl ClipBatch {
	/// Preserve first-use order for the bounded set of waiting voices.
	pub(super) fn new(owner: SceneAudioOwner, root: PathBuf, clips: Vec<AssetId>) -> Option<Self> {
		let mut unique = Vec::with_capacity(clips.len().min(MAX_SCENE_VOICES));
		for clip in clips.into_iter().take(MAX_SCENE_VOICES) {
			if !unique.contains(&clip) {
				unique.push(clip);
			}
		}
		(!unique.is_empty()).then_some(Self {
			owner,
			root,
			clips: unique,
		})
	}

	fn load(self, stopping: &AtomicBool) -> Option<LoadedBatch> {
		if stopping.load(Ordering::Relaxed) {
			return None;
		}
		let catalog = load_catalog(&self.root);
		let mut clips = Vec::with_capacity(self.clips.len());
		for id in self.clips {
			if stopping.load(Ordering::Relaxed) {
				return None;
			}
			let clip = catalog.as_ref().map_err(Clone::clone).and_then(|catalog| {
				let asset = catalog
					.by_id(&id)
					.ok_or("Audio Clip is absent from the asset catalog")?;
				load_audio_clip(&self.root, asset).map(Arc::new)
			});
			clips.push((id, clip));
		}
		Some(LoadedBatch {
			owner: self.owner,
			clips,
		})
	}
}

pub(super) struct LoadedBatch {
	pub(super) owner: SceneAudioOwner,
	pub(super) clips: Vec<(AssetId, Result<Arc<AudioClip>, String>)>,
}

#[cfg(test)]
mod tests {
	use std::{fs, path::Path, time::Duration};

	use super::*;
	use crate::assets::project_assets::prepare_audio_clip_import;

	struct TempProject(PathBuf);

	impl TempProject {
		fn new() -> Self {
			let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
				"scene-audio-worker-{}",
				AssetId::generate().as_str()
			));
			fs::create_dir(&root).unwrap();
			Self(root)
		}
	}

	impl Drop for TempProject {
		fn drop(&mut self) {
			if self.0.canonicalize().is_ok_and(|root| root == self.0) {
				let _ = fs::remove_dir_all(&self.0);
			}
		}
	}

	fn owner() -> SceneAudioOwner {
		SceneAudioOwner {
			run_id: "clip-loader-fixture".into(),
			scene_generation: 3,
		}
	}

	#[test]
	fn a_batch_is_bounded_and_preserves_first_use_order() {
		let ids: Vec<_> = (0..MAX_SCENE_VOICES + 2)
			.map(|_| AssetId::generate())
			.collect();
		let batch = ClipBatch::new(owner(), PathBuf::new(), ids.clone()).unwrap();
		assert_eq!(batch.clips, ids[..MAX_SCENE_VOICES]);
		let batch = ClipBatch::new(
			owner(),
			PathBuf::new(),
			vec![ids[1].clone(), ids[0].clone(), ids[1].clone()],
		)
		.unwrap();
		assert_eq!(batch.clips, [ids[1].clone(), ids[0].clone()]);
		assert!(ClipBatch::new(owner(), PathBuf::new(), Vec::new()).is_none());
	}

	#[test]
	fn worker_returns_verified_clips_and_failures_to_the_requesting_owner() {
		let root = TempProject::new();
		let source = Path::new(env!("CARGO_MANIFEST_DIR"))
			.join("../../projects/cinder-oath/assets/audio/blade-hit.wav")
			.canonicalize()
			.unwrap();
		let import = |destination| {
			prepare_audio_clip_import(&root.0, &source, destination)
				.unwrap()
				.publish()
				.unwrap()
				.id
		};
		let good = import("original.wav");
		let changed = import("changed.wav");
		let mut changed_wav = fs::read(&source).unwrap();
		*changed_wav.last_mut().unwrap() ^= 1;
		fs::write(root.0.join("changed.wav"), changed_wav).unwrap();
		let missing = AssetId::generate();
		let batch = ClipBatch::new(
			owner(),
			root.0.clone(),
			vec![missing.clone(), good.clone(), changed.clone(), good.clone()],
		)
		.unwrap();
		let loader = ClipLoader::spawn().unwrap();
		assert!(loader.poll().unwrap().is_none());
		loader.submit(batch).unwrap();
		let result = loader.results.recv_timeout(Duration::from_secs(5)).unwrap();
		assert_eq!(result.owner, owner());
		let [
			(missing_id, missing_result),
			(good_id, good_result),
			(changed_id, changed_result),
		] = result.clips.as_slice()
		else {
			panic!("expected one result per distinct clip");
		};
		assert_eq!(
			(missing_id, good_id, changed_id),
			(&missing, &good, &changed)
		);
		assert!(missing_result.as_ref().unwrap_err().contains("absent"));
		assert!(
			changed_result
				.as_ref()
				.unwrap_err()
				.contains("changed outside")
		);
		assert_eq!(
			good_result.as_ref().unwrap().wav_bytes(),
			fs::read(&source).unwrap()
		);
	}
}
