//! Long dictations: finished 30 s pieces are transcribed while the user still speaks, so a release waits only for the rest.

use crate::app::{transcribe_with_words, Job};
use crate::engine::{Engine, Opts};
use crate::recorder::Recorder;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

// What a piece of text depends on; text made for another recording or with other settings is never reused.
#[derive(Clone, PartialEq)]
struct Key {
    recording: u64,
    opts: Opts,
    hint: Option<String>,
}

impl Key {
    fn new(recording: u64, opts: &Opts, vocabulary: &[String]) -> Key {
        Key {
            recording,
            opts: opts.clone(),
            hint: crate::format::vocabulary_prompt(vocabulary),
        }
    }
}

/// The worker's text for the first pieces of the recording in progress.
#[derive(Default)]
pub struct Ahead {
    key: Option<Key>,
    samples: usize,
    raw: String,
}

impl Ahead {
    /// Transcribes one finished piece of a recording in progress.
    pub fn piece(
        &mut self,
        engine: &Engine,
        recording: u64,
        from: usize,
        pcm: &[f32],
        opts: &Opts,
        vocabulary: &[String],
    ) {
        let key = Key::new(recording, opts, vocabulary);
        let hint = key.hint.clone();
        self.add(key, from, pcm.len(), |before| {
            engine.transcribe_piece(before, pcm, opts, hint.as_deref())
        });
    }

    /// The whole recording's text at the release, and how many of its samples were done before it.
    pub fn finish(
        self,
        engine: &Engine,
        recording: u64,
        pcm: &[f32],
        opts: &Opts,
        vocabulary: &[String],
    ) -> (Result<String, String>, usize) {
        let done = self.done(&Key::new(recording, opts, vocabulary));
        let text = transcribe_with_words(engine, pcm, opts, vocabulary, Some(done));
        (text, done.0)
    }

    // How many samples are transcribed already, and their text as the engine gave it.
    fn done(&self, key: &Key) -> (usize, &str) {
        if self.key.as_ref() == Some(key) {
            (self.samples, &self.raw)
        } else {
            (0, "")
        }
    }

    // Adds the piece that starts at `from`; after a missing or failed piece the release transcribes from there on.
    fn add(
        &mut self,
        key: Key,
        from: usize,
        len: usize,
        transcribe: impl FnOnce(&str) -> Result<String, String>,
    ) {
        let (samples, before) = self.done(&key);
        if samples != from {
            return;
        }
        if let Ok(raw) = transcribe(before) {
            *self = Ahead {
                key: Some(key),
                samples: from + len,
                raw,
            };
        }
    }
}

/// Hands the recording's next finished piece to the worker, once there is one; `wanted` then holds its id.
pub fn send_next(recorder: &mut Recorder, wanted: &AtomicU64, worker: &Sender<Job>, opts: Opts) {
    let recording = recorder.id;
    if let Some(piece) = recorder.next_piece() {
        wanted.store(recording, Ordering::SeqCst);
        // A stopped worker shows up at the release, which reports it.
        let _ = worker.send(Job::Ahead {
            recording,
            from: piece.from,
            pcm: piece.pcm,
            opts,
        });
    }
}

/// The recording was cancelled or held no speech: queued pieces are skipped and the text so far is dropped.
pub fn forget(wanted: &AtomicU64, worker: &Sender<Job>) {
    if wanted.swap(0, Ordering::SeqCst) != 0 {
        let _ = worker.send(Job::ForgetAhead);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(recording: u64, language: &str, hint: Option<&str>) -> Key {
        Key {
            recording,
            opts: Opts {
                translate: true,
                language: language.into(),
                threads: 4,
            },
            hint: hint.map(Into::into),
        }
    }

    fn says(text: &'static str) -> impl FnOnce(&str) -> Result<String, String> {
        move |before| Ok(format!("{before}{text}"))
    }

    #[test]
    fn a_long_recording_is_handed_over_piece_by_piece() {
        let (worker, jobs) = std::sync::mpsc::channel();
        let mut recorder = crate::recorder::tests::recorded(vec![0.1; 16_000 * 65], 1, 16_000);
        let wanted = AtomicU64::new(0);
        for _ in 0..4 {
            send_next(&mut recorder, &wanted, &worker, key(0, "auto", None).opts);
        }
        assert_eq!(wanted.load(Ordering::SeqCst), recorder.id);
        let mut next = 0;
        for job in jobs.try_iter() {
            let Job::Ahead {
                recording,
                from,
                pcm,
                ..
            } = job
            else {
                panic!("only early pieces are sent");
            };
            assert_eq!((recording, from), (recorder.id, next));
            next += pcm.len();
        }
        assert!(next > crate::engine::WINDOW && 16_000 * 65 - next <= crate::engine::WINDOW);
    }

    #[test]
    fn a_cancel_drops_early_text_once_and_only_when_there_was_some() {
        let (worker, jobs) = std::sync::mpsc::channel();
        let wanted = AtomicU64::new(0);
        forget(&wanted, &worker);
        assert!(jobs.try_recv().is_err());
        wanted.store(7, Ordering::SeqCst);
        forget(&wanted, &worker);
        assert_eq!(wanted.load(Ordering::SeqCst), 0);
        assert!(matches!(jobs.try_recv(), Ok(Job::ForgetAhead)));
        forget(&wanted, &worker);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn pieces_add_up_in_order() {
        let mut ahead = Ahead::default();
        let k = key(1, "auto", None);
        assert_eq!(ahead.done(&k), (0, ""));
        ahead.add(k.clone(), 0, 100, says("one"));
        ahead.add(k.clone(), 100, 80, says(" two"));
        assert_eq!(ahead.done(&k), (180, "one two"));
    }

    #[test]
    fn a_failed_piece_and_everything_after_it_is_left_for_the_release() {
        let mut ahead = Ahead::default();
        let k = key(1, "auto", None);
        ahead.add(k.clone(), 0, 100, says("one"));
        ahead.add(k.clone(), 100, 80, |_| Err("no".into()));
        ahead.add(k.clone(), 180, 90, says(" three"));
        assert_eq!(ahead.done(&k), (100, "one"));
    }

    #[test]
    fn text_from_another_recording_or_other_settings_is_never_reused() {
        let mut ahead = Ahead::default();
        ahead.add(key(1, "auto", Some("Kubernetes")), 0, 100, says("one"));
        for other in [
            key(2, "auto", Some("Kubernetes")),
            key(1, "en", Some("Kubernetes")),
            key(1, "auto", None),
        ] {
            assert_eq!(ahead.done(&other), (0, ""));
            // A later piece of a changed recording cannot start in the middle either.
            ahead.add(other, 100, 80, says("two"));
        }
        assert_eq!(
            ahead.done(&key(1, "auto", Some("Kubernetes"))),
            (100, "one")
        );
        ahead.add(key(2, "auto", None), 0, 50, says("new"));
        assert_eq!(ahead.done(&key(2, "auto", None)), (50, "new"));
    }
}
