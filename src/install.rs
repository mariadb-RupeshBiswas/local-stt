//! Installs a lasting copy: Spotlight-visible app on macOS, Start menu entry on Windows, terminal command on both.

use std::path::{Path, PathBuf};

const EXE_NAME: &str = if cfg!(windows) {
    "local-stt.exe"
} else {
    "local-stt"
};
// Names the build an installed copy came from; macOS re-signs the copy, so its own hash never matches the build's.
const STAMP: &str = "local-stt.source";
/// Set on a copy started by the hand-off, so it runs where it is instead of handing off again.
pub const IN_PROCESS: &str = "LOCAL_STT_IN_PROCESS";

/// Where the installed binary lives on this platform.
pub fn installed_exe() -> Option<PathBuf> {
    platform::installed_exe()
}

pub fn is_installed() -> bool {
    installed_exe().is_some_and(|p| p.is_file())
}

/// Installs from `exe` (usually the running binary) and returns the installed binary plus notes.
pub fn install(exe: &Path) -> Result<(PathBuf, Vec<String>), String> {
    let source = crate::download::sha256_file(exe).unwrap_or_default();
    install_stamped(exe, &source)
}

fn install_stamped(exe: &Path, source: &str) -> Result<(PathBuf, Vec<String>), String> {
    let before = platform::identity();
    let target = platform::install(exe, source)?;
    let mut notes = vec![platform::installed_note(&target)];
    if identity_changed(before.as_deref(), platform::identity().as_deref()) {
        notes.push(start_over_permissions());
    }
    if let Some(bin) = user_bin_dir() {
        let path_env = std::env::var_os("PATH").unwrap_or_default();
        match link_into(&target, &bin, &path_env) {
            Ok(note) => notes.push(note),
            Err(e) => notes.push(format!("The terminal command was not added: {e}")),
        }
    }
    Ok((target, notes))
}

// macOS keys permissions to the signing identity; a new one shows old switches on but ignores them.
fn identity_changed(before: Option<&str>, after: Option<&str>) -> bool {
    before.is_some() && before != after
}

/// Clears the stale permissions and has the new copy open setup again; settings and data stay.
fn start_over_permissions() -> String {
    // Logged either way: a failed reset leaves switches on that do nothing, the bug this exists for.
    crate::diag::log(if platform::reset_permissions() {
        "install: new signing identity, permissions reset"
    } else {
        "install: new signing identity, permission reset failed"
    });
    let data = crate::paths::data_dir();
    let _ = std::fs::create_dir_all(&data);
    let _ = std::fs::write(data.join(PENDING), "reprompt");
    "This version is signed differently, so macOS forgot local-stt's permissions. Setup opens to allow them again; your history and insights are kept.".into()
}

fn stamp_path(installed: &Path) -> Option<PathBuf> {
    let dir = installed.parent()?;
    if cfg!(target_os = "macos") {
        Some(dir.parent()?.join("Resources").join(STAMP))
    } else {
        Some(dir.join(STAMP))
    }
}

/// The stamp to keep when reinstalling from the installed copy itself: re-signing changed its hash.
fn kept_stamp(exe: &Path, installed: &Path) -> Option<String> {
    if !same_file(exe, installed) {
        return None;
    }
    stamp_path(installed).and_then(|p| std::fs::read_to_string(p).ok())
}

/// True when the installed copy was made from this very build.
fn installed_from(exe: &Path, installed: &Path) -> bool {
    if same_file(exe, installed) {
        return true;
    }
    let source = crate::download::sha256_file(exe).ok();
    if !installed.is_file() || source.is_none() {
        return false;
    }
    let stamp = stamp_path(installed).and_then(|p| std::fs::read_to_string(p).ok());
    // A release copy is never re-signed, so it matches byte for byte and carries no stamp.
    stamp == source || crate::download::sha256_file(installed).ok() == source
}

/// True for a designated requirement that names a signing certificate rather than one build's cdhash.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn signed_by_certificate(requirement: &str) -> bool {
    requirement.contains("certificate")
}

/// Typed in a terminal, `local-stt` hands over to the installed app so it runs on its own: macOS then
/// asks for permissions as local-stt, not as the terminal, and closing the terminal leaves it running.
/// Returns what to tell the user, or None to run right here (already standalone, a test run, or the hand-off failed).
pub fn hand_off() -> Option<String> {
    // A debug build (`cargo run`) stays in the terminal, so developing never installs over the user's app.
    if cfg!(debug_assertions) {
        return None;
    }
    let test_run = [
        IN_PROCESS,
        "LOCAL_STT_EXIT_AFTER_MS",
        "LOCAL_STT_DATA_DIR",
        "LOCAL_STT_NO_PERMISSION_PROMPTS",
    ]
    .iter()
    .any(|v| std::env::var_os(v).is_some());
    if test_run || !platform::started_by_a_terminal() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let current = crate::update::current();
    let existing = installed_exe();
    let kept = existing.as_ref().and_then(|p| {
        let ours = platform::is_ours_install(p);
        if ours && installed_from(&exe, p) && platform::intact(p) {
            return Some((p.clone(), None));
        }
        // A copy that updated itself is newer than the build uvx cached; never put the older one over it.
        let version = newer_kept(
            ours,
            || platform::intact(p),
            || installed_version(p),
            current,
        )?;
        Some((p.clone(), Some(version)))
    });
    let (installed, newer, fresh) = match kept {
        Some((p, newer)) => (p, newer, false),
        None => match install(&exe) {
            Ok((p, _)) => (p, None, true),
            Err(e) => {
                eprintln!(
                    "local-stt: could not install the app, so it runs from this terminal: {e}"
                );
                return None;
            }
        },
    };
    match platform::open_app(&installed) {
        Ok(()) => {
            // Only a fresh install makes a terminal command, so only then is its folder worth a hint.
            let hint = fresh
                .then(user_bin_dir)
                .flatten()
                .and_then(|bin| path_hint(&bin, &std::env::var_os("PATH").unwrap_or_default()))
                .map(|h| format!("{h} Until then, put `uvx` in front: `uvx local-stt --help`."));
            Some(hand_off_message(
                newer.map(|v| newer_installed_note(&v, current)),
                platform::handed_off_note(),
                hint,
            ))
        }
        Err(e) => {
            eprintln!(
                "local-stt: could not open the installed app, so it runs from this terminal: {e}"
            );
            None
        }
    }
}

