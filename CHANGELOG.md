# Changelog

All notable changes to this project are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the
project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.19.1] - 2027-01-02

Hear the start sound, then speak: it now plays once the microphone is really listening.

![Before, the start sound played at the key press and the microphone listened about 0.2 seconds later. Now the microphone listens first, then the sound plays.](https://mariadb-rupeshbiswas.github.io/local-stt/site/whats-new/start-sound.svg)

### Changed

- **No more lost first word.** The sound used to play as you pressed the shortcut, but the microphone needed
  about 0.2 seconds more to open. In a test with 60 short recordings, losing that moment got 22% of the words
  wrong instead of 6%.

- **The sound itself is never typed.** The microphone can hear it from your speakers. local-stt knows its own
  sound, so a press without any words still ends as "No speech heard".

### Under the hood

- The speech tests on GitHub's Mac run on its processor, because its virtual graphics chip needs about a minute
  per pass. Two of them still run on the graphics chip.

- Release pages on GitHub no longer break every line in the middle, and each has a title that says what it brings.

## [0.19.0] - 2027-01-01

Much faster dictation, above all on Windows. The text stays the same, only the waiting gets shorter.

| Until your text appears | Before | Now |
| --- | --- | --- |
| Mac (M4 Pro), a short sentence, Whisper Medium | 0.80 s | **0.45 s** |
| Mac (M4 Pro), a minute and a half, Whisper Medium | about 4 s | **0.8 s** |
| Windows without a graphics chip, 11 seconds, Whisper Base | 11.3 s | **1.0 to 1.5 s** |
| Windows without a graphics chip, 11 seconds, Whisper Small | 46 s | **4.0 to 5.8 s** |

### Faster

- **Windows runs at full speed.** Earlier Windows versions were compiled without optimization, a mistake in our
  build. The build now stops if that ever happens again. Note summaries come from the same corrected build.

- **Auto-detect reads your audio once.** With Spoken language on Auto-detect (the default), Whisper read the
  audio twice: once to find the language, once to write the text. Now one pass does both.

- **Long dictations are transcribed while you speak.** Each finished 30 seconds is done early, so letting go
  waits only for the last part. Nothing extra is recorded, and cancelling drops what was done early.

### Clearer messages

![Four messages on the pill: Still transcribing, Mic not connected, No sound, and Done but not saved to History.](https://mariadb-rupeshbiswas.github.io/local-stt/site/whats-new/pill-messages.png)

- **Pressed too early?** The pill says "Still transcribing", with the error sound. Before, nothing happened and
  your next sentence was lost.

- **Microphone trouble names the next step.** A denied or unplugged microphone no longer ends as "Microphone
  unavailable", and one that gives no sound at all is no longer called "No speech heard".

- **Nothing fails silently.** A setting or shortcut that cannot be saved (full disk, locked file) goes back to
  what it was and says so. A dictation that cannot be added to History says so on the pill.

- **Windows 11 hides new tray icons.** The setup now says where to look: under the ^ arrow by the clock.

### Fixed

- A cancelled recording left the hidden pill drawing its level and timer until the next dictation.

- With a few very long dictations, the whole History file was written again after every dictation.

- **Mac:** when Accessibility is switched off while local-stt runs, its keyboard listener stops within a few
  seconds, until you allow it again. A recording in progress ends and keeps its words.

- **Windows:** the paste keystroke carries the scan code that remote desktops and virtual machines read.

### Under the hood

- GitHub checks whose Mac job never got a machine are started again. The package check that depends on that job
  is red too, and the re-run workflow took it for a real failure.

## [0.18.1] - 2026-12-28

### Changed

- whisper.cpp 1.9.6 (was 1.9.5) and llama.cpp 1.0.0 (was 0.6.0), moved together: llama.cpp 1.0.0 is the
  newest commit whose ggml is the same as whisper.cpp 1.9.6's.
- CI waits for fewer macOS runners, which GitHub runs short of: a pull request needs one (the Mac
  wheel smoke test now runs in the macOS job), and a merge to main or a release skips the heavy
  jobs when the pull request already passed them on the exact same tree within a day. Jobs that
  never got a runner are re-run up to the 8th attempt.
- Dev: the Learn from my fixes reader probe (`cargo test --lib learn::macos -- --ignored`) connects to
  the window server first, as the app does. Run from a terminal it read no focused box anywhere, because
  a bare process gets "cannot complete" from the system-wide Accessibility element.

### Fixed

- Windows: the native C++ code is built with stack unwinding (`/EHs`), which the build had dropped. With
  whisper.cpp 1.9.6, a graphics card that cannot run the model left a lock held, and the next model load
  that asked for the card never finished.

## [0.18.0] - 2026-12-23

### Added

- Learn from my fixes (Settings > Words, on by default): after a dictation is pasted, local-stt
  watches that text box for up to 90 seconds. When you fix a name or term it misheard, such as
  "cooper netties" to "Kubernetes", the same way in two dictations, it learns the fix and writes
  it right from then on; a fix made of everyday words takes three. Swapping one word for an
  everyday word ("their" and "there"), rewording and grammar endings (-s, -ed, -ing) are never
  learned. English output only. Learned fixes are listed under the Words settings, each with a
  trash button that forgets it, and fixing what a learned rule wrote takes it back; neither is
  learned again. Your own replacement for the same words always wins, and one everyday word
  ("right") is never rewritten everywhere. Read only: nothing is typed, password fields and the
  terminal apps on its list (such as Terminal, iTerm2 and Windows Terminal) are never read, very
  long documents are dropped, and only the word pair is kept. Turning it off deletes what it
  learned. It works where an app shows its text box to Accessibility, as native apps do; browsers
  and Electron apps vary, and an app that keeps its text hidden is skipped.

## [0.17.0] - 2026-12-22

### Added

- Edit selection by voice: select text in any app, hold the new Edit selection shortcut (off
  until you set it in Settings, next to the dictation shortcuts) and say an instruction such as
  "make this friendlier" or "turn this into bullets". The downloaded summary model rewrites the
  selection on your computer and pastes it over it, so the app's Undo brings the original back.
  The pill shows Listening, then Rewriting. Up to 4,000 characters; without a summary model the
  setting says so and links to the Model tab. Nothing is saved to History or the log, and the
  clipboard's text and formatting (HTML) are put back afterwards.
  Esc stops it at any stage. The clipboard is put back only while it still holds what
  local-stt put there, and never after a failed read. A rewrite is pasted only if the same app
  is still in front, otherwise it stays on the clipboard (press Cmd+V / Ctrl+V). A slow app's
  late copy is waited for. A single line copied with its line break (what VS Code, JetBrains and
  Sublime copy with no selection) counts as no selection. The Edit shortcut cannot start another
  shortcut's combo, and its key repeats never reach the app.
- Spoken commands (Settings, on by default): say "new line" or "new paragraph" for a break, and
  "scratch that" to drop the sentence (or the clause after a comma) before it. A command counts
  only as its own clause, so "add a new line of products" stays text. English output only; notes
  are never edited.
- Say "press enter" to send (Settings, off by default): a dictation that ends with "press enter" or
  "send it" as its own sentence is pasted without those words, then Return is pressed once. After a
  comma or a list number it stays text, and nothing is pressed when the paste did not happen.
- Double-tap to keep listening (Settings, off by default): tap push-to-talk twice within half a
  second to keep listening hands-free, and tap it once more to stop.
- Tray menu: Copy Last Dictation and Paste Last Dictation put your newest saved dictation on the
  clipboard or paste it into the focused app. Both are greyed out when History is off or empty, and
  the menu never shows the words. They do nothing while a dictation is recording or transcribing.
  On Windows, Paste Last Dictation copies and asks you to press Ctrl+V, because the tray menu
  leaves focus on local-stt's own window.
- **Mute my mic** on a running note: your side of the note goes silent (the microphone keeps
  running, so echo cancellation still works) while the call side keeps recording. The button
  reads **Unmute** and a "Mic muted" tag shows while muted; each new note starts unmuted.
- "Call ended. Stop note?" prompt: while a note records, the call toast asks once when the call app
  lets go of the microphone and the call is quiet for 5 seconds, or ("All quiet. Stop note?") when
  both sides are quiet for a minute. **Stop note** stops it, **Keep recording** puts the prompt away; the note never stops
  on its own. It follows the Detect calls switch.
- Insights "Your 2026 in words": from 1 December to 31 January, a recap of the year that is ending
  (words, dictations, active days, best month, best day, longest streak, time saved, top app when
  App insights is on) with a bar per month. Built from the counts Insights already keeps.
- Whisper Large v3 Turbo (547 MB): OpenAI's faster cut of Large v3, with a small loss in accuracy
  and the same 16 GB RAM and GPU needs. It transcribes but does not translate, so it is never Recommended and,
  with English output on, the Model tab marks it "Not for translation". Also
  `local-stt fetch-model large-v3-turbo`; the provenance check rebuilds it from OpenAI's checkpoint.
- Settings > Output > **Use the built-in microphone** (off by default): with Microphone on System default, records from the computer's own microphone instead of a Bluetooth headset.
- Settings > General > **Keep dictation history** and Settings > Notes > **Keep notes**: Forever (default), 1 year, 90, 30 or 7 days. A shorter choice counts what it will delete and asks first; older items go at once and each time local-stt starts.
- The first settings save after a version change keeps a copy of the old file as `config.json.bak-<version>` (the three newest kept), to copy back over `config.json` before going back to that version.
- A recording whose microphone delivers only digital silence for 1.5 s (muted or dead input) shows
  "No sound from the microphone" once, then the pill goes back to Recording.

### Changed

- Settings are saved durably (written to a temporary file, flushed, renamed, folder flushed), and from this version on, keys or values a newer version wrote are kept when this one saves.
- A broken settings file no longer replaces a `config.json.bak` that still loads.
- A clean reinstall also deletes the `config.json.bak-<version>` copies.
- The prompt-echo check also drops whole Words list entries said in list order with gaps
  ("Kubernetes, Orchid") or looped ("Orchid, Orchid, Orchid"). Dictating one entry is still kept.
- macOS: Accessibility is watched for the whole session. Taking it away shows the tray problem
  instead of a shortcut that silently stops working; allowing it again restarts the shortcut.
- Notes: a segment that cannot be transcribed is logged (the cause only), and the note says so
  once, after the third.
- Restore clipboard waits 1.5 s instead of 0.4 s, so slow apps (Electron, remote desktop) read the
  dictation before the old clipboard comes back, and a rich copy keeps its formatting (HTML).
- A dictation that only repeats your vocabulary list is transcribed again without the list,
  instead of being dropped. Live text still drops it.
- A model file that fails its checksum is deleted, so the Model tab offers the download again.
- The troubleshooting log records how long the microphone took to open, and a settings save that
  fails.
- Esc that cancels a recording no longer also reaches the app you are in; at any other time Esc
  passes through as usual.

### Fixed

- A note saved by a newer version (with a status this one does not know) now loads and lists instead of being skipped, and is never rewritten.
- Dictations over 30 seconds are transcribed in pieces cut at their quietest moment in the last 6
  seconds of each 30-second window, so a window edge no longer falls mid-word and drops speech.
- macOS: paste works on keyboard layouts that move V, such as Dvorak; it presses the key that
  types v in your current layout.
- Windows: the paste waits for you to let go of the shortcut's keys (up to 1.5 s), so Ctrl+V no
  longer arrives with Alt or Shift still held, and the keyboard hook ignores the paste's own keys.
- Chrome and other Chromium browsers get their accessibility mode switched back off after a
  note that read names from Google Meet or Teams in the browser.

## [0.16.0] - 2026-12-21

### Added

- Note folders: file a note in a folder from the note's Folder box (existing folders are offered as
  you type), and pick a folder chip above the Notes list to see only its notes.
- Insights month recap: words, active days, best day, speed and time saved this month, with the
  change against last month, plus a calendar of the last 26 weeks shaded by words per day.
- Insights "Where you dictate": the five apps you dictate into most, by words. Only app names are
  kept; the App insights switch turns it off and deletes the counts.
- Whisper Base (56 MB), a smaller model for older or low-memory PCs: it needs 2 GB RAM and runs
  faster on a slow processor, at some cost in accuracy. Pick it in the Model tab or with
  `local-stt fetch-model base`.
- The app icon at the top of the README.

### Changed

- Live text pauses on computers where speech runs slower than the live-text cadence (mostly
  older PCs with no usable GPU), so the pasted text no longer waits for a preview to finish.
  It pauses after passes take over 3 s per 30 s of audio (one slow pass on a computer without a
  usable GPU, two in a row with one), Settings says so, and it comes back once dictation runs
  faster. A computer with a usable GPU keeps live text from the start.
- Setup recommends a model by speed on a computer without a usable GPU: Base with fewer than 8
  CPU threads, Small with 8 or more. Larger models stay available; with a GPU the largest model
  that fits is still recommended.

### Fixed

- Running the unit tests no longer writes lines into the app's own troubleshooting log.

## [0.15.0] - 2026-12-21

### Added

- Words list (Settings): "heard -> write" replacements fix names and terms Whisper keeps getting
  wrong, and a vocabulary list gives Whisper spelling hints. Replacements are case-insensitive and
  whole-word; a transcript that only repeats the vocabulary is dropped instead of pasted. Both lists
  stay out of logs and the diagnostic report (only their counts appear).
- Cancel a model download (Model tab, summary models, setup) and Stop a running summary. A stopped
  download keeps its partial file and resumes where it left off.
- Search covers the whole note transcript, not just the title, with a snippet of the match, and
  History search covers every saved dictation, not only the newest 500.
- Windows: local-stt appears in Settings > Installed apps, with an Uninstall button (quit local-stt from the tray first).
- A What's new page on the website, with an Atom feed.

### Changed

- Losing the microphone mid-dictation now transcribes what was already said (about 1 s of speech
  or more) and puts it on the clipboard to paste, instead of discarding it.
- A clip with only a click or a breath (under about 120 ms of speech) says "No speech heard" instead of
  pasting a made-up phrase.
- A failed model download shows a plain reason and next step instead of curl's error text, and
  retries up to 3 times when it can resume. README lists the hosts to allow behind a firewall.
- A busy clipboard is retried; if copying still fails, the text is saved in History.
- macOS notes: when the default output device changes mid-call (AirPods, a dock), the call side
  reopens on the new device, and a headset that is also the output no longer records your own mic
  as the call. A capture that stays lost shows a notice.
- Running `uvx local-stt` no longer replaces a newer installed copy with an older one.
- Uninstall refuses while the app is running, and the PATH hint shows on first install when needed.
- Accessibility: focus stays put when a panel refreshes, History and Notes show a Try again state
  when they cannot load, result counts are announced, Windows High Contrast is supported, and the
  call toast has a solid background and readable button on Windows.

## [0.14.7] - 2026-12-21

### Changed

- Tauri 2.13.1 and tauri-build 2.8.1, sha2 0.11.3, cc 1.14.0. The tray icon uses
  `icon_templated`, which replaces the deprecated `icon_as_template`.
- windows 0.101 and windows-sys 0.101 (Windows only). `BSTR` no longer implements `Display`, so
  meeting call names read the element name and class through `BSTR::display`.
- CI: cargo-deny-action 2.1.5, setup-uv 10.4.2, CodeQL action 4.39.6, zizmor-action 0.9.2; UI
  checks on playwright-core 1.66.0.

### Security

- serde_json 1.0.157 for RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659; serde
  1.0.230 and pin-project-lite 0.2.19 replace yanked releases. The weekly cargo-deny run on
  `main` failed on these since 4 Dec 2026.

## [0.14.6] - 2026-11-30

### Changed

- Tauri 2.12.7 and tauri-build 2.7.6 (bug-fix releases), and cc 1.11.3.
- CI: cargo-deny-action 2.1.3, setup-uv 10.4.0, CodeQL action 4.39.4; UI checks on
  playwright-core 1.65.1.

## [0.14.5] - 2026-11-27

### Added

- CI: a weekly security audit (Mondays, and on demand) re-checks `Cargo.lock` with cargo-deny and
  the UI test lockfile with `npm audit`, so advisories published after a merge still surface.
- CI: the same weekly run opens one issue when whisper.cpp publishes a release newer than the
  pinned submodule, as the reminder to bump whisper.cpp and llama.cpp together.

### Changed

- CI: Dependabot no longer bumps the whisper.cpp and llama.cpp submodules. It could only move them
  to branch heads, which broke the build whenever llama.cpp needed a newer ggml than whisper.cpp's
  release ships; both now move together by hand on each whisper.cpp release.

### Security

- `url` 2.5.9 (with `form_urlencoded` 1.2.3) for RUSTSEC-2026-0592: `Url::origin()` could overflow
  the stack on a deeply nested `blob:` URL. cargo-deny failed on it for every branch.
- `cookie` 0.18.3 (via Tauri) for RUSTSEC-2026-0594: private cookie nonces could repeat in a
  process that forks. The weekly cargo-deny audit failed on it.

## [0.14.4] - 2026-10-23

### Changed

- Windows: the data folder moves from `%APPDATA%` (Roaming) to `%LOCALAPPDATA%`, so models and
  private notes are no longer copied to a file server by roaming profiles or FSLogix. A start
  with no other copy running moves it in one step; until then the app keeps using Roaming.

## [0.14.3] - 2026-10-23

### Fixed

- Windows: dictating into a window that runs as administrator no longer fails silently. The text stays
  on the clipboard and the pill says to press Ctrl+V; a failed paste on Windows no longer mentions Accessibility.
- A failed paste keeps the text on the clipboard even with "restore clipboard" on.
- Windows: a model download that stops on a certificate revocation error (CRYPT_E_NO_REVOCATION_CHECK or
  CRYPT_E_REVOCATION_OFFLINE) retries once ignoring an unreachable revocation server; the pinned address list
  and the SHA-256 check still apply.
- A model download that fails on the network keeps what it fetched and resumes next time; a checksum
  mismatch still deletes it.
- A microphone that disappears during a recording (for example a Bluetooth headset switching profile)
  stops the recording with a message instead of transcribing silence.

## [0.14.2] - 2026-10-23

### Fixed

- Windows: a graphics chip whose Vulkan driver ggml cannot run (for example one without 16-bit
  storage) no longer stops dictation. The model loads on the CPU instead, the log says so, and
  the diagnostic report shows the CPU.
- The 0.14.1 changelog heading, which kept that version's GitHub release from being made.

### Changed

- CI runs the engine tests on Windows against SwiftShader, a software Vulkan device, to prove
  that fallback.

## [0.14.1] - 2026-10-23

### Fixed

- Notes: lines you say while Zoom shows you muted stay out of the note, since the call never
  heard them. A notice says so the first time. It needs your name in setup or Zoom's participant
  list read, and keeps every line when your tile is not on screen.

## [0.14.0] - 2026-10-23

### Added

- Windows: speech runs on the graphics chip through Vulkan when the PC has a GPU driver for it
  (Intel, AMD or NVIDIA), and on the CPU as before when it does not. The diagnostic report shows
  "GPU: ... (used)" when it is in use, and the log names the engine at each start.
- Windows: Settings > Troubleshooting > Use the graphics chip turns this off, for a GPU driver
  that crashes or garbles speech. It applies after a restart.
- Setup asks two questions on a page of their own: start local-stt at login, and name who is
  talking in calls (with what it reads, that the Zoom border pixels are never saved, and, on a
  Mac, the Screen & System Audio Recording request). Start at login left the Recommended and
  Customize lists.
- Setup's checks add the graphics chip (which GPU runs speech, or the processor), flag a
  processor that lacks needed instructions, and on Windows explain a microphone blocked in
  privacy settings.
- Diagnostic report: a Speech engine section (GPU or CPU, threads, missing processor
  instructions, AC or battery power) and a Dictation speed section (seconds of work per second of
  speech, median and worst, and how long dictations waited before work started).
- Troubleshooting log: each dictation records how long it waited, how many cores were busy, and
  the power source; each start records the power source. Windows shows the processor's full name.

### Fixed

- Windows: AltGr (Right Alt on many European keyboards) no longer starts a recording. Windows
  sends a fake Left Ctrl with AltGr, which matched the default Ctrl + Alt shortcut.
- Windows: the shortcut no longer stops working after locking the PC (Win + L), Ctrl + Alt + Del
  or a UAC prompt. Keys released there are now noticed.
- Windows: the keyboard hook runs at raised priority, so Windows does not drop it while
  transcription keeps the CPU busy.
- Windows: a CPU without AVX2, FMA, F16C or BMI2 now gets a clear message instead of a silent crash
  when the model loads.
- Windows: when privacy settings block the microphone, local-stt says so instead of "No speech heard".
- Windows: when a company policy such as AppLocker blocks the installed app, the terminal says so.

### Changed

- Windows: Whisper Medium no longer needs 8 CPU threads when a GPU is in use. Whisper Large v3
  stays Mac only until it is measured on Windows GPUs.

### Security

- The Windows build loads the Vulkan loader from System32 only, and starts without it. The build
  installs the LunarG Vulkan SDK at a pinned version and refuses a download whose SHA256 differs.

## [0.13.4] - 2026-10-23

### Fixed

- Windows: dictation could take minutes, or never finish. A likely cause is Windows power
  throttling (EcoQoS), which can move a background app onto slow, low-power cores; local-stt
  now opts out at start. The troubleshooting log records the outcome and the thread count of
  each transcription.

## [0.13.3] - 2026-10-23

### Fixed

- Export Report now shows the report's full path under the button, with a Show in Finder (or
  Show in Explorer) button to open it again, in case the folder window does not come to the
  front. `local-stt diagnostics` opens the folder too and prints the full path.
