use local_stt::ahead::Ahead;
use local_stt::engine::{piece_len, Engine, Opts, WINDOW};
use std::path::PathBuf;

// The abort flag is process-wide, so the tests that raise it must not overlap.
#[cfg(target_os = "macos")]
static ABORT_FLAG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn model() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var("LOCAL_STT_TEST_MODEL").ok()?);
    p.exists().then_some(p)
}

// Walks RIFF chunks to "data"; headers from `say` are not a fixed 44 bytes.
fn wav_data_to_f32(bytes: &[u8]) -> Vec<f32> {
    assert!(
        bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE",
        "not a RIFF/WAVE file"
    );
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body = pos + 8;
        if id == b"data" {
            // Streamed WAVs may carry a placeholder size larger than the file.
            let end = body.saturating_add(size).min(bytes.len());
            return bytes[body..end]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
                .collect();
        }
        // Chunks are padded to an even length.
        pos = body.saturating_add(size).saturating_add(size & 1);
    }
    panic!("no data chunk in WAV");
}

#[cfg(target_os = "macos")]
fn speak_to_pcm(text: &str, voice: Option<&str>) -> Vec<f32> {
    // Tests run in parallel and may speak the same sentence, so every file gets its own number.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let wav = std::env::temp_dir().join(format!("lstt-{}-{n}.wav", std::process::id()));
    let mut cmd = std::process::Command::new("say");
    if let Some(v) = voice {
        cmd.args(["-v", v]);
    }
    let status = cmd
        .arg("-o")
        .arg(&wav)
        .args(["--data-format=LEI16@16000", text])
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&wav).unwrap();
    let _ = std::fs::remove_file(&wav);
    wav_data_to_f32(&bytes)
}

// Headless CI voices sometimes render silence; that is an OS limitation, not an engine bug.
#[cfg(target_os = "macos")]
fn usable(pcm: &[f32]) -> bool {
    let ok = !local_stt::audio::is_silent(pcm, local_stt::audio::SILENCE_RMS);
    if !ok {
        eprintln!(
            "skip: the OS voice produced silence ({} samples)",
            pcm.len()
        );
    }
    ok
}

#[test]
fn wav_parser_skips_extra_chunks() {
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF\0\0\0\0WAVE");
    w.extend_from_slice(b"fmt \x10\0\0\0");
    w.extend_from_slice(&[0u8; 16]);
    w.extend_from_slice(b"FLLR\x03\0\0\0abc\0");
    w.extend_from_slice(b"data\x04\0\0\0");
    w.extend_from_slice(&[0x00, 0x40, 0x00, 0xC0]);
    assert_eq!(wav_data_to_f32(&w), vec![0.5, -0.5]);
}

#[test]
#[cfg(target_os = "macos")]
fn english_passes_through() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let pcm = speak_to_pcm(
        "Please check the September billing numbers before the meeting tomorrow.",
        None,
    );
    if !usable(&pcm) {
        return;
    }
    let out = e
        .transcribe(
            &pcm,
            &Opts {
                translate: true,
                language: "auto".into(),
                threads: 4,
            },
        )
        .unwrap();
    assert!(
        out.to_lowercase().contains("september billing numbers"),
        "transcript {out:?} from {} samples (rms {})",
        pcm.len(),
        local_stt::audio::rms(&pcm)
    );
}

#[test]
#[cfg(target_os = "macos")]
fn hindi_is_translated() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    // CI runners may not ship the Hindi voice; skip rather than fail on a missing OS asset.
    let voices = std::process::Command::new("say")
        .args(["-v", "?"])
        .output()
        .map(|o| o.stdout)
        .unwrap_or_default();
    if !String::from_utf8_lossy(&voices).contains("Lekha") {
        eprintln!("skip: Hindi voice Lekha not installed");
        return;
    }
    let e = Engine::load(&m).unwrap();
    let pcm = speak_to_pcm(
        "\u{0906}\u{091c} \u{092e}\u{094c}\u{0938}\u{092e} \u{092c}\u{0939}\u{0941}\u{0924} \u{0905}\u{091a}\u{094d}\u{091b}\u{093e} \u{0939}\u{0948}",
        Some("Lekha"),
    );
    if !usable(&pcm) {
        return;
    }
    let out = e
        .transcribe(
            &pcm,
            &Opts {
                translate: true,
                language: "auto".into(),
                threads: 4,
            },
        )
        .unwrap();
    assert!(out.to_lowercase().contains("weather"), "{out}");
}