// The installed copy's version, read where it is cheap: Info.plist on a Mac, else by asking it.
fn installed_version(installed: &Path) -> Option<String> {
    platform::installed_version(installed)
}

// The installed version when it is newer than this build; unknown or equal or older keeps the old behaviour.
fn newer_than_current(installed: Option<String>, current: &str) -> Option<String> {
    installed.filter(|v| crate::update::is_newer(v, current))
}

// Windows' Installed apps runs uninstall in a console that closes at exit, so a refusal there is never read.
fn failure_needs_dialog(command: Option<&str>, started_by_a_terminal: bool) -> bool {
    command == Some("uninstall") && !started_by_a_terminal
}

/// Shows a failed `command` in a dialog when no terminal is there to print it (Windows Installed apps).
pub fn show_failure_dialog(command: Option<&str>, message: &str) {
    if failure_needs_dialog(command, platform::started_by_a_terminal()) {
        platform::show_dialog(message);
    }
}

// Nothing is read or run from a copy that is not ours and intact: the version check executes it.
fn newer_kept(
    ours: bool,
    intact: impl FnOnce() -> bool,
    version: impl FnOnce() -> Option<String>,
    current: &str,
) -> Option<String> {
    if !ours || !intact() {
        return None;
    }
    newer_than_current(version(), current)
}

fn newer_installed_note(installed: &str, current: &str) -> String {
    format!("local-stt {installed} is already installed and newer than this {current}, so it was left as it is. To install {current} anyway, run `uvx local-stt@{current} install`.")
}

// "local-stt 0.14.7", the line `--version` prints.
fn version_from_output(out: &str) -> Option<String> {
    let version = out.split_whitespace().last()?;
    crate::update::valid_version(version).then(|| version.to_string())
}

const VERSION_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

fn version_by_running(exe: &Path) -> Option<String> {
    let mut cmd = crate::proc::command(exe);
    cmd.arg("--version");
    version_from_output(&run_with_deadline(cmd, VERSION_DEADLINE)?)
}

// Stdout of a command that succeeds within `limit`; a hung one is killed.
fn run_with_deadline(mut cmd: std::process::Command, limit: std::time::Duration) -> Option<String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().ok()? {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    status.success().then_some(out)
}

/// The bundle's `CFBundleShortVersionString`, which install writes from the build's own version.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn plist_version(plist: &str) -> Option<String> {
    let after = plist
        .split("<key>CFBundleShortVersionString</key>")
        .nth(1)?;
    let start = after.find("<string>")? + "<string>".len();
    let value = after[start..].split("</string>").next()?.trim();
    crate::update::valid_version(value).then(|| value.to_string())
}

fn hand_off_message(newer: Option<String>, opened: String, hint: Option<String>) -> String {
    [newer, Some(opened), hint]
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Starts the installed copy as its own app, telling it to wait for `replaces` (this process) to quit.
pub fn launch_installed(replaces: u32) -> Result<(), String> {
    platform::launch_installed(replaces)
}

/// Repairs a broken install: forgets this app's macOS permissions, installs again (the newest
/// release when one is out, else this build) and, with `clean`, deletes settings, history and
/// logs too. Models stay, so nothing large is downloaded again. Returns what was done.
pub fn reinstall(clean: bool) -> Result<String, String> {
    let mut done = Vec::new();
    let newer = crate::update::check()
        .ok()
        .filter(|u| u.available)
        .and_then(|u| u.latest);
    match newer {
        Some(version) => {
            crate::update::install(&version)?;
            done.push(format!("installed version {version}"));
        }
        None => {
            // Installing over the same copy rewrites the bundle in place, so it is never missing.
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            match installed_exe().and_then(|i| kept_stamp(&exe, &i)) {
                Some(source) => install_stamped(&exe, &source)?,
                None => install(&exe)?,
            };
            done.push("installed this version again".to_string());
        }
    }
    // After the install, so a failed download or copy leaves the permissions as they were.
    if platform::reset_permissions() {
        done.push("reset its macOS permissions".to_string());
    }
    // The new copy does the rest before it reads anything, once this one has quit and stopped writing.
    let mode = if clean { "clean" } else { "reprompt" };
    std::fs::write(crate::paths::data_dir().join(PENDING), mode)
        .map_err(|e| format!("cannot leave the reinstall note: {e}"))?;
    if clean {
        done.push(
            "deletes settings, history, notes, insights, voice and logs as it opens (models kept)"
                .to_string(),
        );
    }
    Ok(format!(
        "Reinstalled local-stt: {}. It opens again in a moment.",
        done.join(", ")
    ))
}

const PENDING: &str = "reinstall-pending";

/// Run at start, before the config is read: finishes what a reinstall left for the new copy.
pub fn finish_pending_reinstall() {
    finish_pending_in(&crate::paths::data_dir());
}

fn finish_pending_in(data: &Path) {
    let marker = data.join(PENDING);
    let Ok(mode) = std::fs::read_to_string(&marker) else {
        return;
    };
    if mode.trim() == "clean" {
        // Nothing has opened these yet at start, so plain deletes are enough.
        for dir in ["logs", "diagnostics", "notes"] {
            let _ = std::fs::remove_dir_all(data.join(dir));
        }
        for name in [
            "config.json",
            "config.json.bak",
            "config.json.tmp",
            "history.jsonl",
            "history.jsonl.tmp",
            "insights.json",
            "insights.json.tmp",
            "voice.json",
            "voice.json.tmp",
            "learned.json",
            "learned.json.tmp",
        ] {
            let _ = std::fs::remove_file(data.join(name));
        }
        // Copies kept for a downgrade hold the name and Words list too.
        for entry in std::fs::read_dir(data).into_iter().flatten().flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with("config.json.bak-")
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    } else {
        // Permissions were reset, so this copy runs setup again to ask for them; data stays.
        let path = data.join("config.json");
        if path.is_file() {
            let mut cfg = crate::config::load(&path);
            cfg.accessibility_prompted = None;
            cfg.setup_done = false;
            let _ = crate::config::save(&path, &cfg);
        }
    }
    let _ = std::fs::remove_file(&marker);
}

/// Removes everything `install` created, but never a command file it did not create.
pub fn uninstall() -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    if let (Some(bin), Some(target)) = (user_bin_dir(), installed_exe()) {
        if remove_command(&target, &bin)? {
            notes.push(format!(
                "Removed the local-stt command from {}.",
                bin.display()
            ));
        }
    }
    notes.extend(platform::uninstall()?);
    Ok(notes)
}

