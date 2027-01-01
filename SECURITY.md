# Security Policy

## Supported versions

Only the latest release receives security fixes.

## Reporting a vulnerability

Please report vulnerabilities privately through
[GitHub private vulnerability reporting](https://github.com/mariadb-RupeshBiswas/local-stt/security/advisories/new).
Do not open a public issue for a security problem.

You can expect an acknowledgement within 7 days. Please include the version, your OS,
steps to reproduce and the impact you see.

## What the app can access

| Resource | Why | When |
|---|---|---|
| System audio (what the computer plays) | Transcribe the other side of a call as Others | Only between New Note and Stop; never written to disk |
| Microphone | Record your speech | Only while the push-to-talk shortcut is held, or between the two presses of the hands-free shortcut (or a double tap and the next tap of push-to-talk, when Double-tap to keep listening is on); with Double-tap on, a short tap keeps the microphone open for about half a second more, and that audio is discarded unless a second tap follows; and for 2 seconds when you click Test Microphone in setup (nothing kept but whether it heard you) |
| Keyboard events | Detect the shortcut | Always while running; only the keys currently held are kept in memory to match the shortcut, never recorded, stored or sent. Three keys are held back from the focused app: the hands-free key (Space by default) and the Edit selection key, each only while its exact modifiers are down, and Esc, only while a recording or an Edit selection instruction is spoken (Esc then cancels it; Esc pressed with Cmd or Ctrl+Shift held, unless those are our own shortcut's keys, always reaches the system; once the rewrite is under way Esc still stops it but also reaches the app) |
| Synthetic paste keystroke | Type the text for you | After each dictation, when Paste is on |
| The text box a dictation was pasted into (Learn from my fixes, on by default) | After a paste, local-stt reads that one box's text every half second (macOS Accessibility, Windows UI Automation), to see which pasted words you fix. Read only: nothing is typed and no app's accessibility setting is changed, though a browser may build its accessibility tree when asked, as it does for any assistive tool. Never a password field (checked before every read; a box that cannot say is treated as one), a terminal app on its list (such as Terminal, iTerm2 and Windows Terminal) or local-stt's own window; a box over 20,000 characters is dropped at the first read. The text stays in memory and is dropped when the watch ends; only a fixed word pair that sounds like a mishearing is kept, in `learned.json` in the app data folder (readable only by your user, never logged or put in a report, which shows only how many there are). Off deletes `learned.json` | From the paste for up to 90 s, with English output only, ending early when you send the message, move to another box or app, or start another dictation or edit |
| Synthetic Return keystroke | Press Return once after the paste, to send a message | When a dictation ends with "press enter" or "send it", Settings > Say "press enter" to send is on (default off) and the paste went through |
| Edit selection (off until you set its shortcut) | A synthetic Cmd+C / Ctrl+C reads the selected text through the clipboard, the summary model rewrites it in memory, and a paste puts the rewrite over it. Text on your clipboard and its formatting (HTML) are put back after, only while the clipboard still holds what local-stt put there (a copy you make meanwhile is kept) and never when it could not be read; an image or file on it is not (the clipboard ends empty). If another app is in front when the rewrite is ready, it is left on the clipboard and not pasted. The copy of the selection is made by the focused app, not marked private, so a clipboard manager or Windows clipboard history may keep it. local-stt itself never writes the spoken instruction, the selection or the rewrite to disk, History, Insights or the log (the log keeps event names only, such as "edit selection: rewritten and pasted"). The shortcut itself is saved in settings. While its exact modifiers are down, its key is held back from the focused app, including its auto-repeats and key-up | Only while you hold the Edit selection shortcut and until the rewrite is pasted |
| Clipboard (write, marked private) | Hand over the text; clipboard managers, Windows clipboard history and cloud clipboard skip it. macOS Universal Clipboard may still share it with your own nearby devices when Handoff is on | After each dictation, and when you choose Copy or Paste Last Dictation in the tray menu |
| Clipboard (read) | Keep your previous clipboard text and its formatting (HTML) in memory, to put it back 1.5 s after the paste; never stored or logged | Only when Restore clipboard is on |
| Network | Download a model from `huggingface.co/ggerganov/whisper.cpp` (the whisper.cpp author's repository) over HTTPS | First run and when you choose another model |
| Network | Download the voice model for telling speakers apart from `github.com/k2-fsa/sherpa-onnx` releases over HTTPS, checked against a pinned SHA-256 (Mac with Apple silicon and Windows x64) | Once, the first time you start a note |
| Network | Download a summary model you chose in the Model tab from its maker's Hugging Face page (`huggingface.co/ibm-granite` or `huggingface.co/google`) over HTTPS, checked against a pinned SHA-256 | Only when you click Download in the Model tab's Summary model section |
| Your web browser | Open a model's Hugging Face page or the release notes; the app builds the address, the page never passes one | Only when you click View on Hugging Face or Release Notes |
| Network | Ask `pypi.org` for the latest version number (nothing else is sent) | 30 s after start, then once a day; Settings > Check automatically turns it off. Also when you click Check for Updates or Reinstall |
| Running uv | Install a newer release you chose to install | Only when you click Install and Restart |
| Files in the app data folder | Settings (including the optional name you give in setup and your Words list of replacements and vocabulary, never logged or put in a report), history, models | Always; created readable only by your user |
| Settings backups | `config.json.bak`, the last settings file that loaded, and `config.json.bak-<version>`, the file as an older version left it, a copy written on the first save after a version change, to put back by hand before going back to that version (the three newest kept). Same content as Settings, name and Words list included; readable only by your user; a clean reinstall deletes them | `.bak` at each start; `.bak-<version>` once per version change |
| Auto-delete | Settings > General > Keep dictation history and Settings > Notes > Keep notes (Forever by default) delete dictations and finished notes older than 1 year, 90, 30 or 7 days; before a shorter choice is saved the app counts what it will delete and asks | When you choose a shorter time, and each time local-stt starts |
| Install locations | `~/Applications/local-stt.app` and `~/.local/bin/local-stt` (macOS); `%LOCALAPPDATA%\Programs\local-stt`, a Start menu shortcut and `~\.local\bin\local-stt.cmd` (Windows) | When you install, or the first time you start it from a terminal; uninstall removes exactly these and never a file it did not create |
| Troubleshooting log | App events such as starts, errors, timings and paste results in `logs/` inside the app data folder, never dictated text, audio, keys, clipboard contents or device names; home folder and user name masked; two files of 512 KB at most | While running, when Troubleshooting log is on (default); off deletes it |
| Error output | This run's stderr in `logs/stderr.log`, so a native crash's reason survives a launch from Finder, the Start menu or login | Same as the log |
| macOS crash reports | Reads local-stt's own `.ips` files in `~/Library/Logs/DiagnosticReports` and keeps only the cause and crashed thread | Only when you export a report |
| Diagnostic report | A text file in `diagnostics/` inside the app data folder, the five newest kept; never sent anywhere | Only when you click Export Report or run `local-stt diagnostics` |
| Insights | `insights.json` in the app data folder: words, dictations and seconds per day, words by hour, the streak, and (with Word insights on) counts for the 200 words you use most, and (with App insights on) words per app you dictated into, by app name only (at most 50 apps); never sentences or window titles. Readable only by your user | After each dictation; Reset Insights deletes it, Word insights off deletes the word counts, App insights off deletes the app counts |
| Notes | One file per note in `notes/` inside the app data folder (lines appended while recording, tidied on Stop, plus the folder name you file it in), readable only by your user; delete removes the file | From New Note until you delete it, or until Settings > Notes > Keep notes ages it out (Forever by default) |
| Call participant names and active speaker | Read from Zoom's video tiles and participants panel (macOS Accessibility, Windows UI Automation), and from the Google Meet, Teams or Slack huddle page, while a note records (who is talking every second, names every 5 s). For Meet, Teams and Slack, local-stt switches on that app's accessibility tree once (the setting screen readers use). Kept in memory until Stop, then only the other people's names are saved in that note; never logged | Only while a note records |
| Zoom window pixels (only with Read Zoom's speaking border on, off by default) | A capture of the Zoom meeting window once a second while a note records, from which only a thin strip around each video tile is checked for Zoom's green speaking border. Held in memory for that check and dropped at once; never saved, sent or logged. On a Mac it needs Screen Recording | Only while a note records and the switch is on |
| Apps using the microphone | Which apps are recording from a microphone, read from Core Audio's process list (macOS) or the privacy settings' microphone records in your registry (Windows), and for a browser the window titles, to spot Google Meet or Teams. Only app names are used, and never stored except a log line such as "call detected: Zoom"; no audio is read | Every 3 s while the app runs and Settings > Notes > Detect calls is on (default) |
| Note summaries | Written by a local language model from the note's text, saved into that note's file; the model reads the transcript as data, its reply is held to a fixed JSON shape, and an action item counts only if the line it cites exists | Only when you click Summarize |
| Voice fingerprints | A list of numbers per line from the call, in memory only, to tell voices apart at Stop; never written to disk, never kept between notes | While a note records (Mac with Apple silicon and Windows x64) |
| Your voice fingerprint | `voice.json` in the app data folder: a running average of your own voice as 192 numbers and a count, never audio, never anyone else's voice; readable only by your user; discarded if the voice model changes | After each dictation once the voice model exists, when Learn my voice is on (default, Mac with Apple silicon and Windows x64); off deletes it |
| Keyboard shortcut check (macOS) | Reads `~/Library/Preferences/com.apple.symbolichotkeys.plist` to warn when your shortcut matches one macOS already uses; nothing is stored | When you set or check a shortcut |
| Permission reset (macOS) | `tccutil reset All io.github.localstt` clears local-stt's own privacy entries, never another app's, so macOS asks again | When you click Reinstall or run `local-stt reinstall`, or when an install replaces a copy macOS sees as a different app |
| Login item | `~/Library/LaunchAgents/io.github.localstt.plist` (macOS) or a `HKCU\...\Run` value (Windows) | Only when Start at login is on |
| Installed apps entry (Windows) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\local-stt` with the name, version, publisher, icon and the uninstall command, so local-stt appears in Settings > Installed apps; removed by uninstall | Written at install |

The app sends no telemetry and no crash reports, and has no account.

Started from a terminal, local-stt opens its installed copy only if that copy was made from the
same build and, on macOS, its code signature still verifies; otherwise it reinstalls first.

macOS releases are signed with local-stt's own self-signed certificate (its SHA-1 is in
`dev/macos-signing-cert.sha1`), so macOS keeps your permissions across updates. Your Mac is never
asked to trust that certificate, and Apple does not vouch for it: it proves that later releases come
from the same key, not who holds it. The private key exists only as a secret of the GitHub release
environment, and a release fails rather than ship an app without it; the publish step also stops
unless the macOS wheel it uploads is the signed one. Builds you make yourself are
signed ad-hoc on your Mac.

## Supply chain

- Every GitHub Action is pinned to a full commit SHA; Dependabot keeps pins current.
- Workflows run with read-only tokens; write scopes exist only on the jobs that need them.
- `cargo deny` checks advisories, licenses and crate sources on every pull request.
- CodeQL and zizmor scan the code and the workflows.
- The Model provenance workflow rebuilds each catalog model from OpenAI's own checkpoint (whose
  SHA-256 is in OpenAI's download URL) with whisper.cpp's converter and quantizer, and requires the
  SHA-256 pinned in `src/models.rs`; only the quantizer version number in the header may differ.
  Models come only from that list, never from a URL a user types.
- Release wheels are published with PyPI Trusted Publishing (no stored tokens) and carry
  build provenance attestations.
- `sonora` (echo cancellation, BSD-3-Clause) is the one crate from a single maintainer, a one-time owner exception: pinned to an exact version, no build script, no network or process code (checked before adding).
- whisper.cpp is vendored as a git submodule pinned to a release commit; `build.rs` compiles its main source with a few edits, listed there, that reuse one encoder pass and count passes for a test; llama.cpp is vendored at a commit whose ggml is identical, so one ggml is linked.
- sherpa-onnx's prebuilt static library (with ONNX Runtime) is fetched by `build.rs` from its GitHub release and checked against a pinned SHA-256 before it is linked.
- Models are pinned by SHA-256, verified on download and again the first time they load in each run.
- Each app window can call only the commands it needs (Tauri capabilities); the recording pill can only read state.
