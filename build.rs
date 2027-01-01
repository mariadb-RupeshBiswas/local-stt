fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut cfg = cmake::Config::new("vendor/whisper.cpp");
    cfg.define("BUILD_SHARED_LIBS", "OFF")
        .define("WHISPER_BUILD_EXAMPLES", "OFF")
        .define("WHISPER_BUILD_TESTS", "OFF")
        .define("WHISPER_BUILD_SERVER", "OFF")
        .define("GGML_NATIVE", "OFF")
        .profile("Release");
    if target_os == "macos" {
        cfg.define("GGML_METAL", "ON")
            .define("GGML_METAL_EMBED_LIBRARY", "ON")
            .define("GGML_BLAS", "ON");
    }
    // Windows GPU support needs the LunarG Vulkan SDK at build time; CI and releases always have it.
    let vulkan_sdk = std::env::var("VULKAN_SDK")
        .ok()
        .filter(|_| target_os == "windows");
    if vulkan_sdk.is_some() {
        cfg.define("GGML_VULKAN", "ON");
    }
    println!("cargo:rerun-if-env-changed=VULKAN_SDK");
    msvc_release_flags(&mut cfg);
    use_patched_whisper(&mut cfg);
    let dst = cfg.build();
    assert_optimized(&dst);

    cpp_shim()
        .file("shim.cpp")
        .include("vendor/whisper.cpp/include")
        .include("vendor/whisper.cpp/ggml/include")
        .compile("lstt_shim");

    link_llama(&dst);

    for sub in ["lib", "lib64"] {
        println!("cargo:rustc-link-search=native={}/{}", dst.display(), sub);
    }
    for lib in ["whisper", "ggml", "ggml-base", "ggml-cpu"] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    if let Some(sdk) = &vulkan_sdk {
        println!("cargo:rustc-link-lib=static=ggml-vulkan");
        println!("cargo:rustc-link-search=native={sdk}\\Lib");
        println!("cargo:rustc-link-lib=dylib=vulkan-1");
        println!("cargo:rustc-link-lib=dylib=delayimp");
        // Starts on PCs without vulkan-1.dll; engine::start_backends checks for it before ggml's first call.
        println!("cargo:rustc-link-arg=/DELAYLOAD:vulkan-1.dll");
    }
    if target_os == "macos" {
        for lib in ["ggml-metal", "ggml-blas"] {
            println!("cargo:rustc-link-lib=static={lib}");
        }
        for fw in [
            "Foundation",
            "Metal",
            "MetalKit",
            "Accelerate",
            "CoreGraphics",
            "ApplicationServices",
            "CoreFoundation",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
        println!("cargo:rustc-link-lib=c++");
        // Info.plist inside the binary gives the mic prompt its text outside a .app bundle.
        let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!(
            "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{manifest}/Info.plist"
        );
        // ggml-metal uses @available checks, which need compiler-rt when the deployment target is older than the SDK.
        if let Some(dir) = clang_runtime_dir() {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
    }
    println!("cargo:rerun-if-changed=shim.cpp");
    println!("cargo:rerun-if-changed=Info.plist");
    println!("cargo::rustc-check-cfg=cfg(lstt_voices)");
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let sherpa = match (target_os.as_str(), target_arch.as_str()) {
        ("macos", "aarch64") => Some(&SHERPA_MAC),
        ("windows", "x86_64") => Some(&SHERPA_WIN),
        _ => None,
    };
    if let Some(sherpa) = sherpa {
        link_voices(sherpa);
    }
    // Listing the commands makes Tauri require a capability for each, so every window gets only what it needs.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_state",
        "set_config",
        "start_hotkey_capture",
        "cancel_hotkey_capture",
        "choose_model",
        "open_model_page",
        "delete_model",
        "choose_summary_model",
        "open_summary_model_page",
        "delete_summary_model",
        "summarize_note",
        "cancel_download",
        "cancel_summary",
        "get_history",
        "clear_history",
        "delete_history",
        "learned_words",
        "forget_learned_word",
        "count_older_than",
        "get_insights",
        "reset_insights",
        "check_microphone",
        "export_diagnostics",
        "reveal_diagnostics",
        "list_notes",
        "get_note",
        "start_note",
        "toast_start_note",
        "toast_dismiss",
        "toast_stop_note",
        "request_screen_access",
        "stop_note",
        "set_note_mic_muted",
        "rename_note",
        "set_note_folder",
        "rename_speaker",
        "delete_notes",
        "open_accessibility_settings",
        "open_keyboard_settings",
        "reinstall_app",
        "reset_overlay_position",
        "move_overlay",
        "copy_text",
        "install_app",
        "check_for_updates",
        "install_update",
        "skip_update",
        "open_release_notes",
        "take_update_notice",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri build step failed");
}

// The cmake crate replaces CMake's Release flags on MSVC and leaves the optimization out (rust-lang/cmake-rs#240).
fn msvc_release_flags(cfg: &mut cmake::Config) {
    if let Some(unwind) = msvc_unwind_flag() {
        cfg.cxxflag(unwind);
        for flag in ["/O2", "/Ob2", "/DNDEBUG"] {
            cfg.cflag(flag).cxxflag(flag);
        }
    }
}

// The cmake crate drops CMake's own /EHsc, and without it a C++ throw never releases the locks it passes.
fn msvc_unwind_flag() -> Option<&'static str> {
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    // Not /EHsc: its "c" says C functions never throw, and the shims catch what ggml throws through them.
    msvc.then_some("/EHs")
}