- Windows clipboard library clipboard-win 5.4.1 to 5.4.3: earlier versions were withdrawn upstream,
  and 5.4.3 bounds-checks HTML read from the clipboard instead of an unchecked copy.

## [0.13.2] - 2026-10-22

### Added

- Notes: copy just the summary (button beside Summarize Again) or just the transcript (button
  beside the new Transcript heading). The note's own copy button still copies everything.

## [0.13.1] - 2026-10-22

### Added

- A shortcut the system also uses gets a warning under its field and a banner, with what the
  system uses it for and how to free it. macOS: Spotlight, input source switching, screenshots,
  the emoji viewer, lock screen and app switching, plus anything set in System Settings > Keyboard >
  Keyboard Shortcuts (turning one off there clears the warning). Windows: input language and layout
  switching, voice dictation, lock, screenshots and window switching. Shortcuts other apps take
  cannot be seen.

## [0.13.0] - 2026-10-22

### Added

- macOS: when the Fn (Globe) key switches the keyboard language, which happens by default once
  two keyboard layouts are on, an Fn shortcut stops working. local-stt now spots this during setup
  and any time after, and shows a banner, a setup card and a Settings > General row with the fix
  (Keyboard > Press Globe key to > Do Nothing) and a button that opens Keyboard settings.

