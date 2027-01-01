// Thin C ABI over whisper.cpp so Rust never touches its large params struct; C++ only to stop exceptions at the boundary.
#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdlib>
#include <cstring>
#include <vector>
#include "ggml-backend.h"
#include "whisper.h"

static void lstt_quiet(enum ggml_log_level level, const char * text, void * user) {
    (void)level; (void)text; (void)user;
}

// Raised when a final transcription is queued or the app quits, so a live preview pass stops early.
static std::atomic<int> g_abort{0};

static bool lstt_should_abort(void * user) {
    (void)user;
    return g_abort.load() != 0;
}

extern "C" void lstt_set_abort(int on) { g_abort.store(on); }

// Scripts written without spaces between words; joining their segments must not add any.
static bool lstt_spaceless(const char * lang) {
    static const char * const langs[] = {"zh", "ja", "th", "lo", "my", "km", "yue", nullptr};
    for (int i = 0; lang && langs[i]; i++) {
        if (std::strcmp(lang, langs[i]) == 0) return true;
    }
    return false;
}

// The first GPU ggml registered, or null; the first call starts every backend.
static ggml_backend_dev_t lstt_gpu_dev() {
    for (size_t i = 0; i < ggml_backend_dev_count(); i++) {
        ggml_backend_dev_t dev = ggml_backend_dev_get(i);
        enum ggml_backend_dev_type type = ggml_backend_dev_type(dev);
        if (type == GGML_BACKEND_DEVICE_TYPE_GPU || type == GGML_BACKEND_DEVICE_TYPE_IGPU) return dev;
    }
    return nullptr;
}

// ggml reads this with getenv, which on Windows sees only the C runtime's copy, not SetEnvironmentVariable.
extern "C" void lstt_gpu_off() {
#ifdef _WIN32
    _putenv_s("GGML_DISABLE_VULKAN", "1");
#endif
}

extern "C" int lstt_gpu_name(char * out, int out_len) {
    if (!out || out_len <= 0) return 0;
    out[0] = '\0';
    try {
        ggml_backend_dev_t dev = lstt_gpu_dev();
        if (!dev) return 0;
        const char * name = ggml_backend_dev_description(dev);
        std::strncpy(out, name ? name : "GPU", static_cast<size_t>(out_len) - 1);
        out[out_len - 1] = '\0';
        return 1;
    } catch (...) {
        return 0;
    }
}

extern "C" void * lstt_load(const char * path, int use_gpu) {
    try {
        whisper_log_set(lstt_quiet, nullptr);
        struct whisper_context_params cp = whisper_context_default_params();
        cp.use_gpu = use_gpu != 0;
#ifdef _WIN32
        // Flash attention on Vulkan has crash reports on Intel and AMD integrated GPUs (whisper.cpp #3537, #3806).
        if (cp.use_gpu && lstt_gpu_dev()) cp.flash_attn = false;
#endif
        return whisper_init_from_file_with_params(path, cp);
    } catch (...) {
        return nullptr;
    }
}

// whisper.cpp decodes one 30 s window at a time without timestamps, so a window edge inside speech drops or garbles it.
static const int LSTT_WINDOW = 16000 * 30;
static const int LSTT_SEARCH = 16000 * 6;
static const int LSTT_FRAME = 800;

// Length of the next piece: the whole clip when it fits a window, else up to the quietest 50 ms frame in the window's last 6 s.
extern "C" int lstt_piece_len(const float * pcm, int n) {
    if (n <= LSTT_WINDOW) return n;
    int best = LSTT_WINDOW;
    float best_energy = -1.0f;
    for (int at = LSTT_WINDOW - LSTT_SEARCH; at + LSTT_FRAME <= LSTT_WINDOW; at += LSTT_FRAME / 2) {
        float energy = 0.0f;
        for (int i = at; i < at + LSTT_FRAME; i++) energy += pcm[i] * pcm[i];
        if (best_energy < 0.0f || energy < best_energy) {
            best_energy = energy;
            best = at + LSTT_FRAME / 2;
        }
    }
    return best;
}