// Language detection encodes the first 30 s, then whisper.cpp encodes them again; these edits keep the first
// result (ggml-org/whisper.cpp#3954, still open). Each text must match exactly once.
const WHISPER_EDITS: [(&str, &str); 3] = [
    (
        "    // auto-detect language if not specified\n",
        "    bool first_window_encoded = false;\n\n    // auto-detect language if not specified\n",
    ),
    (
        "        params.language = whisper_lang_str(lang_id);\n",
        "        params.language = whisper_lang_str(lang_id);\n        \
        first_window_encoded = params.offset_ms == 0 && params.audio_ctx == 0 && state->exp_n_audio_ctx == 0;\n",
    ),
    (
        "        if (!whisper_encode_internal(*ctx, *state, seek, params.n_threads, params.abort_callback, params.abort_callback_user_data)) {\n",
        "        const bool encoded = first_window_encoded && seek == 0;\n        \
        first_window_encoded = false;\n        \
        if (!encoded && !whisper_encode_internal(*ctx, *state, seek, params.n_threads, params.abort_callback, params.abort_callback_user_data)) {\n",
    ),
];

// Counts encoder passes, so a test can check the work done instead of the time taken.
const WHISPER_COUNTER: &str = r#"
extern "C" int lstt_encoder_runs(struct whisper_context * ctx) { return ctx->state->n_encode; }
"#;

// Swaps whisper.cpp's main source for the edited copy; the rest of the submodule builds as it is.
const SWAP_SOURCE: &str = r#"include_guard(GLOBAL)
function(lstt_swap_source)
  get_target_property(sources whisper SOURCES)
  if(NOT "whisper.cpp" IN_LIST sources)
    message(FATAL_ERROR "whisper.cpp renamed its main source; update build.rs")
  endif()
  list(REMOVE_ITEM sources whisper.cpp)
  set_target_properties(whisper PROPERTIES SOURCES "${sources};${LSTT_WHISPER_SOURCE}")
endfunction()
cmake_language(DEFER CALL lstt_swap_source)
"#;