### Changed

- README and package description now mention meeting notes, so people searching for local
  meeting transcription find local-stt. The README no longer says local-stt is missing from PyPI.
- A one-page website at https://mariadb-rupeshbiswas.github.io/local-stt/ (GitHub Pages from `docs/`), linked from the README, with the social preview image and a sitemap.
- README links and images use full GitHub URLs, so they work on the PyPI page too; a PyPI
  version badge sits beside the others.
- GitHub releases are titled from the merge commit and carry that version's CHANGELOG section
  (`dev/release-notes.sh`), instead of "See CHANGELOG.md".
- A merge to main that only touches Markdown or `docs/` no longer re-runs CI and CodeQL; pull
  requests still run everything, and a release still runs the full suite first.
- A pull request that only touches Markdown or `docs/` skips the build and test jobs; the
  required checks report as skipped, which counts as passed. CodeQL skips such PRs too.

### Fixed

- The voice integration tests take turns loading the voice model. Run side by side, two loads
  aborted the test run about one time in five (sherpa-onnx threw across the C boundary). The
  app loads the model once, on one thread.

## [0.12.3] - 2026-10-15

### Fixed

- Long calls no longer split one person into many speakers. Single lines from one person on a
  call often sound less alike than the 0.55 cut, so a 65-minute call made 15 groups for 3 people.
  Groups now also join when their averaged voices agree (0.70), and when the call app showed how
  many people were there, groups past that count plus one are merged down. On a simulated drifting
  call, groups fell from 13 to 24 to at most 4, with no two people ever merged.

