//! Background work for summaries: downloading a model, and summarizing a note with it.

use super::SummaryModelId;
use crate::app::{lock, shared_of};
use crate::{diag, paths};
use serde_json::json;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

// What the engine's generate returns when the abort flag stopped it.
const LLM_STOPPED: &str = "stopped";
const STOPPED_MESSAGE: &str = "Summary stopped.";

// The abort flag is cleared under the slot's lock, so a stop can never hit the summary after the one it meant.
pub(crate) fn claim_slot(
    slot: &Mutex<Option<String>>,
    note_id: &str,
    reset_abort: &dyn Fn(),
) -> bool {
    let mut busy = lock(slot);
    if busy.is_some() {
        return false;
    }
    reset_abort();
    *busy = Some(note_id.to_string());
    true
}

/// Stops the summary running now, if any; true when one was running.
pub fn stop(slot: &Mutex<Option<String>>, abort: &dyn Fn()) -> bool {
    let busy = lock(slot);
    if busy.is_some() {
        abort();
    }
    busy.is_some()
}

// A stop is a quiet end with its own message; any other failure keeps the engine's words.
fn end_error(result: Result<(), String>) -> Option<String> {
    result.err().map(|e| {
        if e == LLM_STOPPED {
            STOPPED_MESSAGE.into()
        } else {
            e
        }
    })
}

// Hashing and loading a model take seconds, so a pending stop is honoured between the steps.
fn stop_if(aborted: bool) -> Result<(), String> {
    if aborted {
        Err(LLM_STOPPED.into())
    } else {
        Ok(())
    }
}

pub fn start_download(app: AppHandle, id: SummaryModelId) -> Result<(), String> {
    let s = shared_of(&app);
    {
        let mut busy = lock(&s.summary_downloading);
        if busy.is_some() {
            return Err("Another summary model is downloading. Try again when it finishes.".into());
        }
        *busy = Some(id);
    }
    std::thread::spawn(move || {
        let info = super::info(id);
        let dest = super::path(&paths::models_dir(), id);
        let total = info.size_bytes;
        let last = std::cell::Cell::new(Instant::now() - Duration::from_secs(1));
        let emitter = app.clone();
        let progress = move |done: u64| {
            if last.get().elapsed() >= Duration::from_millis(200) {
                last.set(Instant::now());
                let _ = emitter.emit(
                    "summary-model-progress",
                    json!({ "id": id, "downloaded": done, "total": total }),
                );
            }
        };
        diag::log(&format!("summary model {} download started", info.label));
        let result = crate::download::download(&super::url(id), info.sha256, &dest, &progress);
        let s = shared_of(&app);
        *lock(&s.summary_downloading) = None;
        diag::log(&match &result {
            Ok(()) => format!("summary model {} downloaded and verified", info.label),
            Err(e) => format!("summary model {} download failed: {e}", info.label),
        });
        if result.is_ok() {
            s.update_config(|c| {
                c.summary_model = Some(id);
                c.summaries = true;
            });
        }
        let _ = app.emit(
            "summary-model-done",
            json!({ "id": id, "ok": result.is_ok(), "error": result.err() }),
        );
    });
    Ok(())
}

pub fn start_summarize(app: AppHandle, note_id: String) -> Result<(), String> {
    let s = shared_of(&app);
    let cfg = s.config();
    if !cfg.summaries {
        return Err("Summaries are off. Turn them on in the Model tab.".into());
    }
    let fits = super::evaluate(&s.hardware, &paths::models_dir());
    let Some(model) = super::pick(&fits, cfg.summary_model) else {
        return Err("Download a summary model in the Model tab first.".into());
    };
    let note =
        crate::notes::get(&note_id).map_err(|_| "This note could not be read.".to_string())?;
    if note.status != crate::notes::Status::Done {
        return Err("Stop the note before summarizing it.".into());
    }
    if !claim_slot(&s.summarizing, &note_id, &|| {
        crate::engine::abort_llm(false)
    }) {
        return Err("Another note is being summarized. Try again when it finishes.".into());
    }
    std::thread::spawn(move || {
        let started = Instant::now();
        let result = summarize(&app, &note, model, cfg.user_name.as_deref());
        let s = shared_of(&app);
        *lock(&s.summarizing) = None;
        // Sizes and timings only; the summary's words never reach the log.
        diag::log(&match &result {
            Ok(_) => format!(
                "note summarized with {} in {:.0} s",
                super::info(model).label,
                started.elapsed().as_secs_f64()
            ),
            Err(e) if e == LLM_STOPPED => "note summary stopped".to_string(),
            Err(e) => format!("note summary failed: {e}"),
        });
        let _ = app.emit(
            "note-summary",
            json!({ "id": note.id, "ok": result.is_ok(), "error": end_error(result) }),
        );
    });
    Ok(())
}