fn use_patched_whisper(cfg: &mut cmake::Config) {
    let original = "vendor/whisper.cpp/src/whisper.cpp";
    println!("cargo:rerun-if-changed={original}");
    let source = std::fs::read_to_string(original).expect("clone with --recurse-submodules");
    // Git on Windows may check the submodule out with CRLF.
    let mut source = source.replace("\r\n", "\n");
    for (old, new) in WHISPER_EDITS {
        let found = source.matches(old).count();
        assert_eq!(found, 1, "whisper.cpp changed, update WHISPER_EDITS: {old}");
        source = source.replace(old, new);
    }
    source.push_str(WHISPER_COUNTER);
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let copy = out.join("whisper.cpp");
    // An unchanged copy keeps its time stamp, so CMake does not compile it again.
    if std::fs::read_to_string(&copy).ok().as_ref() != Some(&source) {
        std::fs::write(&copy, source).expect("cannot write the edited whisper.cpp");
    }
    let swap = out.join("swap-source.cmake");
    std::fs::write(&swap, SWAP_SOURCE).expect("cannot write swap-source.cmake");
    let cmake_path = |path: &std::path::Path| path.display().to_string().replace('\\', "/");
    cfg.define("LSTT_WHISPER_SOURCE", cmake_path(&copy))
        .define("CMAKE_PROJECT_whisper.cpp_INCLUDE", cmake_path(&swap));
}

// An unoptimized engine still works, only many times slower, so nothing else would notice.
fn assert_optimized(dst: &std::path::Path) {
    let cache = dst.join("build").join("CMakeCache.txt");
    let cache = std::fs::read_to_string(&cache).expect("cannot read CMakeCache.txt");
    for name in ["CMAKE_C_FLAGS_RELEASE:", "CMAKE_CXX_FLAGS_RELEASE:"] {
        let line = cache.lines().find(|line| line.starts_with(name));
        let flags = line
            .and_then(|line| line.split_once('='))
            .unwrap_or(("", ""))
            .1;
        let optimized = flags
            .split_whitespace()
            .any(|flag| ["/O2", "/Ox", "-O2", "-O3"].contains(&flag));
        assert!(optimized, "{name} no optimization flag in {flags:?}");
    }
}

fn cpp_shim() -> cc::Build {
    let mut build = cc::Build::new();
    build.cpp(true).std("c++17");
    if let Some(flag) = msvc_unwind_flag() {
        build.flag(flag);
    }
    build
}

// Note summaries: llama.cpp's libllama alone, built on whisper.cpp's ggml so one copy of ggml is linked.
fn link_llama(whisper_dst: &std::path::Path) {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("llama");
    let ggml_dir = whisper_dst.join("lib").join("cmake").join("ggml");
    let mut cfg = cmake::Config::new("vendor/llama.cpp");
    msvc_release_flags(&mut cfg);
    let dst = cfg
        .out_dir(&out)
        .define("BUILD_SHARED_LIBS", "OFF")
        .define("LLAMA_USE_SYSTEM_GGML", "ON")
        .define("ggml_DIR", &ggml_dir)
        .define("LLAMA_BUILD_COMMON", "OFF")
        .define("LLAMA_BUILD_TESTS", "OFF")
        .define("LLAMA_BUILD_TOOLS", "OFF")
        .define("LLAMA_BUILD_EXAMPLES", "OFF")
        .define("LLAMA_BUILD_SERVER", "OFF")
        .define("LLAMA_BUILD_APP", "OFF")
        .define("LLAMA_CURL", "OFF")
        .profile("Release")
        .build();
    assert_optimized(&dst);
    cpp_shim()
        .file("llm_shim.cpp")
        .include("vendor/llama.cpp/include")
        .include("vendor/whisper.cpp/ggml/include")
        .compile("lstt_llm_shim");
    for sub in ["lib", "lib64"] {
        println!("cargo:rustc-link-search=native={}/{}", dst.display(), sub);
    }
    println!("cargo:rustc-link-lib=static=llama");
    println!("cargo:rerun-if-changed=llm_shim.cpp");
}

// Telling speakers apart in notes: sherpa-onnx's prebuilt static library (Apache-2.0), pinned by checksum.
struct Sherpa {
    url: &'static str,
    sha256: &'static str,
    dir: &'static str,
    c_api: &'static str,
}

const SHERPA_MAC: Sherpa = Sherpa {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.8/sherpa-onnx-v1.13.8-osx-arm64-static-no-tts-lib.tar.bz2",
    sha256: "3d7f9b8a496694af13d9802c33b8133231e397bdef302f543d19468765e83136",
    dir: "sherpa-onnx-v1.13.8-osx-arm64-static-no-tts-lib",
    c_api: "libsherpa-onnx-c-api.a",
};