## [0.12.2] - 2026-10-15

### Fixed

- A person whose voice split into several groups (a long call through Zoom's audio does this)
  now shows as one speaker once the groups are named the same; a live call had Simon and Naman
  each split in two.
- During a note, a minute of Zoom tiles with nobody marked talking (gallery view or someone
  sharing) shows a one-time hint to turn on Read Zoom's speaking border.

## [0.12.1] - 2026-10-15

### Fixed

- Speaker view with the thumbnails floated out of the meeting window (Zoom's strip, also the
  layout used while someone shares) now names the talker from the big tile, without the speaking
  border setting. On a live five-person call the big tile matched the border reading 24 of 24 times.
- `local-stt call-names` says whether the talker came from the tiles or the speaking border, and
  that a person can show twice (big tile plus strip).

## [0.12.0] - 2026-10-15

### Added

- Read Zoom's speaking border (Settings > Notes, off by default): in gallery, multi-speaker and
  the screen-share panel Zoom marks the talker only with a green border. With this on, local-stt
  checks a thin strip around each video tile once a second and names the one tile that is lit,
  so lines get names live in those views too. On a Mac it needs Screen Recording, asked when the
  switch is turned on; on Windows it needs nothing extra. The pixels are read in memory and never
  saved. Windows support is not yet tried in a real call.

## [0.11.3] - 2026-10-15

### Added

- Names appear while the call runs: each line from the call shows who the call app had on screen
  talking as it was said (Zoom Speaker view, the minimized meeting, Meet, Teams, Slack). Stop
  still settles the names for the whole note.

## [0.11.2] - 2026-10-15

### Added

- Notes read Zoom's own talker labels: a tile marked "active speaker" (in any view, including
  gallery) and the "Talking: Name" line of the minimized meeting's mini window.