// The sample that ships with whisper.cpp, so this runs on Windows too.
fn jfk() -> Vec<f32> {
    wav_data_to_f32(&std::fs::read("vendor/whisper.cpp/samples/jfk.wav").unwrap())
}

#[test]
fn detecting_the_language_does_not_encode_the_audio_twice() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let pcm = jfk();
    let run = |language: &str| {
        let opts = Opts {
            translate: true,
            language: language.into(),
            threads: 4,
        };
        let before = e.encoder_runs();
        let text = e.transcribe(&pcm, &opts).unwrap();
        (text, e.encoder_runs() - before)
    };
    let (fixed, fixed_runs) = run("en");
    let (detected, detected_runs) = run("auto");
    assert!(fixed.to_lowercase().contains("your country"), "{fixed:?}");
    assert_eq!(detected, fixed);
    assert_eq!((fixed_runs, detected_runs), (1, 1));
}

#[test]
fn pieces_transcribed_early_give_the_same_text() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    // 7 x 11 s with short pauses: three pieces, so two are done before the release.
    let mut pcm = Vec::new();
    for _ in 0..7 {
        pcm.extend(jfk());
        pcm.extend([0.0; 8_000]);
    }
    let opts = Opts {
        translate: true,
        language: "auto".into(),
        threads: 4,
    };
    for words in [vec![], vec!["Kubernetes".to_string()]] {
        let whole = Ahead::default().finish(&e, 1, &pcm, &opts, &words).0;
        let mut ahead = Ahead::default();
        let mut from = 0;
        while pcm.len() - from > WINDOW {
            let len = piece_len(&pcm[from..]);
            ahead.piece(&e, 1, from, &pcm[from..from + len], &opts, &words);
            from += len;
        }
        let runs = e.encoder_runs();
        let (text, done) = ahead.finish(&e, 1, &pcm, &opts, &words);
        assert!(whole.as_ref().unwrap().contains("your country"));
        assert_eq!(text, whole);
        assert!(done == from && from > WINDOW, "{done} of {from}");
        assert_eq!(
            e.encoder_runs() - runs,
            1,
            "the release waits for one piece"
        );
    }
}

#[test]
fn missing_model_is_an_error_not_a_panic() {
    assert!(Engine::load(std::path::Path::new("/nonexistent/model.bin")).is_err());
}

#[test]
fn empty_audio_returns_empty_text() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let out = e
        .transcribe(
            &[],
            &Opts {
                translate: true,
                language: "auto".into(),
                threads: 2,
            },
        )
        .unwrap();
    assert_eq!(out, "");
}

#[test]
fn interior_nul_in_language_is_an_error() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let r = e.transcribe(
        &[0.0; 16000],
        &Opts {
            translate: false,
            language: "e\0n".into(),
            threads: 2,
        },
    );
    assert!(r.is_err());
}

#[test]
#[cfg(target_os = "macos")]
fn aborted_preview_stops_but_final_still_runs() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let pcm = speak_to_pcm(
        "Please check the September billing numbers before the meeting tomorrow.",
        None,
    );
    if !usable(&pcm) {
        return;
    }
    let opts = Opts {
        translate: true,
        language: "auto".into(),
        threads: 4,
    };
    let _flag = ABORT_FLAG.lock().unwrap_or_else(|e| e.into_inner());
    local_stt::engine::abort_previews(true);
    let preview = e.transcribe_preview(&pcm, &opts);
    let final_pass = e.transcribe(&pcm, &opts);
    local_stt::engine::abort_previews(false);
    assert_eq!(preview, Err("preview stopped".to_string()));
    assert!(final_pass.unwrap().to_lowercase().contains("september"));
}