// MD matches Rust's default MSVC runtime (/MD).
const SHERPA_WIN: Sherpa = Sherpa {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.8/sherpa-onnx-v1.13.8-win-x64-static-MD-Release-no-tts-lib.tar.bz2",
    sha256: "542348e56e827b59c6d249fd0dfd38dc34b7bd0c521a1ebe9eb6e2db154fa15d",
    dir: "sherpa-onnx-v1.13.8-win-x64-static-MD-Release-no-tts-lib",
    c_api: "sherpa-onnx-c-api.lib",
};

const SHERPA_LIBS: [&str; 10] = [
    "sherpa-onnx-c-api",
    "sherpa-onnx-core",
    "kaldi-native-fbank-core",
    "kissfft-float",
    "sherpa-onnx-kaldifst-core",
    "sherpa-onnx-fst",
    "sherpa-onnx-fstfar",
    "kaldi-decoder-core",
    "ssentencepiece_core",
    "onnxruntime",
];

fn link_voices(sherpa: &Sherpa) {
    let lib = sherpa_lib_dir(sherpa);
    cc::Build::new()
        .file("voice_shim.c")
        .include("vendor/sherpa-onnx")
        .compile("lstt_voice_shim");
    println!("cargo:rustc-link-search=native={}", lib.display());
    for name in SHERPA_LIBS {
        println!("cargo:rustc-link-lib=static={name}");
    }
    println!("cargo:rustc-cfg=lstt_voices");
    println!("cargo:rerun-if-changed=voice_shim.c");
    println!("cargo:rerun-if-env-changed=LOCAL_STT_SHERPA_LIB");
}

// LOCAL_STT_SHERPA_LIB points at an unpacked lib folder for offline builds; otherwise it is fetched once per target dir.
fn sherpa_lib_dir(sherpa: &Sherpa) -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("LOCAL_STT_SHERPA_LIB") {
        return dir.into();
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let lib = out.join(sherpa.dir).join("lib");
    if lib.join(sherpa.c_api).exists() {
        return lib;
    }
    let archive = out.join("sherpa-onnx.tar.bz2");
    run(std::process::Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(&archive)
        .arg(sherpa.url));
    assert_eq!(
        sha256(&archive),
        sherpa.sha256,
        "sherpa-onnx archive checksum mismatch"
    );
    run(std::process::Command::new(system_tar())
        .arg("-xjf")
        .arg(&archive)
        .arg("-C")
        .arg(&out));
    let _ = std::fs::remove_file(&archive);
    lib
}

// shasum on macOS, certutil on Windows; both ship with the OS.
fn sha256(file: &std::path::Path) -> String {
    let windows = cfg!(windows);
    let out = if windows {
        std::process::Command::new("certutil")
            .arg("-hashfile")
            .arg(file)
            .arg("SHA256")
            .output()
    } else {
        std::process::Command::new("shasum")
            .args(["-a", "256"])
            .arg(file)
            .output()
    }
    .expect("cannot start a checksum tool");
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    let line = if windows {
        text.lines().nth(1)
    } else {
        text.lines().next()
    };
    line.unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("")
        .chars()
        .take(64)
        .collect()
}

// Windows' own bsdtar reads bzip2; Git's GNU tar on PATH would take "C:" as a remote host.
fn system_tar() -> std::path::PathBuf {
    match std::env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => std::path::Path::new(&root).join("System32").join("tar.exe"),
        _ => "tar".into(),
    }
}

fn run(cmd: &mut std::process::Command) {
    let status = cmd.status().expect("cannot start a build tool");
    assert!(status.success(), "{cmd:?} failed");
}

fn clang_runtime_dir() -> Option<String> {
    let out = std::process::Command::new("xcrun")
        .args(["clang", "--print-runtime-dir"])
        .output()
        .ok()?;
    let dir = String::from_utf8(out.stdout).ok()?.trim().to_string();
    std::path::Path::new(&dir)
        .join("libclang_rt.osx.a")
        .exists()
        .then_some(dir)
}