- Windows now reads Zoom tile names and the talker, and the Meet, Teams and Slack huddle tiles,
  through UI Automation, like the Mac. Untested in a real call.

### Fixed

- The first "call detected" toast after starting the app could open empty: its window is now
  made at start, so it is ready when a call begins.

## [0.11.1] - 2026-10-15

### Added

- Notes also name a voice from the conversation: when someone says "Hello, Gaurav." or "What do
  you think, Gaurav?" and the next voice answers, or a voice introduces itself ("this is Priya"),
  that voice gets the name after two such cues. Only names the call app listed count, so someone
  merely talked about is never assigned. This fills in names in Zoom's gallery view and full
  screen, where Zoom shows no talker.

## [0.11.0] - 2026-10-15

### Added

- Notes name each speaker from Zoom: local-stt reads the names on Zoom's video tiles (no
  Participants panel needed) and, every second, who Zoom shows talking in Speaker view or in the
  mini window of a minimized meeting. At Stop each voice takes the name Zoom showed while it
  talked, when one name clearly wins. A full-screen meeting behind another app cannot be read, so
  a one-time hint asks for a window instead.
- On a Mac the same naming works for Google Meet (Chrome, Edge, Brave, Arc), Microsoft Teams and
  Slack huddles, read from the page each app shows. They rely on the class names those apps ship
  today and are not yet tested in a real call; please open an issue if one stops naming speakers.