#[test]
#[cfg(target_os = "macos")]
fn a_spelling_hint_keeps_the_transcript_intact() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let pcm = speak_to_pcm(
        "Please check the September billing numbers before the meeting tomorrow.",
        None,
    );
    if !usable(&pcm) {
        return;
    }
    let opts = Opts {
        translate: true,
        language: "auto".into(),
        threads: 4,
    };
    let out = e
        .transcribe_hinted(&pcm, &opts, "Kubernetes, Priyanka Patel, Zorblax")
        .unwrap();
    assert!(
        out.to_lowercase().contains("september billing numbers"),
        "hinted transcript {out:?}"
    );
    // The hint must not leak into a clip that does not mention it.
    assert!(!out.to_lowercase().contains("zorblax"), "{out:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn a_hinted_preview_stops_like_any_other_preview() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let pcm = speak_to_pcm(
        "Please check the September billing numbers before the meeting tomorrow.",
        None,
    );
    if !usable(&pcm) {
        return;
    }
    let opts = Opts {
        translate: true,
        language: "auto".into(),
        threads: 4,
    };
    let _flag = ABORT_FLAG.lock().unwrap_or_else(|e| e.into_inner());
    local_stt::engine::abort_previews(true);
    let preview = e.transcribe_preview_hinted(&pcm, &opts, "Kubernetes");
    local_stt::engine::abort_previews(false);
    assert_eq!(preview, Err("preview stopped".to_string()));
    let live = e
        .transcribe_preview_hinted(&pcm, &opts, "Kubernetes")
        .unwrap();
    assert!(live.to_lowercase().contains("september"), "{live:?}");
}

// Quiet room noise from a fixed seed, so the clip is the same on every run.
#[cfg(target_os = "macos")]
fn room_noise(secs: f32, seed: &mut u32) -> Vec<f32> {
    (0..(secs * 16_000.0) as usize)
        .map(|_| {
            *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((*seed >> 16) as f32 / 65_536.0 - 0.5) * 0.004
        })
        .collect()
}

#[test]
#[cfg(target_os = "macos")]
fn speech_across_the_30_second_window_edge_is_kept() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let first = speak_to_pcm(
        "The red barn stands beside the river at the edge of the old village.",
        None,
    );
    let second = speak_to_pcm(
        "Please send the signed contract to the finance team before the end of the month, and bring your passport and the printed boarding pass to the airport desk.",
        None,
    );
    if !usable(&first) || !usable(&second) {
        return;
    }
    let opts = Opts {
        translate: false,
        language: "auto".into(),
        threads: 4,
    };
    let mut seed = 7;
    // The second sentence starts at 24 s and runs past the 30 s window; it was cut to "Pass to the airport desk".
    for starts_at in [24.0f32, 27.0, 29.0] {
        let mut pcm = first.clone();
        pcm.extend(room_noise(
            starts_at - first.len() as f32 / 16_000.0,
            &mut seed,
        ));
        pcm.extend(&second);
        assert!(pcm.len() > 30 * 16_000);
        let out = e.transcribe(&pcm, &opts).unwrap().to_lowercase();
        for word in ["contract", "finance", "passport", "boarding", "airport"] {
            assert!(
                out.contains(word),
                "{word} missing at {starts_at}s: {out:?}"
            );
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn a_long_pause_inside_a_long_clip_loses_nothing() {
    let Some(m) = model() else {
        eprintln!("skip: LOCAL_STT_TEST_MODEL not set");
        return;
    };
    let e = Engine::load(&m).unwrap();
    let first = speak_to_pcm(
        "The red barn stands beside the river at the edge of the old village.",
        None,
    );
    let second = speak_to_pcm(
        "Please send the signed contract to the finance team before the end of the month.",
        None,
    );
    if !usable(&first) || !usable(&second) {
        return;
    }
    let mut seed = 11;
    let mut pcm = first;
    pcm.extend(room_noise(38.0, &mut seed));
    pcm.extend(&second);
    let opts = Opts {
        translate: true,
        language: "auto".into(),
        threads: 4,
    };
    let out = e.transcribe(&pcm, &opts).unwrap().to_lowercase();
    assert!(out.contains("barn"), "{out:?}");
    assert!(
        out.contains("contract") && out.contains("finance"),
        "{out:?}"
    );
}
