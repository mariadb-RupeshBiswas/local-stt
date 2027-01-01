//! Times dictation on this machine: each model at several thread counts, and how fast a preview stops.
//! Usage: LOCAL_STT_BENCH_MODELS="<model.bin>;<model.bin>" cargo run --release --example bench
use local_stt::engine::{abort_previews, Engine, Opts};
use std::time::{Duration, Instant};

const SAMPLE: &str = "vendor/whisper.cpp/samples/jfk.wav";
const RUNS: usize = 3;

// jfk.wav is 16 kHz mono 16-bit; a LIST chunk sits before "data", so walk the chunks.
fn sample_pcm() -> Vec<f32> {
    let bytes = std::fs::read(SAMPLE).expect("jfk.wav missing; clone with submodules");
    let mut pos = 12;
    while &bytes[pos..pos + 4] != b"data" {
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        pos += 8 + size + (size & 1);
    }
    let mut pcm = Vec::new();
    for pair in bytes[pos + 8..].chunks_exact(2) {
        pcm.push(i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0);
    }
    pcm
}

fn median_ms(engine: &Engine, pcm: &[f32], threads: u32, language: &str) -> (u128, usize, String) {
    let opts = Opts {
        translate: false,
        language: language.into(),
        threads,
    };
    let chars = engine
        .transcribe(pcm, &opts)
        .expect("warm-up run failed")
        .chars()
        .count();
    let mut times = Vec::new();
    let cpu_before = local_stt::power::cpu_time();
    let started = Instant::now();
    for _ in 0..RUNS {
        let start = Instant::now();
        engine.transcribe(pcm, &opts).expect("timed run failed");
        times.push(start.elapsed().as_millis());
    }
    // An empty transcript or few busy cores would make the timing meaningless.
    let busy = cpu_before
        .zip(local_stt::power::cpu_time())
        .and_then(|(a, b)| local_stt::power::cores_busy(b.saturating_sub(a), started.elapsed()))
        .map_or_else(|| "-".to_string(), |c| format!("{c:.1}"));
    times.sort_unstable();
    (times[RUNS / 2], chars, busy)
}

// Time from abort_previews(true) to the preview returning: what a final pass waits on.
fn preview_stop_ms(engine: &Engine, pcm: &[f32], threads: u32) -> u128 {
    let opts = Opts {
        translate: false,
        language: "en".into(),
        threads,
    };
    abort_previews(false);
    let raised = std::sync::Arc::new(std::sync::Mutex::new(None));
    let flag = raised.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        *flag.lock().unwrap() = Some(Instant::now());
        abort_previews(true);
    });
    let _ = engine.transcribe_preview(pcm, &opts);
    let returned = Instant::now();
    stopper.join().unwrap();
    abort_previews(false);
    let at = raised.lock().unwrap().take();
    // The preview finished before the stop was raised, so nothing waited.
    at.map_or(0, |at| returned.saturating_duration_since(at).as_millis())
}

fn main() {
    let models = std::env::var("LOCAL_STT_BENCH_MODELS").expect("set LOCAL_STT_BENCH_MODELS");
    let pcm = sample_pcm();
    // The app opts out of Windows power throttling; the bench must match it.
    let _ = local_stt::power::stay_fast();
    println!("bench: system {}", local_stt::engine::system_info());
    println!(
        "bench: gpu {}",
        local_stt::engine::gpu_device().unwrap_or_else(|| "-".into())
    );
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
    let mut counts = vec![2, logical / 2, logical.min(8)];
    counts.retain(|&n| n >= 1);
    counts.sort_unstable();
    counts.dedup();
    println!(
        "bench: {:.1} s of speech, {logical} logical CPUs, median of {RUNS}",
        pcm.len() as f32 / 16_000.0
    );
    for model in models.split(';').filter(|m| !m.is_empty()) {
        let name = std::path::Path::new(model)
            .file_name()
            .unwrap()
            .to_string_lossy();
        let engine = Engine::load(std::path::Path::new(model)).expect("model did not load");
        for &threads in &counts {
            let (ms, chars, busy) = median_ms(&engine, &pcm, threads, "en");
            // The app's default: the language is detected first.
            let (auto_ms, _, _) = median_ms(&engine, &pcm, threads, "auto");
            let stop = preview_stop_ms(&engine, &pcm, threads);
            println!("bench: {name} threads={threads} transcribe_ms={ms} auto_ms={auto_ms} chars={chars} cores_busy={busy} preview_stop_ms={stop}");
        }
    }
}