- Call detection: when Zoom, Microsoft Teams, Slack, Webex or FaceTime (or a browser window
  showing Google Meet or Microsoft Teams) starts using the microphone and no note is recording, a
  small toast at the bottom of the screen offers **Start note**. One toast per call, hidden after
  20 s unless the pointer rests on it. Only app names are read and logged; nothing is recorded
  until you click Start note. Settings > Notes > Detect calls (on by default) turns it off.

- THIRD_PARTY_NOTICES.md lists every bundled component's licence and ships in the wheel next to
  LICENSE.

### Changed

- Summaries use at most 4 CPU threads: the model runs on the GPU, and more threads only heated the
  computer without finishing sooner.

## [0.10.0] - 2026-10-14

### Added

- Echo cancellation in notes: the call's sound is taken out of your microphone before it is
  transcribed, so laptop speakers no longer repeat the other side's words under your name. It is
  WebRTC's AEC3 through the pure-Rust `sonora` crate, with the call audio as the reference.
  Settings > Notes > Echo cancellation turns it off.

## [0.9.0] - 2026-10-14

### Added

- Notes can be summarized on this computer: an overview, what each person said, and the action
  items with their owner and the moment they were said. The Model tab gains a Summary model
  section with two optional models and recommends one for this computer: Granite 4.0 Micro
  (IBM, 2.1 GB) or Gemma 4 E4B (Google, 5.2 GB, recommended with 16 GB of memory and a GPU it
  can use). Each is downloaded from its maker's Hugging Face page and checked against a pinned
  SHA-256. Summaries are off by default: a Summaries switch in the Model tab turns them on, and
  downloading a model does too.
- Settings > Appearance: System, Light or Dark for the app's window, shown as small window
  pictures like the macOS picker. System follows the OS, as before.
- Windows: notes tell the call's voices apart and Learn my voice works, as on the Mac. The voice
  library is sherpa-onnx's Windows build, pinned by checksum like the Mac one.
- Notes read who is in a Zoom call from Zoom's participants panel (macOS through Accessibility,
  Windows through UI Automation). Zoom does not tell other apps who is speaking, so a one-to-one
  call names the other voice on its own; in a group call the names are offered as one-click
  choices for each speaker. Names stay in memory until Stop and only the other people's names are
  kept in the note. `local-stt call-names` shows what is read, for checking.

## [0.8.0] - 2026-10-14

### Added

- Learn my voice (Mac with Apple silicon, on by default, Settings > General): your own voice
  fingerprint is learned from your dictations and kept in `voice.json` on this computer, readable
  only by you. Notes use it to tell a person in the room from you, giving them a Speaker label
  instead of Me. Only numbers are kept, never audio, and never anyone else's voice. Off deletes
  the file.

### Fixed

- Notes split one call into dozens of speakers (Speaker 3 to Speaker 51 for three people), because
  every short "yeah" or "okay" got a voice of its own. Speakers now come from lines of 3 seconds
  or more; shorter lines join the closest voice, and a voice heard in only one line joins the
  closest speaker.
- Notes recorded on laptop speakers repeated the other side's words under your name. Echo is now
  cut out of your lines even when it sits next to your own words or spans two of their lines.

## [0.7.1] - 2026-10-13

### Fixed

- Notes kept only your microphone once Bluetooth headphones (AirPods) switched to call mode,
  because the change of sample rate ended the call audio stream. A stream the device ends is
  now opened again within a second and the note carries on.

### Changed

- Notes show the name you gave in setup instead of "Me".

