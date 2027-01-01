//! Dictation history as JSON Lines.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// Names the entry for delete; 0 on entries saved before ids existed, which go by ts_ms.
    #[serde(default)]
    pub id: u64,
    pub ts_ms: u64,
    pub text: String,
    pub duration_ms: u64,
    pub model: String,
    pub ok: bool,
}

// About 2,000 typical dictations; older ones are dropped so the file never grows without bound.
const KEEP_ENTRIES: usize = 2_000;
const TRIM_ABOVE_BYTES: u64 = 1024 * 1024;

// Appends run on the worker while deletes come from the UI; a rewrite must not drop a fresh line.
static FILE: Mutex<()> = Mutex::new(());

fn file_lock() -> std::sync::MutexGuard<'static, ()> {
    FILE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn append(path: &Path, e: &Entry) -> std::io::Result<()> {
    let _guard = file_lock();
    let mut e = e.clone();
    if e.id == 0 {
        e.id = new_id();
    }
    append_line(path, &e)?;
    trim_if_large(path, TRIM_ABOVE_BYTES, KEEP_ENTRIES)
}

#[derive(Deserialize)]
struct Stamp {
    #[serde(default)]
    id: u64,
    ts_ms: u64,
}

// Random below 2^53, so the UI's JavaScript numbers hold it exactly.
fn new_id() -> u64 {
    use std::hash::BuildHasher;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let seed = (crate::app::now_ms(), COUNT.fetch_add(1, Ordering::Relaxed));
    let id = std::collections::hash_map::RandomState::new().hash_one(seed) >> 11;
    id.max(1)
}

/// Removes the entries with these ids (ts_ms for old entries without one) and returns how many went.
pub fn delete(path: &Path, ids: &HashSet<u64>) -> std::io::Result<usize> {
    let _guard = file_lock();
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    // Works on raw lines so a line this build cannot read survives a delete untouched.
    let mut kept = Vec::with_capacity(bytes.len());
    let mut removed = 0;
    for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let chosen = serde_json::from_slice::<Stamp>(line).is_ok_and(|s| {
            let key = if s.id != 0 { s.id } else { s.ts_ms };
            ids.contains(&key)
        });
        if chosen {
            removed += 1;
        } else {
            kept.extend_from_slice(line);
            kept.push(b'\n');
        }
    }
    if removed > 0 {
        replace(path, &kept)?;
    }
    Ok(removed)
}

// Raw lines again, so a line this build cannot read is never dropped for its age.
fn split_expired(bytes: &[u8], cutoff_ms: u64) -> (Vec<u8>, usize) {
    let mut kept = Vec::with_capacity(bytes.len());
    let mut removed = 0;
    for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let old = serde_json::from_slice::<Stamp>(line)
            .is_ok_and(|s| crate::config::is_expired(s.ts_ms, cutoff_ms));
        if old {
            removed += 1;
        } else {
            kept.extend_from_slice(line);
            kept.push(b'\n');
        }
    }
    (kept, removed)
}

fn read_all(path: &Path) -> std::io::Result<Vec<u8>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// How many entries are older than the cutoff, for the confirmation before auto-delete is turned on.
pub fn count_older_than(path: &Path, cutoff_ms: u64) -> std::io::Result<usize> {
    let _guard = file_lock();
    Ok(split_expired(&read_all(path)?, cutoff_ms).1)
}

/// Removes the entries older than the cutoff and returns how many went.
pub fn purge_older_than(path: &Path, cutoff_ms: u64) -> std::io::Result<usize> {
    let _guard = file_lock();
    let (kept, removed) = split_expired(&read_all(path)?, cutoff_ms);
    if removed > 0 {
        replace(path, &kept)?;
    }
    Ok(removed)
}

fn trim_if_large(path: &Path, max_bytes: u64, keep: usize) -> std::io::Result<()> {
    if std::fs::metadata(path)?.len() <= max_bytes {
        return Ok(());
    }
    // Long entries alone pass the size; a tenth of slack keeps the next dictations from rewriting the file each time.
    let lines = read_all(path)?.iter().filter(|b| **b == b'\n').count();
    if lines <= keep + keep / 10 {
        return Ok(());
    }
    let mut newest = read_newest_first(path, keep)?;
    newest.reverse();
    let mut bytes = Vec::new();
    for entry in &newest {
        bytes.extend(serde_json::to_vec(entry).map_err(std::io::Error::other)?);
        bytes.push(b'\n');
    }
    replace(path, &bytes)
}

// Writes a private temp file, flushes it to disk, then swaps it in whole, so a power cut leaves old or new.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp_name);
    let _ = std::fs::remove_file(&tmp);
    let written = write_synced(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
    }
    Ok(())
}