extern "C" int lstt_transcribe(void * ctx, const float * pcm, int n, int translate, const char * lang, int threads, int abortable, const char * prompt, const char * before, char * out, int out_len) {
    if (!ctx || !out || out_len <= 0) return -1;
    out[0] = '\0';
    // Text of the pieces before this audio, so joining follows one rule wherever the recording was split.
    size_t used = before ? std::strlen(before) : 0;
    if (used + 1 > static_cast<size_t>(out_len)) return -3;
    if (used > 0) std::memcpy(out, before, used + 1);
    if (n <= 0) return 0;
    try {
        auto * wc = static_cast<struct whisper_context *>(ctx);
        struct whisper_full_params p = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
        p.translate = translate != 0;
        p.language = (lang && lang[0]) ? lang : "auto";
        p.detect_language = false;
        p.n_threads = threads > 0 ? threads : 4;
        p.print_progress = false;
        p.print_realtime = false;
        p.print_timestamps = false;
        p.print_special = false;
        p.no_timestamps = true;
        p.single_segment = false;
        p.suppress_blank = true;
        // A spelling hint (the user's words list). Only its first quarter-context of tokens is used, so the
        // carried hint leaves room for the text before it; whisper would otherwise keep the last tokens.
        std::vector<whisper_token> hint;
        if (prompt && prompt[0]) {
            const int need = -whisper_tokenize(wc, prompt, nullptr, 0);
            const int keep = std::min(need, whisper_n_text_ctx(wc) / 4);
            if (keep > 0) {
                hint.resize(static_cast<size_t>(need));
                if (whisper_tokenize(wc, prompt, hint.data(), need) == need) {
                    p.prompt_tokens = hint.data();
                    p.prompt_n_tokens = keep;
                    p.carry_initial_prompt = true;
                }
            }
        }
        if (abortable) {
            p.abort_callback = lstt_should_abort;
            p.abort_callback_user_data = nullptr;
        }
        for (int offset = 0; offset < n;) {
            const int len = lstt_piece_len(pcm + offset, n - offset);
            if (offset > 0 && abortable && g_abort.load()) return -5;
            if (whisper_full(wc, p, pcm + offset, len) != 0) return abortable && g_abort.load() ? -5 : -2;
            offset += len;
            const char * out_lang = translate ? "en" : whisper_lang_str(whisper_full_lang_id(wc));
            const bool spaceless = lstt_spaceless(out_lang);
            int segs = whisper_full_n_segments(wc);
            for (int i = 0; i < segs; i++) {
                const char * t = whisper_full_get_segment_text(wc, i);
                if (!t) continue;
                size_t seg_len = std::strlen(t);
                // Segments do not always carry a leading space; without one, words fuse ("hereSo").
                if (!spaceless && used > 0 && seg_len > 0 && out[used - 1] != ' ' && t[0] != ' ') {
                    if (used + 2 > static_cast<size_t>(out_len)) return -3;
                    out[used++] = ' ';
                }
                if (used + seg_len + 1 > static_cast<size_t>(out_len)) return -3;
                std::memcpy(out + used, t, seg_len);
                used += seg_len;
            }
        }
        out[used] = '\0';
        return 0;
    } catch (...) {
        out[0] = '\0';
        return -4;
    }
}

extern "C" void lstt_free(void * ctx) {
    if (ctx) whisper_free(static_cast<struct whisper_context *>(ctx));
}

// Points this process's error output (fd 2 and C stderr) at a log file, so a native abort's reason is kept.
#ifdef _WIN32
#include <cstdio>
#include <fcntl.h>
#include <io.h>
#include <share.h>
#include <sys/stat.h>
#include <windows.h>
extern "C" int lstt_redirect_stderr(const wchar_t * path) {
    int fd = -1;
    // Shared, so the report can read the file and Off can point stderr elsewhere while the app runs.
    if (_wsopen_s(&fd, path, _O_WRONLY | _O_CREAT | _O_APPEND | _O_BINARY, _SH_DENYNO, _S_IREAD | _S_IWRITE) != 0) return -1;
    FILE * f = nullptr;
    // A GUI process may start with no stderr stream; NUL gives it one on fd 2 to point at the file.
    if (_wfreopen_s(&f, L"NUL", L"ab", stderr) != 0 || f == nullptr) { _close(fd); return -1; }
    int ok = _dup2(fd, _fileno(stderr));
    _close(fd);
    if (ok != 0) return -1;
    setvbuf(stderr, nullptr, _IONBF, 0);
    SetStdHandle(STD_ERROR_HANDLE, (HANDLE) _get_osfhandle(_fileno(stderr)));
    return 0;
}
#else
#include <fcntl.h>
#include <unistd.h>
extern "C" int lstt_redirect_stderr(const char * path) {
    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (fd < 0) return -1;
    int ok = dup2(fd, 2);
    close(fd);
    return ok < 0 ? -1 : 0;
}
#endif