## [0.7.0] - 2026-10-12

### Added

- Notes (Mac with Apple silicon): the call's voices are told apart. At Stop, Others becomes
  Speaker 1, Speaker 2 and so on, which you can name. A voice fingerprint per line stays in
  memory until Stop and is never saved; the 28 MB voice model downloads once, checked against
  a pinned SHA-256.

## [0.6.0] - 2026-10-12

### Added

- Notes: name the speakers. Type a name next to Me or Others above the transcript and every
  line, and the copied note, uses it; clear it to go back. Works while recording too.

## [0.5.0] - 2026-10-12

### Added

- CI rebuilds each speech model from OpenAI's own Whisper checkpoint and checks it is the exact
  file the app downloads, apart from a version number in its header.
- The pill names the model in use ("Whisper Medium") under "Recording" and "Transcribing".
- After an update, the new version opens its window with confetti and "Updated to local-stt ...",
  with What's New and Close. No confetti when Reduce Motion is on.

### Changed

- Release Notes opens this version's notes when no newer version is known, not the list of
  releases.

## [0.4.1] - 2026-10-12

### Fixed

- macOS: the 0.4.0 wheel on PyPI was a plain build, not the one signed with the release
  certificate, so installing it resets permissions. Skip 0.4.0: updating from 0.3.0 to 0.4.1
  keeps them; from 0.4.0 they are asked for once more.
- Releases publish only the signed macOS wheel and the Windows wheel, and stop if the macOS
  wheel is not the signed one.

## [0.4.0] - 2026-10-12

### Added

- Model tab: each model shows its SHA-256 checksum and a View on Hugging Face button, so you
  can check the file the app downloads against its source.
- Model tab: Delete removes a downloaded model you no longer use and frees its disk space; the
  model in use is kept.

## [0.3.0] - 2026-10-12

### Added

- macOS: releases are signed with local-stt's own certificate, so permissions stay allowed
  across updates, as with Zoom or Wispr Flow. Updating to 0.3.0 asks for them one last time.

### Changed

- Releases build the wheels while the full CI runs on the merge commit, about 6 minutes
  faster; nothing is published until both pass.
- macOS: Reinstall opens setup again after resetting permissions, so you can allow the
  microphone and Accessibility in one place; your name, settings, history and insights stay.

### Fixed

- macOS: after an update, Accessibility read "Not allowed" and the shortcut did nothing, though
  local-stt's switch was still on. macOS ties permissions to how each build is signed, and every
  build was a new app to it. Installing a build that macOS sees as new now resets local-stt's
  stale permissions and opens setup again (name, microphone test, Accessibility, model), keeping
  your settings, history, notes and insights.

### Security

- The macOS signing key lives only in the GitHub release environment; a release without it fails
  instead of shipping an ad-hoc app. Every pull request checks the signing path with a throwaway
  certificate.

## [0.2.0] - 2026-10-12

### Added

- While you talk, the pill follows focus: switch to a window on another screen and the pill
  (and the live text) moves there within a third of a second. A pill you dragged stays put
  until focus changes screen.
- Insights: an info button next to Freezes explains how freezes are earned and used, the
  countdown reads "+1 freeze after 3 more active workdays", and full freezes say so.

### Fixed

- macOS: the pill showed on another screen while you dictated into local-stt's own window,
  such as setup's Try it box, because the app's own windows never counted as focused.

## [0.1.1] - 2026-10-12

### Fixed

- `local-stt uninstall` reports only what was there: no login-item line when start at login
  was off, no "settings are kept" line when there is no data folder, and a plain "nothing to
  remove" on a clean machine.

## [0.1.0] - 2026-10-11

### Added

- Push-to-talk dictation for macOS and Windows with a configurable shortcut
  (default Fn + Shift on macOS, Ctrl + Alt on Windows), Esc to cancel.
- Local speech recognition with whisper.cpp compiled in; English output by default with
  optional keep-spoken-language mode.
- Model picker with hardware check (RAM, CPU, GPU, free disk): Whisper Small (default),
  Medium and Large v3, downloaded on demand and verified by SHA-256.
- Glass recording pill with live microphone level, three styles (Pill, Waveform, Minimal),
  drag anywhere on any monitor with edge and corner snapping, reduced-motion support.
- Main window with searchable history, model tab and settings.
- Clipboard copy and automatic paste, optional clipboard restore, start and stop sounds.
- CLI: `doctor` (hardware report), `fetch-model`, `install`, `uninstall`, `check-update`,
  `demo` (a scripted tour with sample data), `--autostart on|off`.
- Hands-free shortcut: press once to start listening and again to stop, set in Settings
  next to Push to talk (adding its extra key while holding push to talk switches over).
  Hands-free can be turned off.
- Install row in Settings (Applications or Start menu, plus the `local-stt` terminal command),
  and a notice when turning on Start at login installs the app first.
- Smart formatting setting: spoken lists ("point one ... point two", "number one ...",
  "first, ... second, ...", "the first point is ...") become a numbered list, "uh", "um" and
  "er" are removed, and spacing is fixed before pasting. Markers count mid-sentence too, unless
  they follow words like "this", "my" or "at"; "point one is how ..." lists "How ..."; "to
  points" before a two-item list reads "two points"; a closing remark stays out of the last item.
  Forms can mix ("first point ... point two ... number three"), and a bare "So" or "Okay"
  before the list is dropped.