fn user_bin_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".local").join("bin"))
}

/// Copies `exe` into `dir` as the app binary, replacing an older copy atomically.
pub fn copy_binary(exe: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let dest = dir.join(EXE_NAME);
    if same_file(exe, &dest) {
        return Ok(dest);
    }
    let tmp = dir.join(format!("{EXE_NAME}.new"));
    let _ = std::fs::remove_file(&tmp);
    std::fs::copy(exe, &tmp).map_err(|e| format!("cannot copy local-stt: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("cannot set permissions: {e}"))?;
    }
    // Windows refuses to overwrite a running exe but allows renaming it, so an update moves the old one aside.
    // Each move gets its own name, and leftovers from earlier updates are cleared when no longer running.
    sweep_old_copies(dir);
    let old = dir.join(format!("{EXE_NAME}.old-{}", std::process::id()));
    if cfg!(windows) && dest.exists() {
        std::fs::rename(&dest, &old).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("cannot replace {}: {e}", dest.display())
        })?;
    }
    std::fs::rename(&tmp, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::rename(&old, &dest);
        format!("cannot install local-stt to {}: {e}", dest.display())
    })?;
    Ok(dest)
}

fn sweep_old_copies(dir: &Path) {
    let prefix = format!("{EXE_NAME}.old");
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// What to do when `bin` (where the terminal command lives) is not on the PATH; None when it is.
fn path_hint(bin: &Path, path_env: &std::ffi::OsStr) -> Option<String> {
    let on_path = std::env::split_paths(path_env).any(|p| p == bin);
    (!on_path).then(|| {
        format!(
            "Add {} to your PATH to use it in any terminal.",
            bin.display()
        )
    })
}

/// Puts a `local-stt` command in `bin` that runs `target`; never replaces a file it did not create.
pub fn link_into(target: &Path, bin: &Path, path_env: &std::ffi::OsStr) -> Result<String, String> {
    std::fs::create_dir_all(bin).map_err(|e| format!("cannot create {}: {e}", bin.display()))?;
    let hint = path_hint(bin, path_env)
        .map(|h| format!(" {h}"))
        .unwrap_or_default();
    match command_link(target, bin)? {
        Some(link) => Ok(format!(
            "The local-stt command is at {}.{hint}",
            link.display()
        )),
        None => Ok(format!(
            "A local-stt command already exists in {}, so it was left unchanged.",
            bin.display()
        )),
    }
}

#[cfg(unix)]
fn command_link(target: &Path, bin: &Path) -> Result<Option<PathBuf>, String> {
    let link = bin.join(EXE_NAME);
    match std::fs::read_link(&link) {
        Ok(existing) if existing == target => return Ok(Some(link)),
        Ok(_) => return Ok(None),
        Err(_) if link.symlink_metadata().is_ok() => return Ok(None),
        Err(_) => {}
    }
    std::os::unix::fs::symlink(target, &link)
        .map_err(|e| format!("cannot link {}: {e}", link.display()))?;
    Ok(Some(link))
}

#[cfg(unix)]
fn remove_command(target: &Path, bin: &Path) -> Result<bool, String> {
    let link = bin.join(EXE_NAME);
    match std::fs::read_link(&link) {
        Ok(existing) if existing == target => std::fs::remove_file(&link)
            .map(|()| true)
            .map_err(|e| format!("cannot remove {}: {e}", link.display())),
        _ => Ok(false),
    }
}

// Marks a Windows command shim as ours, so it may be refreshed or removed but a foreign file never is.
#[cfg(windows)]
const SHIM_MARKER: &str = "rem local-stt launcher";

#[cfg(windows)]
fn command_link(target: &Path, bin: &Path) -> Result<Option<PathBuf>, String> {
    if bin.join("local-stt.exe").exists() {
        return Ok(None);
    }
    let shim = bin.join("local-stt.cmd");
    if let Ok(existing) = std::fs::read_to_string(&shim) {
        if !existing.contains(SHIM_MARKER) {
            return Ok(None);
        }
    }
    let body = format!(
        "@echo off\r\n{SHIM_MARKER}\r\n\"{}\" %*\r\n",
        target.display()
    );
    std::fs::write(&shim, body).map_err(|e| format!("cannot write {}: {e}", shim.display()))?;
    Ok(Some(shim))
}

#[cfg(windows)]
fn remove_command(_target: &Path, bin: &Path) -> Result<bool, String> {
    let shim = bin.join("local-stt.cmd");
    match std::fs::read_to_string(&shim) {
        Ok(existing) if existing.contains(SHIM_MARKER) => std::fs::remove_file(&shim)
            .map(|()| true)
            .map_err(|e| format!("cannot remove {}: {e}", shim.display())),
        _ => Ok(false),
    }
}

/// The values Settings > Installed apps shows and runs: name, version, publisher, icon, remove command.
#[cfg_attr(not(windows), allow(dead_code))]
fn uninstall_entry(exe: &Path, version: &str) -> [(&'static str, String); 5] {
    let exe = exe.display();
    [
        ("DisplayName", "local-stt".to_string()),
        ("DisplayVersion", version.to_string()),
        ("Publisher", "local-stt contributors".to_string()),
        ("DisplayIcon", exe.to_string()),
        ("UninstallString", format!("\"{exe}\" uninstall")),
    ]
}

#[cfg(target_os = "macos")]
mod platform {
    use std::path::{Path, PathBuf};

    const ICON: &[u8] = include_bytes!("../icons/icon.icns");
    const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

    fn app_dir() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Applications")
                .join("local-stt.app"),
        )
    }

    pub fn installed_exe() -> Option<PathBuf> {
        app_dir().map(|a| a.join("Contents").join("MacOS").join(super::EXE_NAME))
    }

    pub fn installed_version(installed: &Path) -> Option<String> {
        let plist = app_dir()?.join("Contents").join("Info.plist");
        std::fs::read_to_string(plist)
            .ok()
            .and_then(|text| super::plist_version(&text))
            .or_else(|| super::version_by_running(installed))
    }

    pub fn bundle_plist(version: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>CFBundleExecutable</key><string>local-stt</string>\n  <key>CFBundleIdentifier</key><string>io.github.localstt</string>\n  <key>CFBundleName</key><string>local-stt</string>\n  <key>CFBundleDisplayName</key><string>local-stt</string>\n  <key>CFBundleIconFile</key><string>icon</string>\n  <key>CFBundlePackageType</key><string>APPL</string>\n  <key>CFBundleShortVersionString</key><string>{version}</string>\n  <key>CFBundleVersion</key><string>{version}</string>\n  <key>LSMinimumSystemVersion</key><string>11.0</string>\n  <key>LSUIElement</key><true/>\n  <key>NSHighResolutionCapable</key><true/>\n  <key>NSMicrophoneUsageDescription</key><string>local-stt listens only while you hold your shortcut, and turns your speech into text on this computer. Audio never leaves your device.</string>\n  <key>NSAudioCaptureUsageDescription</key><string>local-stt records what your computer plays only while you take a note of a call, and transcribes it on this computer. Audio is never saved or uploaded.</string>\n</dict>\n</plist>\n"
        )
    }

    /// An existing bundle is ours only if its Info.plist names our identifier.
    pub(super) fn is_ours(app: &Path) -> bool {
        std::fs::read_to_string(app.join("Contents").join("Info.plist"))
            .is_ok_and(|plist| plist.contains("<string>io.github.localstt</string>"))
    }

    pub fn is_ours_install(_installed: &Path) -> bool {
        app_dir().is_some_and(|a| is_ours(&a))
    }

    // A Mac uninstall runs in the terminal that typed it.
    pub fn show_dialog(_message: &str) {}

    // Launched by LaunchServices or launchd (Finder, Spotlight, login item, `open`), the parent is launchd.
    pub fn started_by_a_terminal() -> bool {
        std::os::unix::process::parent_id() != 1
    }

    // The designated requirement permissions are tied to: an ad-hoc copy's is its cdhash, new every build.
    pub fn identity() -> Option<String> {
        app_dir()
            .filter(|a| a.exists())
            .and_then(|a| requirement(&a))
    }

    // `tccutil reset All <bundle id>` (from its man page) clears every privacy decision for this app only.
    pub fn reset_permissions() -> bool {
        // tccutil finds the app through LaunchServices and fails (-10814) for a bundle it has not seen yet.
        if let Some(app) = app_dir().filter(|a| a.exists()) {
            let _ = crate::proc::command(LSREGISTER)
                .arg("-f")
                .arg(&app)
                .output();
        }
        crate::proc::command("/usr/bin/tccutil")
            .args(["reset", "All", "io.github.localstt"])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    // A new instance through LaunchServices, so the update or reinstall asks for permissions as itself.
    pub fn launch_installed(replaces: u32) -> Result<(), String> {
        let app = app_dir().ok_or("HOME is not set")?;
        let status = crate::proc::command("/usr/bin/open")
            .arg("-n")
            .arg("--env")
            .arg(format!("{}={replaces}", crate::instance::REPLACES))
            .arg(&app)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("open exited with {status}"))
        }
    }

    // A changed binary or Info.plist breaks the ad-hoc seal; such a copy is reinstalled, never opened.
    pub fn intact(_installed: &Path) -> bool {
        app_dir().is_some_and(|a| verifies(&a))
    }

    // Through LaunchServices the app is its own process, so macOS shows its name in prompts and indicators.
    pub fn open_app(_installed: &Path) -> Result<(), String> {
        let app = app_dir().ok_or("HOME is not set")?;
        let status = crate::proc::command("/usr/bin/open")
            .arg(&app)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("open exited with {status}"))
        }
    }

    pub fn handed_off_note() -> String {
        "local-stt is running from your Applications folder; look for it in the menu bar. You can close this terminal.".into()
    }

    pub fn install(exe: &Path, source: &str) -> Result<PathBuf, String> {
        let app = app_dir().ok_or("HOME is not set")?;
        if app.exists() && !is_ours(&app) {
            return Err(format!(
                "{} belongs to another app, so it was left alone.",
                app.display()
            ));
        }
        let contents = app.join("Contents");
        let resources = contents.join("Resources");
        std::fs::create_dir_all(&resources)
            .map_err(|e| format!("cannot create {}: {e}", resources.display()))?;
        std::fs::write(
            contents.join("Info.plist"),
            bundle_plist(env!("CARGO_PKG_VERSION")),
        )
        .map_err(|e| format!("cannot write Info.plist: {e}"))?;
        std::fs::write(resources.join("icon.icns"), ICON)
            .map_err(|e| format!("cannot write the app icon: {e}"))?;
        let stamp = resources.join(super::STAMP);
        let seal = shipped_seal(exe);
        // A release binary is already signed for exactly these files, so an extra one breaks its seal.
        let _ = std::fs::remove_file(&stamp);
        let installed = super::copy_binary(exe, &contents.join("MacOS"))?;
        if let Some(seal) = seal {
            let dir = contents.join("_CodeSignature");
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join("CodeResources"), seal))
                .map_err(|e| format!("cannot write the app's signature: {e}"))?;
            if verifies(&app) {
                spotlight(&app);
                return Ok(installed);
            }
            crate::diag::log("install: release signature did not verify, signing ad-hoc");
        }
        // Written before signing, so the seal covers it.
        std::fs::write(&stamp, source).map_err(|e| format!("cannot write the build stamp: {e}"))?;
        // Ad-hoc signing binds Info.plist to the binary so macOS treats it as one app.
        let _ = std::process::Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app)
            .output();
        spotlight(&app);
        Ok(installed)
    }

    // Ask Spotlight to index it now rather than at its next pass.
    fn spotlight(app: &Path) {
        let _ = std::process::Command::new("/usr/bin/mdimport")
            .arg(app)
            .output();
    }

    fn verifies(app: &Path) -> bool {
        crate::proc::command("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app)
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// The bundle seal a certificate-signed release ships beside its binary: `share/local-stt` in
    /// the wheel's environment, `_CodeSignature` in an installed app. None for ad-hoc builds.
    fn shipped_seal(exe: &Path) -> Option<Vec<u8>> {
        let exe = exe.canonicalize().ok()?;
        if !super::signed_by_certificate(requirement(&exe)?.as_str()) {
            return None;
        }
        let root = exe.parent()?.parent()?;
        [
            root.join("share").join("local-stt").join("CodeResources"),
            root.join("_CodeSignature").join("CodeResources"),
        ]
        .iter()
        .find_map(|p| std::fs::read(p).ok())
    }

    fn requirement(path: &Path) -> Option<String> {
        let out = crate::proc::command("/usr/bin/codesign")
            .args(["-d", "-r-"])
            .arg(path)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !text.is_empty()).then_some(text)
    }

    pub fn installed_note(_exe: &Path) -> String {
        "Installed local-stt in your Applications folder; Spotlight can find it.".into()
    }

    pub fn uninstall() -> Result<Vec<String>, String> {
        let app = app_dir().ok_or("HOME is not set")?;
        if !app.exists() {
            return Ok(vec![]);
        }
        if !is_ours(&app) {
            return Ok(vec![format!(
                "{} is not local-stt's, so it was left alone.",
                app.display()
            )]);
        }
        std::fs::remove_dir_all(&app)
            .map_err(|e| format!("cannot remove {}: {e}", app.display()))?;
        Ok(vec![format!("Removed {}.", app.display())])
    }
}