// Re-checks the pinned checksum once per run, so a damaged or swapped file is never parsed.
pub(crate) fn verify_once(model: SummaryModelId, path: &std::path::Path) -> Result<(), String> {
    static VERIFIED: std::sync::Mutex<Vec<SummaryModelId>> = std::sync::Mutex::new(Vec::new());
    let mut done = lock(&VERIFIED);
    if done.contains(&model) {
        return Ok(());
    }
    let sum =
        crate::download::sha256_file(path).map_err(|e| format!("cannot read the model: {e}"))?;
    if sum != super::info(model).sha256 {
        return Err(format!(
            "{} does not match its checksum. Delete it in the Model tab and download it again.",
            super::info(model).label
        ));
    }
    done.push(model);
    Ok(())
}

fn summarize(
    app: &AppHandle,
    note: &crate::notes::Note,
    model: SummaryModelId,
    user_name: Option<&str>,
) -> Result<(), String> {
    let path = super::path(&paths::models_dir(), model);
    stop_if(crate::engine::llm_abort_requested())?;
    verify_once(model, &path)?;
    stop_if(crate::engine::llm_abort_requested())?;
    let llm = crate::engine::Llm::load(&path)
        .ok_or_else(|| format!("{} could not be loaded.", super::info(model).label))?;
    stop_if(crate::engine::llm_abort_requested())?;
    // The model runs on the GPU; more CPU threads only spin and heat the computer.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(4) as u32);
    let mut generate = |prompt: &str, root: &str, max: u32| {
        llm.generate(
            prompt,
            super::write::GRAMMAR,
            root,
            super::write::N_CTX,
            max,
            threads,
        )
    };
    let id = note.id.clone();
    let emitter = app.clone();
    let mut progress = |done: usize, total: usize| {
        let _ = emitter.emit(
            "note-summary-progress",
            json!({ "id": id, "done": done, "total": total }),
        );
    };
    let made_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let summary = super::write::summarize(
        note,
        user_name,
        model,
        made_ms,
        &mut generate,
        &mut progress,
    )?;
    crate::notes::set_summary(&note.id, summary)
        .map_err(|e| format!("The summary could not be saved: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_stop_is_a_quiet_end_with_its_own_message() {
        assert_eq!(end_error(Ok(())), None);
        assert_eq!(
            end_error(Err("stopped".into())).as_deref(),
            Some("Summary stopped.")
        );
        assert_eq!(
            end_error(Err("the reply is too long".into())).as_deref(),
            Some("the reply is too long")
        );
    }

    #[test]
    fn a_pending_stop_ends_a_step_as_the_quiet_stopped_result() {
        assert_eq!(stop_if(false), Ok(()));
        assert_eq!(
            end_error(stop_if(true)).as_deref(),
            Some("Summary stopped.")
        );
    }

    #[test]
    fn the_engine_reports_a_pending_stop() {
        crate::engine::abort_llm(true);
        let raised = crate::engine::llm_abort_requested();
        crate::engine::abort_llm(false);
        assert!(raised && !crate::engine::llm_abort_requested());
    }

    #[test]
    fn a_new_summary_clears_a_stale_stop_and_only_one_runs_at_a_time() {
        let slot = Mutex::new(None);
        let resets = Cell::new(0);
        let reset = || resets.set(resets.get() + 1);
        assert!(claim_slot(&slot, "a", &reset));
        assert_eq!(resets.get(), 1);
        assert!(!claim_slot(&slot, "b", &reset), "one at a time");
        assert_eq!(
            resets.get(),
            1,
            "a refused start must not clear the running one's stop"
        );
        assert_eq!(lock(&slot).as_deref(), Some("a"));
    }

    #[test]
    fn stop_aborts_only_while_a_summary_runs() {
        let slot = Mutex::new(None);
        let aborts = Cell::new(0);
        let abort = || aborts.set(aborts.get() + 1);
        assert!(!stop(&slot, &abort));
        assert_eq!(
            aborts.get(),
            0,
            "nothing running, so nothing is left pre-aborted"
        );
        *lock(&slot) = Some("a".to_string());
        assert!(stop(&slot, &abort));
        assert_eq!(aborts.get(), 1);
    }
}