fn write_synced(tmp: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = crate::config::private_options()
        .write(true)
        .create_new(true)
        .open(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn append_line(path: &Path, e: &Entry) -> std::io::Result<()> {
    // serde_json escapes newlines, so one entry is always one line.
    let mut line = serde_json::to_vec(e).map_err(std::io::Error::other)?;
    line.push(b'\n');
    let mut file = crate::config::private_options()
        .append(true)
        .create(true)
        .open(path)?;
    file.write_all(&line)
}

pub fn read_newest_first(path: &Path, limit: usize) -> std::io::Result<Vec<Entry>> {
    newest_first_where(path, limit, |_| true)
}

/// Newest first, up to `limit` of the entries whose text holds `needle` (lowercase), from the whole file.
pub fn search_newest_first(path: &Path, needle: &str, limit: usize) -> std::io::Result<Vec<Entry>> {
    newest_first_where(path, limit, |e| e.text.to_lowercase().contains(needle))
}

fn newest_first_where(
    path: &Path,
    limit: usize,
    keep: impl Fn(&Entry) -> bool,
) -> std::io::Result<Vec<Entry>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    // ponytail: reads the whole file, fine for thousands of entries; seek from the end if it grows.
    let mut entries = Vec::new();
    for line in bytes.split(|b| *b == b'\n').rev() {
        if entries.len() >= limit {
            break;
        }
        if let Ok(entry) = serde_json::from_slice::<Entry>(line) {
            if keep(&entry) {
                entries.push(entry);
            }
        }
    }
    Ok(entries)
}

pub fn clear(path: &Path) -> std::io::Result<()> {
    let _guard = file_lock();
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(n: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lstt-hist-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join("history.jsonl")
    }
    fn e(ts: u64, t: &str) -> Entry {
        Entry {
            id: 0,
            ts_ms: ts,
            text: t.into(),
            duration_ms: 1000,
            model: "small".into(),
            ok: true,
        }
    }
    #[test]
    fn newest_first_and_limit() {
        let p = tmp("order");
        for i in 1..=5 {
            append(&p, &e(i, &format!("t{i}"))).unwrap();
        }
        let r = read_newest_first(&p, 3).unwrap();
        assert_eq!(r.iter().map(|x| x.ts_ms).collect::<Vec<_>>(), vec![5, 4, 3]);
    }
    #[test]
    fn bad_lines_skipped() {
        let p = tmp("bad");
        append(&p, &e(1, "ok")).unwrap();
        writeln!(
            std::fs::OpenOptions::new().append(true).open(&p).unwrap(),
            "garbage"
        )
        .unwrap();
        append(&p, &e(2, "ok2")).unwrap();
        assert_eq!(read_newest_first(&p, 10).unwrap().len(), 2);
    }
    #[test]
    fn text_with_newlines_roundtrips() {
        let p = tmp("nl");
        append(&p, &e(1, "a\nb")).unwrap();
        assert_eq!(read_newest_first(&p, 1).unwrap()[0].text, "a\nb");
    }
    #[test]
    fn missing_file_is_empty() {
        assert!(read_newest_first(&tmp("none"), 10).unwrap().is_empty());
    }
    #[test]
    fn clear_empties() {
        let p = tmp("clr");
        append(&p, &e(1, "x")).unwrap();
        clear(&p).unwrap();
        assert!(read_newest_first(&p, 10).unwrap().is_empty());
    }
    #[test]
    fn large_file_is_trimmed_to_newest() {
        let p = tmp("trim");
        let _ = clear(&p);
        for i in 1..=50 {
            append_line(&p, &e(i, "some dictated text")).unwrap();
        }
        trim_if_large(&p, 100, 10).unwrap();
        let kept = read_newest_first(&p, 100).unwrap();
        assert_eq!(kept.len(), 10);
        assert_eq!(kept[0].ts_ms, 50);
        assert_eq!(kept[9].ts_ms, 41);
    }
    #[test]
    fn a_few_long_entries_are_not_rewritten_after_every_dictation() {
        let p = tmp("long");
        let _ = clear(&p);
        for i in 1..=10 {
            append_line(&p, &e(i, "some dictated text")).unwrap();
        }
        // A rewrite drops a line this build cannot read, so the line shows whether one happened.
        let mut before = b"from a newer version\n".to_vec();
        before.extend(std::fs::read(&p).unwrap());
        std::fs::write(&p, &before).unwrap();
        trim_if_large(&p, 100, 10).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), before);
    }
    #[test]
    fn delete_removes_only_the_chosen_entries() {
        let p = tmp("del");
        let _ = clear(&p);
        for i in 1..=5 {
            append(&p, &e(i, &format!("t{i}"))).unwrap();
        }
        let ids: Vec<u64> = read_newest_first(&p, 10)
            .unwrap()
            .iter()
            .map(|x| x.id)
            .collect();
        // newest first: ids[3] is ts 2, ids[1] is ts 4
        let gone = delete(&p, &HashSet::from([ids[3], ids[1], 99])).unwrap();
        assert_eq!(gone, 2);
        let left = read_newest_first(&p, 10).unwrap();
        assert_eq!(
            left.iter().map(|x| x.ts_ms).collect::<Vec<_>>(),
            vec![5, 3, 1]
        );
        append(&p, &e(6, "after")).unwrap();
        assert_eq!(read_newest_first(&p, 1).unwrap()[0].text, "after");
    }
    #[test]
    fn delete_keeps_lines_it_cannot_read() {
        let p = tmp("del-keep");
        let _ = clear(&p);
        append(&p, &e(1, "a")).unwrap();
        writeln!(
            std::fs::OpenOptions::new().append(true).open(&p).unwrap(),
            "{{\"torn"
        )
        .unwrap();
        append(&p, &e(2, "b")).unwrap();
        let first = read_newest_first(&p, 10).unwrap()[1].id;
        assert_eq!(delete(&p, &HashSet::from([first])).unwrap(), 1);
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains("{\"torn"), "{raw}");
        assert_eq!(read_newest_first(&p, 10).unwrap().len(), 1);
    }
    #[test]
    fn same_millisecond_entries_keep_their_time_and_get_their_own_ids() {
        let p = tmp("uniq");
        let _ = clear(&p);
        append(&p, &e(500, "a")).unwrap();
        append(&p, &e(500, "b")).unwrap();
        let both = read_newest_first(&p, 10).unwrap();
        assert!(both
            .iter()
            .all(|x| x.ts_ms == 500 && x.id > 0 && x.id < (1 << 53)));
        assert_ne!(both[0].id, both[1].id);
        assert_eq!(delete(&p, &HashSet::from([both[0].id])).unwrap(), 1);
        assert_eq!(read_newest_first(&p, 10).unwrap()[0].text, "a");
    }
    #[test]
    fn old_entries_without_an_id_are_deleted_by_time() {
        let p = tmp("legacy");
        let _ = clear(&p);
        std::fs::write(
            &p,
            "{\"ts_ms\":7,\"text\":\"old\",\"duration_ms\":1,\"model\":\"m\",\"ok\":true}\n",
        )
        .unwrap();
        assert_eq!(read_newest_first(&p, 1).unwrap()[0].id, 0);
        assert_eq!(delete(&p, &HashSet::from([7])).unwrap(), 1);
    }
    #[test]
    fn delete_on_missing_file_is_zero() {
        assert_eq!(delete(&tmp("del-none"), &HashSet::from([1])).unwrap(), 0);
    }
    #[test]
    fn purge_drops_only_entries_older_than_the_cutoff() {
        let p = tmp("purge");
        let _ = clear(&p);
        for ts in [100, 200, 300] {
            append(&p, &e(ts, "x")).unwrap();
        }
        assert_eq!(count_older_than(&p, 250).unwrap(), 2);
        assert_eq!(purge_older_than(&p, 250).unwrap(), 2);
        let left = read_newest_first(&p, 10).unwrap();
        assert_eq!(left.iter().map(|x| x.ts_ms).collect::<Vec<_>>(), vec![300]);
        assert_eq!(purge_older_than(&p, 250).unwrap(), 0);
    }
    #[test]
    fn purge_keeps_unreadable_lines_and_handles_a_missing_file() {
        let p = tmp("purge-keep");
        let _ = clear(&p);
        std::fs::write(
            &p,
            "{\"torn\n{\"ts_ms\":5,\"text\":\"old\",\"duration_ms\":1,\"model\":\"m\",\"ok\":true}\n",
        )
        .unwrap();
        assert_eq!(purge_older_than(&p, 100).unwrap(), 1);
        assert!(std::fs::read_to_string(&p).unwrap().contains("{\"torn"));
        assert_eq!(purge_older_than(&tmp("purge-none"), 100).unwrap(), 0);
    }
    #[test]
    fn replace_leaves_no_temp_file_behind() {
        let p = tmp("replace");
        replace(&p, b"one").unwrap();
        replace(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert!(!p.with_extension("jsonl.tmp").exists());
    }
    #[cfg(unix)]
    #[test]
    fn history_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let p = tmp("perm");
        let _ = clear(&p);
        append(&p, &e(1, "x")).unwrap();
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    #[test]
    fn search_reaches_past_the_newest_entries_and_ignores_case() {
        let p = tmp("search");
        let _ = clear(&p);
        append(&p, &e(1, "The Budget meeting moved")).unwrap();
        for i in 2..=40 {
            append(&p, &e(i, "something else entirely")).unwrap();
        }
        append(&p, &e(41, "Budget again")).unwrap();
        let hits = search_newest_first(&p, "budget", 10).unwrap();
        assert_eq!(
            hits.iter().map(|x| x.ts_ms).collect::<Vec<_>>(),
            vec![41, 1]
        );
        assert!(read_newest_first(&p, 10)
            .unwrap()
            .iter()
            .all(|x| x.ts_ms > 1));
        assert_eq!(search_newest_first(&p, "budget", 1).unwrap().len(), 1);
        assert!(search_newest_first(&p, "nothing like it", 10)
            .unwrap()
            .is_empty());
        assert!(search_newest_first(&tmp("search-none"), "x", 10)
            .unwrap()
            .is_empty());
    }
}
