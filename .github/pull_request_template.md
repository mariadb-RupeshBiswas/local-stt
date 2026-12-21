## What and why

<!-- One or two lines. Link the issue if there is one. -->

## Checks

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] UI change: `cd dev/ui-tests && npm ci --ignore-scripts && npm test`
- [ ] Workflow change: `uvx zizmor .github/workflows`
- [ ] Tests added or updated for new behaviour
- [ ] UI change: before and after screenshots attached
- [ ] No new network calls, telemetry, or storage of audio or keystrokes
- [ ] `CHANGELOG.md` updated under Unreleased