- Live transcription popover above the pill (below it near the top of the screen) that shows
  your latest words while you speak, with a Live transcription setting.
- Update banner at the top of the main window (Install and Restart, Release Notes, Later,
  Skip This Version), plus Check for Updates and Check automatically in Settings.
- Daily update check against PyPI (can be turned off), shown as a tray menu item, never a pop-up.
- Windows end-to-end CI job: installs the wheel, checks the Start menu shortcut and terminal
  command, downloads the model, holds Ctrl + Alt and checks the pill appears, then uninstalls.
- Meeting notes: a Notes tab that records your microphone as Me and system audio as Others,
  transcribes both locally while the call runs, and tidies the transcript on Stop. Notes list
  with search, rename, copy and select-to-delete; a one-time consent reminder with a line to
  paste in the meeting chat; a Notes state on the pill; New Note and Stop Notes in the tray.
  Audio is never saved. macOS 14.6+ or Windows 10/11.
- Insights tab: a workday streak (weekends never count or break it) with streak freezes (5 to
  start, one more per 10 active workdays, 10 at most, spent automatically), words today, this
  week and in all, speaking speed and estimated time saved, words by hour, the nouns and verbs
  you use most (English, approximate, can be turned off), and word milestones. Totals only,
  never sentences; Reset Insights deletes them.
- Troubleshooting: a local event log (no words, audio, keys or device names; home folder and
  user name masked), error output kept for launches outside a terminal, and Export Report in
  Settings or `local-stt diagnostics`, a plain-text report with app, system, settings, macOS
  crash summaries and recent logs, saved locally and shown in Finder or Explorer.
- History select mode: Select, then pick dictations with checkboxes (a whole day at once,
  Shift-click for a run, Select All, Cmd or Ctrl + A) and delete just those.
- First-run setup: an optional name, a live system check (computer, model fit, microphones,
  permissions, model download with real progress), Recommended or Customize, a microphone test
  and Accessibility step, and a first dictation to try. Skippable at every step; Run Setup Again
  in Settings. People updating from an earlier version are not sent through it.
- Settings > General > Accessibility (macOS): shows whether the shortcut and paste are
  allowed, with Open Settings and a tip for a switch that stayed on from an older copy.
- Reinstall in Settings > Troubleshooting and `local-stt reinstall [--clean]`: installs again
  (the newest version when one is out), resets local-stt's macOS permissions, reopens, and can
  also delete settings, history, notes, insights and logs. Models stay.
- Hardened CI: pinned actions, cargo-deny, CodeQL, zizmor, headless UI checks, gated
  Trusted Publishing release flow with provenance.
- Releases publish on merge: when main carries a version that is neither tagged nor on PyPI,
  `release.yml` runs the full CI on that commit, builds the wheels, publishes to PyPI after your
  approval, then tags the commit `v<version>` and creates the GitHub release. CI checks on every
  pull request that `Cargo.toml`, `Cargo.lock` and `pyproject.toml` carry the same version.

### Fixed

- Quitting no longer aborts with a Metal assertion: the speech engine is freed before exit.
- Words from consecutive speech segments no longer run together ("hereSo").
- A transcript of only "uh" or "um" is reported as no speech instead of pasting nothing.
- Check for Updates stays in its Checking state until the check itself answers.
- The live popover's "Formats on paste" tag starts correct when the output is not English.
- History rewrites are flushed to disk before they replace the file, and keep lines they cannot read.
- The demo shows a sample machine on the Model tab and holds each state while it is captured.
- Windows: launching from the Start menu or at login no longer leaves a console window open.
- Started from a terminal (`uvx local-stt` or `local-stt`), the app installs or refreshes its
  standalone copy and opens that instead: macOS asks for permissions as local-stt, not as the
  terminal, and closing the terminal no longer quits it. Opening it again shows its window.
- Windows: background tools (download, update check, Start at login, install) no longer open console windows.
- The pill shows on the screen you are typing on (the focused window's screen, or the pointer's
  when no window has focus), keeping its spot in proportion when it was placed on another screen.
- Install and Restart starts the new version reliably: it waits for the old copy to quit instead of handing back to it.
- macOS: the Accessibility prompt shows once per build instead of at every start, and the
  shortcut starts working once Accessibility is allowed, without restarting the app.
- The main window reads the app's state off the window thread, so listing microphones and
  checking start at login (reg.exe on Windows) never hold up the window.
- Smart formatting no longer crashes on list items holding characters such as "€" or "ë"
  ("5€ is the budget", "Zoë books the room"). Markers with nothing after them ("point one,
  point two") stay as spoken, and a period after a marker ("Point one. Buy milk.") no longer
  pastes a stray dot.
- Windows exe file properties take their version from `Cargo.toml`, like `local-stt --version`.

### Security

- Clipboard writes are marked private (skipped by clipboard managers, Windows clipboard
  history and cloud clipboard).
- Models are re-verified against their pinned checksum when first loaded.
- Each window can call only the commands it needs.
- History is capped at 2,000 entries and deleted when history is turned off.
- README screenshots are captured window by window (never a screen region), land in a
  gitignored review folder, and are stripped of PNG metadata; a check rejects metadata chunks.