#[cfg(windows)]
mod platform {
    use std::path::{Path, PathBuf};

    fn program_dir() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join("Programs").join("local-stt"))
    }

    fn shortcut() -> Option<PathBuf> {
        let roaming = std::env::var_os("APPDATA")?;
        Some(
            PathBuf::from(roaming)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("local-stt.lnk"),
        )
    }

    pub fn installed_exe() -> Option<PathBuf> {
        program_dir().map(|d| d.join(super::EXE_NAME))
    }

    pub fn installed_version(installed: &Path) -> Option<String> {
        super::version_by_running(installed)
    }

    // Settings > Installed apps lists what has a key here.
    const UNINSTALL_KEY: &str =
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\local-stt";

    fn register_uninstall(target: &Path) -> Result<(), String> {
        for (name, data) in super::uninstall_entry(target, env!("CARGO_PKG_VERSION")) {
            let out = crate::proc::command(crate::autostart::reg())
                .args([
                    "add",
                    UNINSTALL_KEY,
                    "/v",
                    name,
                    "/t",
                    "REG_SZ",
                    "/d",
                    &data,
                    "/f",
                ])
                .output()
                .map_err(|e| format!("cannot run reg: {e}"))?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
        }
        Ok(())
    }

    // False when there was no entry to remove.
    fn unregister_uninstall() -> bool {
        crate::proc::command(crate::autostart::reg())
            .args(["delete", UNINSTALL_KEY, "/f"])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    fn powershell() -> PathBuf {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe")
    }

    // A marker file proves the folder was made by install, so uninstall may remove it.
    const MARKER: &str = ".installed-by-local-stt";

    fn run_powershell(script: &str, env: &[(&str, &Path)]) -> Result<String, String> {
        let mut cmd = crate::proc::command(powershell());
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ]);
        for (key, value) in env {
            cmd.env(key, value);
        }
        let out = cmd
            .output()
            .map_err(|e| format!("cannot run PowerShell: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// The shortcut is ours when it points at our installed exe.
    fn shortcut_is_ours(lnk: &Path, target: &Path) -> bool {
        let script =
            "(New-Object -ComObject WScript.Shell).CreateShortcut($env:LSTT_LNK).TargetPath";
        run_powershell(script, &[("LSTT_LNK", lnk)])
            .is_ok_and(|found| std::path::Path::new(&found) == target)
    }

    pub fn is_ours_install(_installed: &Path) -> bool {
        program_dir().is_some_and(|d| d.join(MARKER).exists())
    }

    // Popup is WScript.Shell's message box; the text goes in by environment so it is never parsed as script.
    pub fn show_dialog(message: &str) {
        let script = "(New-Object -ComObject WScript.Shell).Popup($env:LSTT_MSG, 0, 'local-stt', 48) | Out-Null";
        if run_powershell(script, &[("LSTT_MSG", Path::new(message))]).is_err() {
            crate::diag::log("install: dialog not shown");
        }
    }

    // A Start menu or login launch gets a console of its own; a terminal shares one with the shell.
    pub fn started_by_a_terminal() -> bool {
        crate::output::console_is_shared()
    }

    pub fn intact(_installed: &Path) -> bool {
        true
    }

    // Windows keeps no per-app permission decisions to reset.
    pub fn reset_permissions() -> bool {
        false
    }

    pub fn identity() -> Option<String> {
        None
    }

    pub fn launch_installed(replaces: u32) -> Result<(), String> {
        let exe = installed_exe().ok_or("LOCALAPPDATA is not set")?;
        crate::output::keep_std_handles_private();
        crate::proc::command(exe)
            .env(crate::instance::REPLACES, replaces.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(spawn_error)
    }

    // ERROR_ACCESS_DISABLED_BY_POLICY: AppLocker or WDAC blocks programs in the user's own folders.
    pub(super) fn spawn_error(e: std::io::Error) -> String {
        if e.raw_os_error() == Some(1260) {
            return "a company policy (such as AppLocker) blocks programs in your user folder; ask IT to allow %LOCALAPPDATA%\\Programs\\local-stt\\local-stt.exe".into();
        }
        e.to_string()
    }

    // The installed copy starts with no console, so it does not belong to this terminal.
    pub fn open_app(installed: &Path) -> Result<(), String> {
        crate::output::keep_std_handles_private();
        crate::proc::command(installed)
            .env(super::IN_PROCESS, "1")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(spawn_error)
    }

    pub fn handed_off_note() -> String {
        "local-stt is running from the Start menu copy; look for it in the system tray. You can close this terminal.".into()
    }

    pub fn install(exe: &Path, source: &str) -> Result<PathBuf, String> {
        let dir = program_dir().ok_or("LOCALAPPDATA is not set")?;
        if dir.exists()
            && !dir.join(MARKER).exists()
            && dir.read_dir().is_ok_and(|mut d| d.next().is_some())
        {
            return Err(format!(
                "{} holds files local-stt did not create, so it was left alone.",
                dir.display()
            ));
        }
        let target = super::copy_binary(exe, &dir)?;
        std::fs::write(dir.join(MARKER), b"")
            .map_err(|e| format!("cannot mark the install folder: {e}"))?;
        std::fs::write(dir.join(super::STAMP), source)
            .map_err(|e| format!("cannot write the build stamp: {e}"))?;
        // The app works without it; only the Installed apps list misses out.
        if let Err(e) = register_uninstall(&target) {
            crate::diag::log(&format!("install: Installed apps entry not written: {e}"));
        }
        let lnk = shortcut().ok_or("APPDATA is not set")?;
        if lnk.exists() && !shortcut_is_ours(&lnk, &target) {
            return Ok(target);
        }
        // Paths travel as environment variables, never spliced into the script, so no quoting can break out.
        let script = "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LSTT_LNK); $s.TargetPath = $env:LSTT_TARGET; $s.WorkingDirectory = $env:LSTT_DIR; $s.Description = 'Free, local push-to-talk speech-to-text'; $s.Save()";
        run_powershell(
            script,
            &[
                ("LSTT_LNK", &lnk),
                ("LSTT_TARGET", &target),
                ("LSTT_DIR", &dir),
            ],
        )
        .map_err(|e| format!("cannot create the Start menu shortcut: {e}"))?;
        Ok(target)
    }

    pub fn installed_note(_exe: &Path) -> String {
        "Installed local-stt and added it to the Start menu, so Windows search can find it.".into()
    }

    pub fn uninstall() -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        if unregister_uninstall() {
            notes.push("Removed local-stt from Installed apps.".to_string());
        }
        let target = installed_exe().unwrap_or_default();
        if let Some(lnk) = shortcut().filter(|p| p.exists()) {
            if shortcut_is_ours(&lnk, &target) {
                std::fs::remove_file(&lnk)
                    .map_err(|e| format!("cannot remove {}: {e}", lnk.display()))?;
                notes.push("Removed the Start menu shortcut.".to_string());
            }
        }
        if let Some(dir) = program_dir().filter(|p| p.join(MARKER).exists()) {
            // Windows cannot delete a running program, so the installed copy cannot remove its own folder.
            let running_from_dir = std::env::current_exe()
                .ok()
                .and_then(|e| e.canonicalize().ok())
                .zip(dir.canonicalize().ok())
                .is_some_and(|(exe, d)| exe.starts_with(d));
            if running_from_dir {
                // Let a detached PowerShell remove the folder once this process has exited.
                let script = "Start-Sleep -Seconds 3; Remove-Item -LiteralPath $env:LSTT_DIR -Recurse -Force";
                let spawned = crate::proc::command(powershell())
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        script,
                    ])
                    .env("LSTT_DIR", &dir)
                    .spawn();
                notes.push(match spawned {
                    Ok(_) => format!("{} will be removed in a few seconds.", dir.display()),
                    Err(_) => format!("Close local-stt, then delete {} to finish.", dir.display()),
                });
            } else {
                std::fs::remove_dir_all(&dir)
                    .map_err(|e| format!("cannot remove {}: {e}", dir.display()))?;
                notes.push(format!("Removed {}.", dir.display()));
            }
        }
        Ok(notes)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    use std::path::{Path, PathBuf};

    pub fn installed_exe() -> Option<PathBuf> {
        Some(crate::paths::data_dir().join("bin").join(super::EXE_NAME))
    }

    pub fn installed_version(installed: &Path) -> Option<String> {
        super::version_by_running(installed)
    }

    pub fn started_by_a_terminal() -> bool {
        false
    }

    pub fn is_ours_install(_installed: &Path) -> bool {
        true
    }

    pub fn show_dialog(_message: &str) {}

    pub fn intact(_installed: &Path) -> bool {
        true
    }

    pub fn reset_permissions() -> bool {
        false
    }

    pub fn identity() -> Option<String> {
        None
    }

    pub fn launch_installed(_replaces: u32) -> Result<(), String> {
        Err("not supported here".into())
    }

    pub fn open_app(_installed: &Path) -> Result<(), String> {
        Err("not supported here".into())
    }

    pub fn handed_off_note() -> String {
        String::new()
    }

    pub fn install(exe: &Path, source: &str) -> Result<PathBuf, String> {
        let target = super::copy_binary(exe, &crate::paths::data_dir().join("bin"))?;
        let _ = std::fs::write(target.with_file_name(super::STAMP), source);
        Ok(target)
    }

    pub fn installed_note(exe: &Path) -> String {
        format!("Installed local-stt to {}.", exe.display())
    }

    pub fn uninstall() -> Result<Vec<String>, String> {
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn policy_block_names_the_cause() {
        let shown = platform::spawn_error(std::io::Error::from_raw_os_error(1260));
        assert!(shown.contains("AppLocker"), "{shown}");
        let other = platform::spawn_error(std::io::Error::from_raw_os_error(2));
        assert!(!other.contains("AppLocker"), "{other}");
    }

    #[test]
    fn the_installed_copy_counts_as_this_build_by_its_stamp_or_same_bytes() {
        let root = std::env::temp_dir().join(format!("lstt-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin_dir = if cfg!(target_os = "macos") {
            root.join("App").join("Contents").join("MacOS")
        } else {
            root.join("App")
        };
        std::fs::create_dir_all(&bin_dir).unwrap();
        let installed = bin_dir.join(EXE_NAME);
        std::fs::write(&installed, b"signed copy").unwrap();
        let source = root.join("source-build");
        std::fs::write(&source, b"the build").unwrap();
        assert!(!installed_from(&source, &installed), "no stamp yet");
        let release = root.join("release-build");
        std::fs::write(&release, b"signed copy").unwrap();
        assert!(
            installed_from(&release, &installed),
            "a release copy is the same bytes"
        );
        let stamp = stamp_path(&installed).unwrap();
        std::fs::create_dir_all(stamp.parent().unwrap()).unwrap();
        std::fs::write(&stamp, crate::download::sha256_file(&source).unwrap()).unwrap();
        assert!(installed_from(&source, &installed));
        std::fs::write(&source, b"a newer build").unwrap();
        assert!(
            !installed_from(&source, &installed),
            "a new build reinstalls"
        );
        assert!(
            installed_from(&installed, &installed),
            "the installed copy itself"
        );
        let built_from = crate::download::sha256_file(&source).unwrap();
        std::fs::write(&stamp, &built_from).unwrap();
        assert_eq!(
            kept_stamp(&installed, &installed),
            Some(built_from),
            "reinstalling from the installed copy keeps its build's stamp"
        );
        assert_eq!(
            kept_stamp(&source, &installed),
            None,
            "another build is hashed afresh"
        );
    }

    #[test]
    fn pending_clean_deletes_user_data_but_keeps_models() {
        let d = scratch("pending-clean");
        for f in [
            "config.json",
            "config.json.bak-0.16.0",
            "history.jsonl",
            "insights.json",
            "insights.json.tmp",
            "voice.json",
            "learned.json",
            PENDING,
        ] {
            std::fs::write(d.join(f), "clean").unwrap();
        }
        for dir in ["logs", "diagnostics", "notes", "models"] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
            std::fs::write(d.join(dir).join("f"), "x").unwrap();
        }
        finish_pending_in(&d);
        let left: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["models"], "only models survive a clean reinstall");
        finish_pending_in(&d);
        assert!(
            d.join("models").join("f").exists(),
            "no marker, nothing happens"
        );
    }

    #[test]
    fn pending_reprompt_keeps_data_and_runs_setup_again() {
        let d = scratch("pending-reprompt");
        let cfg = crate::config::Config {
            accessibility_prompted: Some("old-build".into()),
            paste: false,
            setup_done: true,
            user_name: Some("Sam".into()),
            ..Default::default()
        };
        crate::config::save(&d.join("config.json"), &cfg).unwrap();
        for f in ["history.jsonl", "insights.json"] {
            std::fs::write(d.join(f), "kept").unwrap();
        }
        std::fs::write(d.join(PENDING), "reprompt").unwrap();
        finish_pending_in(&d);
        let after = crate::config::load(&d.join("config.json"));
        assert_eq!(after.accessibility_prompted, None);
        assert!(!after.setup_done, "setup opens again");
        assert_eq!(
            after.user_name.as_deref(),
            Some("Sam"),
            "setup starts with the name"
        );
        assert!(!after.paste, "other settings stay");
        for f in ["history.jsonl", "insights.json"] {
            assert_eq!(std::fs::read_to_string(d.join(f)).unwrap(), "kept");
        }
        assert!(!d.join(PENDING).exists());
    }

    #[test]
    fn only_a_certificate_signature_is_kept_as_shipped() {
        assert!(signed_by_certificate(
            "designated => identifier \"io.github.localstt\" and certificate leaf = H\"17de\""
        ));
        assert!(!signed_by_certificate("# designated => cdhash H\"3a8f\""));
    }

    #[test]
    fn only_a_new_identity_over_an_installed_copy_resets_permissions() {
        let adhoc = Some("cdhash H\"3a8f\"");
        assert!(
            identity_changed(adhoc, Some("cdhash H\"77b1\"")),
            "new ad-hoc build"
        );
        assert!(
            identity_changed(adhoc, Some("certificate leaf = H\"9c\"")),
            "first signed build"
        );
        assert!(
            !identity_changed(adhoc, adhoc),
            "same build installed again"
        );
        assert!(!identity_changed(None, adhoc), "first install");
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lstt-inst-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn copy_replaces_older_binary() {
        let d = scratch("copy");
        let exe = d.join("source-bin");
        std::fs::write(&exe, b"v1").unwrap();
        let dest = copy_binary(&exe, &d.join("bin")).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"v1");
        std::fs::write(&exe, b"v2").unwrap();
        assert_eq!(copy_binary(&exe, &d.join("bin")).unwrap(), dest);
        assert_eq!(std::fs::read(&dest).unwrap(), b"v2");
    }

    #[test]
    fn copying_onto_itself_is_a_no_op() {
        let d = scratch("self");
        let dir = d.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        let installed = dir.join(EXE_NAME);
        std::fs::write(&installed, b"same").unwrap();
        assert_eq!(copy_binary(&installed, &dir).unwrap(), installed);
        assert_eq!(std::fs::read(&installed).unwrap(), b"same");
    }

    #[test]
    fn link_is_created_reused_and_removed() {
        let d = scratch("link");
        let target = d.join("installed");
        std::fs::write(&target, b"x").unwrap();
        let bin = d.join("bin");
        let path_env = std::env::join_paths([bin.clone()]).unwrap();
        let first = link_into(&target, &bin, &path_env).unwrap();
        assert!(first.contains("command is at"), "{first}");
        assert!(!first.contains("Add "), "{first}");
        let again = link_into(&target, &bin, &path_env).unwrap();
        assert!(again.contains("command is at"), "{again}");
        assert!(remove_command(&target, &bin).unwrap());
        assert!(!remove_command(&target, &bin).unwrap());
    }

    #[test]
    fn foreign_command_is_never_replaced_or_removed() {
        let d = scratch("foreign");
        let bin = d.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let foreign = bin.join(EXE_NAME);
        std::fs::write(&foreign, b"someone else").unwrap();
        let target = d.join("installed");
        std::fs::write(&target, b"x").unwrap();
        let note = link_into(&target, &bin, std::ffi::OsStr::new("")).unwrap();
        assert!(note.contains("left unchanged"), "{note}");
        assert!(!remove_command(&target, &bin).unwrap());
        assert_eq!(std::fs::read(&foreign).unwrap(), b"someone else");
    }

    #[test]
    fn an_unowned_or_broken_copy_is_never_read_or_run() {
        let boom = || -> Option<String> { panic!("version must not be read") };
        assert_eq!(newer_kept(false, || true, boom, "0.14.0"), None);
        assert_eq!(newer_kept(true, || false, boom, "0.14.0"), None);
        let newer = || Some("0.15.0".to_string());
        assert_eq!(
            newer_kept(true, || true, newer, "0.14.0"),
            Some("0.15.0".to_string())
        );
        assert_eq!(newer_kept(true, || true, newer, "0.15.0"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_hung_version_run_is_killed_at_the_deadline() {
        let started = std::time::Instant::now();
        let mut hung = std::process::Command::new("sh");
        hung.args(["-c", "sleep 30"]);
        let limit = std::time::Duration::from_millis(300);
        assert_eq!(run_with_deadline(hung, limit), None);
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        let mut quick = std::process::Command::new("sh");
        quick.args(["-c", "echo local-stt 0.15.0"]);
        let out = run_with_deadline(quick, std::time::Duration::from_secs(10));
        assert_eq!(out.as_deref().map(str::trim), Some("local-stt 0.15.0"));
        let mut failing = std::process::Command::new("sh");
        failing.args(["-c", "echo local-stt 0.15.0; exit 1"]);
        assert_eq!(
            run_with_deadline(failing, std::time::Duration::from_secs(10)),
            None
        );
    }

    #[test]
    fn only_an_uninstall_with_no_terminal_gets_a_dialog() {
        assert!(failure_needs_dialog(Some("uninstall"), false));
        assert!(!failure_needs_dialog(Some("uninstall"), true));
        assert!(!failure_needs_dialog(Some("install"), false));
        assert!(!failure_needs_dialog(None, false));
    }

    #[test]
    fn missing_path_entry_is_pointed_out() {
        let d = scratch("path");
        let target = d.join("installed");
        std::fs::write(&target, b"x").unwrap();
        let note = link_into(&target, &d.join("bin"), std::ffi::OsStr::new("")).unwrap();
        assert!(note.contains("to your PATH"), "{note}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_a_bundle_with_our_identifier_counts_as_ours() {
        let d = scratch("bundle");
        let ours = d.join("ours.app");
        let foreign = d.join("foreign.app");
        std::fs::create_dir_all(ours.join("Contents")).unwrap();
        std::fs::create_dir_all(foreign.join("Contents")).unwrap();
        std::fs::write(
            ours.join("Contents/Info.plist"),
            platform::bundle_plist("1.0"),
        )
        .unwrap();
        std::fs::write(
            foreign.join("Contents/Info.plist"),
            "<plist><dict><key>CFBundleIdentifier</key><string>com.example.other</string></dict></plist>",
        )
        .unwrap();
        assert!(platform::is_ours(&ours));
        assert!(!platform::is_ours(&foreign));
        assert!(!platform::is_ours(&d.join("missing.app")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn bundle_plist_names_the_app_for_spotlight() {
        let p = platform::bundle_plist("9.9.9");
        for needle in [
            "<key>CFBundleExecutable</key><string>local-stt</string>",
            "<key>CFBundleIdentifier</key><string>io.github.localstt</string>",
            "<key>CFBundleIconFile</key><string>icon</string>",
            "<key>CFBundlePackageType</key><string>APPL</string>",
            "<string>9.9.9</string>",
            "<key>LSUIElement</key><true/>",
            "NSMicrophoneUsageDescription",
            "NSAudioCaptureUsageDescription",
        ] {
            assert!(p.contains(needle), "missing {needle}");
        }
    }

    #[test]
    fn a_newer_installed_copy_is_kept_and_anything_else_is_replaced() {
        let newer = |installed: &str, current: &str| {
            newer_than_current(Some(installed.to_string()), current)
        };
        assert_eq!(newer("0.15.0", "0.14.7").as_deref(), Some("0.15.0"));
        assert_eq!(newer("0.14.10", "0.14.9").as_deref(), Some("0.14.10"));
        assert_eq!(newer("0.14.7", "0.14.7"), None, "same version");
        assert_eq!(newer("0.14.6", "0.14.7"), None, "older");
        assert_eq!(
            newer("0.15.0rc1", "0.14.7"),
            None,
            "a pre-release never wins"
        );
        assert_eq!(
            newer_than_current(None, "0.14.7"),
            None,
            "unreadable version"
        );
    }

    #[test]
    fn the_installed_version_is_read_from_version_output_or_the_plist() {
        assert_eq!(
            version_from_output("local-stt 0.14.7\n").as_deref(),
            Some("0.14.7")
        );
        assert_eq!(version_from_output("local-stt"), None);
        assert_eq!(version_from_output(""), None);
        assert_eq!(version_from_output("usage: local-stt [options]"), None);
        let plist = "<dict>\n  <key>CFBundleShortVersionString</key><string>0.14.7</string>\n  <key>CFBundleVersion</key><string>9</string>\n</dict>";
        assert_eq!(plist_version(plist).as_deref(), Some("0.14.7"));
        let spaced = "<key>CFBundleShortVersionString</key>\n\t<string> 1.2.3 </string>";
        assert_eq!(plist_version(spaced).as_deref(), Some("1.2.3"));
        assert_eq!(
            plist_version("<key>CFBundleVersion</key><string>9</string>"),
            None
        );
        assert_eq!(
            plist_version("<key>CFBundleShortVersionString</key><string>x y</string>"),
            None
        );
    }

    #[test]
    fn the_hand_off_message_says_why_it_kept_the_newer_copy_and_how_to_force_it() {
        let note = newer_installed_note("0.15.0", "0.14.7");
        assert!(note.contains("0.15.0") && note.contains("0.14.7"), "{note}");
        assert!(note.contains("uvx local-stt@0.14.7 install"), "{note}");
        let all = hand_off_message(Some("kept".into()), "opened".into(), Some("hint".into()));
        assert_eq!(all, "kept\nopened\nhint");
        assert_eq!(hand_off_message(None, "opened".into(), None), "opened");
        assert_eq!(
            hand_off_message(None, String::new(), Some("hint".into())),
            "hint"
        );
    }

    #[test]
    fn the_path_hint_shows_only_when_the_folder_is_missing() {
        let bin = Path::new("/home/a/.local/bin");
        let off = std::env::join_paths(["/usr/bin", "/bin"]).unwrap();
        let on = std::env::join_paths(["/usr/bin", "/home/a/.local/bin"]).unwrap();
        let hint = path_hint(bin, &off).unwrap();
        assert!(
            hint.contains("/home/a/.local/bin") && hint.contains("PATH"),
            "{hint}"
        );
        assert_eq!(path_hint(bin, &on), None);
        assert!(path_hint(bin, std::ffi::OsStr::new("")).is_some());
    }

    #[test]
    fn the_installed_apps_entry_carries_what_settings_shows_and_runs() {
        let entry = uninstall_entry(
            Path::new(r"C:\Users\A B\Programs\local-stt\local-stt.exe"),
            "0.14.7",
        );
        let get = |name: &str| {
            entry
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("DisplayName"), Some("local-stt"));
        assert_eq!(get("DisplayVersion"), Some("0.14.7"));
        assert_eq!(get("Publisher"), Some("local-stt contributors"));
        assert_eq!(
            get("DisplayIcon"),
            Some(r"C:\Users\A B\Programs\local-stt\local-stt.exe")
        );
        assert_eq!(
            get("UninstallString"),
            Some(r#""C:\Users\A B\Programs\local-stt\local-stt.exe" uninstall"#),
            "quoted, so a folder with a space still runs"
        );
    }
}
