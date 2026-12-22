//! Local clean-up of a transcript before it is pasted: spoken list markers, fillers, spacing, the user's words list.

use crate::config::WordReplacement;

const FILLERS: &[&str] = &["uh", "uhh", "um", "umm", "uhm", "er", "erm", "hmm"];

/// English output gets every rule; other languages only get spacing fixes, since "um" or "point" mean other things there.
pub fn tidy_for(text: &str, english: bool) -> String {
    if english {
        tidy(text)
    } else {
        fix_spacing(text).trim().to_string()
    }
}

/// Applies every rule; text with nothing to fix comes back unchanged apart from trimming.
pub fn tidy(text: &str) -> String {
    let without_fillers = remove_fillers(text);
    let spaced = fix_spacing(&without_fillers);
    let listed = numbered_points(&spaced);
    let trimmed = listed.trim();
    // Only re-capitalise when a leading filler was removed; "iPhone works" must stay as spoken.
    if starts_with_filler(text) {
        capitalize_first(trimmed)
    } else {
        trimmed.to_string()
    }
}

fn starts_with_filler(text: &str) -> bool {
    words(text)
        .first()
        .is_some_and(|w| FILLERS.contains(&text[w.start..w.end].to_lowercase().as_str()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Word {
    start: usize,
    end: usize,
}

fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let part_of_word = c.is_alphanumeric() || c == '\'';
        match (part_of_word, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(Word { start: s, end: i });
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(Word {
            start: s,
            end: text.len(),
        });
    }
    out
}

fn remove_fillers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for w in words(text) {
        let word = text[w.start..w.end].to_lowercase();
        if !FILLERS.contains(&word.as_str()) {
            continue;
        }
        out.push_str(&text[last..w.start]);
        // Swallow the comma that usually follows a spoken filler.
        let mut end = w.end;
        if text[end..].starts_with(',') {
            end += 1;
        }
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

fn fix_spacing(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        // " ," and " ." left behind by removed words.
        if (c == ',' || c == '.') && out.ends_with(' ') {
            out.pop();
        }
        if c == ',' && out.ends_with(',') {
            continue;
        }
        out.push(c);
        // "here.So" becomes "here. So"; "1.5" and "U.S." are left alone.
        let next = chars.get(i + 1).copied();
        let prev = if i > 0 {
            chars.get(i - 1).copied()
        } else {
            None
        };
        if matches!(c, '.' | '!' | '?')
            && next.is_some_and(char::is_uppercase)
            && prev.is_some_and(char::is_lowercase)
        {
            out.push(' ');
        }
    }
    out
}

#[derive(Debug)]
struct Marker {
    start: usize,
    end: usize,
}

#[derive(Clone, Copy)]
enum Kind {
    /// "point one", "point number 2"
    Point,
    /// "number one"
    Number,
    /// "first,", "secondly", "the third point"
    Ordinal,
}

const ORDINALS: [&str; 10] = [
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
];
const LIST_NOUNS: &[&str] = &[
    "point",
    "points",
    "thing",
    "things",
    "step",
    "steps",
    "item",
    "items",
    "question",
    "questions",
    "reason",
    "reasons",
    "idea",
    "ideas",
    "option",
    "options",
    "issue",
    "issues",
];
// After these, "point one" and "number two" are ordinary words ("at this point one...", "my number one priority").
const NOT_A_LIST_AFTER: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "your", "our", "their", "his", "her",
    "its", "at", "of", "on", "in", "to", "which", "what", "some", "any", "every", "each", "no",
    "per", "by", "from",
];

const LEAD_INS: &[&str] = &["so", "okay", "ok", "alright", "right", "well", "now"];

fn lower(text: &str, w: Word) -> String {
    text[w.start..w.end].to_lowercase()
}

fn exact_number(word: &str) -> Option<u32> {
    match word {
        "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        "eight" => Some(8),
        "nine" => Some(9),
        "ten" => Some(10),
        _ => word.parse::<u32>().ok().filter(|n| (1..=99).contains(n)),
    }
}

// Speech recognisers hear "two" as "to" and "four" as "for"; trusted only where that number is due.
fn heard_as(word: &str, expected: u32) -> bool {
    matches!(
        (word, expected),
        ("to" | "too", 2) | ("for", 4) | ("won", 1)
    )
}

// A marker word is a list marker at a clause start, or anywhere not after "the", "this", "my"...
fn list_position(text: &str, ws: &[Word], i: usize) -> bool {
    clause_start(text, ws, i) || !NOT_A_LIST_AFTER.contains(&lower(text, ws[i - 1]).as_str())
}

/// The marker of `kind` at word `i` if it carries the `expected` number.
fn marker_at(text: &str, ws: &[Word], i: usize, kind: Kind, expected: u32) -> Option<Marker> {
    let word = lower(text, ws[i]);
    match kind {
        Kind::Point | Kind::Number => {
            let lead = if matches!(kind, Kind::Point) {
                "point"
            } else {
                "number"
            };
            if word != lead {
                return None;
            }
            let mut j = i + 1;
            if matches!(kind, Kind::Point) && ws.get(j).is_some_and(|w| lower(text, *w) == "number")
            {
                j += 1;
            }
            let n = lower(text, *ws.get(j)?);
            let at_clause = clause_start(text, ws, i);
            let fits = exact_number(&n) == Some(expected) || (at_clause && heard_as(&n, expected));
            (fits && list_position(text, ws, i)).then(|| Marker {
                start: ws[i].start,
                end: ws[j].end,
            })
        }
        Kind::Ordinal => {
            let want = ORDINALS.get(expected as usize - 1)?;
            let after = &text[ws[i].end..];
            // "the second point is ..." names its list noun, so it counts anywhere.
            if word == *want
                && ws
                    .get(i + 1)
                    .is_some_and(|w| LIST_NOUNS.contains(&lower(text, *w).as_str()))
            {
                let start = if i > 0 && lower(text, ws[i - 1]) == "the" {
                    ws[i - 1].start
                } else {
                    ws[i].start
                };
                return Some(Marker {
                    start,
                    end: ws[i + 1].end,
                });
            }
            if !clause_start(text, ws, i) {
                return None;
            }
            if word == format!("{want}ly") {
                return Some(Marker {
                    start: ws[i].start,
                    end: ws[i].end,
                });
            }
            // A bare "First," needs its comma or colon; "first of all" is a marker too.
            if word == *want {
                if after.starts_with([',', ':']) {
                    return Some(Marker {
                        start: ws[i].start,
                        end: ws[i].end,
                    });
                }
                let of_all = ws
                    .get(i + 1)
                    .zip(ws.get(i + 2))
                    .filter(|(a, b)| lower(text, **a) == "of" && lower(text, **b) == "all");
                if let Some((_, all)) = of_all {
                    return Some(Marker {
                        start: ws[i].start,
                        end: all.end,
                    });
                }
            }
            None
        }
    }
}

// People mix forms ("first point ... point two"), so each number may come in any of them.
fn find_markers(text: &str, ws: &[Word]) -> Vec<Marker> {
    let mut markers: Vec<Marker> = Vec::new();
    let mut i = 0;
    while i < ws.len() {
        let expected = markers.len() as u32 + 1;
        let found = [Kind::Point, Kind::Number, Kind::Ordinal]
            .into_iter()
            .find_map(|kind| marker_at(text, ws, i, kind, expected));
        match found {
            Some(m) => {
                i = ws.iter().position(|w| w.start >= m.end).unwrap_or(ws.len());
                markers.push(m);
            }
            None => i += 1,
        }
    }
    markers
}

/// Spoken lists ("point one ... point two", "number one ...", "first, ... second, ...") become a
/// numbered list, only when the markers count up from one.
fn numbered_points(text: &str) -> String {
    let ws = words(text);
    let markers = find_markers(text, &ws);
    if markers.len() < 2 {
        return text.to_string();
    }
    // Items are built once, so the check below sees exactly what is pasted.
    let mut items = Vec::with_capacity(markers.len());
    let mut closing = "";
    for (n, m) in markers.iter().enumerate() {
        let item_end = markers.get(n + 1).map_or(text.len(), |next| next.start);
        // Whisper often ends the marker with a period ("Point one. Buy milk.").
        let mut item =
            trim_joiners(&text[m.end..item_end]).trim_start_matches(['.', '?', '!', ' ']);
        if n + 1 == markers.len() {
            (item, closing) = split_closing(item);
        }
        items.push(item_body(item));
    }
    // A marker with nothing after it ("point one. point two.") would paste as "1. .".
    if items
        .iter()
        .any(|item| !item.chars().any(char::is_alphanumeric))
    {
        return text.to_string();
    }
    let mut out = String::new();
    let mut intro = count_word_fixed(trim_joiners(&text[..markers[0].start]), markers.len());
    // A spoken lead-in ("So", "Okay") is not a heading.
    let bare = intro.trim_end_matches([',', '.']).to_lowercase();
    if LEAD_INS.contains(&bare.as_str()) {
        intro.clear();
    }
    if !intro.is_empty() {
        out.push_str(&intro);
        if !intro.ends_with(['.', ':', '?', '!']) {
            out.push(':');
        }
        out.push('\n');
    }
    for (n, item) in items.iter().enumerate() {
        out.push_str(&format!("{}. ", n + 1));
        out.push_str(&capitalize_first(item));
        if !item.ends_with(['.', '?', '!']) {
            out.push('.');
        }
        if n + 1 < items.len() {
            out.push('\n');
        }
    }
    if !closing.is_empty() {
        out.push_str("\n\n");
        out.push_str(closing);
    }
    out
}

// "point one is how we get there" lists "How we get there".
fn item_body(item: &str) -> &str {
    let mut t = item.trim();
    for lead in ["is that ", "is "] {
        // get() is None mid-character ("5€ ..."), where slicing would panic.
        let head = t.get(..lead.len());
        if t.len() > lead.len() && head.is_some_and(|h| h.eq_ignore_ascii_case(lead)) {
            t = t[lead.len()..].trim_start();
            break;
        }
    }
    t
}

// The last item ends at its first sentence when more follows ("... book the room. Thanks everyone.").
fn split_closing(item: &str) -> (&str, &str) {
    let bytes = item.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if matches!(b, b'.' | b'!' | b'?') && bytes.get(i + 1) == Some(&b' ') {
            let rest = item[i + 1..].trim();
            if rest.chars().next().is_some_and(char::is_uppercase) {
                return (&item[..=i], rest);
            }
        }
    }
    (item, "")
}

// "I need to points" before a two-item list is "I need two points".
fn count_word_fixed(intro: &str, count: usize) -> String {
    let ws = words(intro);
    if ws.len() >= 2 {
        let (prev, last) = (ws[ws.len() - 2], ws[ws.len() - 1]);
        let heard = lower(intro, prev);
        if LIST_NOUNS.contains(&lower(intro, last).as_str()) && heard_as(&heard, count as u32) {
            let spoken = if count == 2 {
                "two"
            } else if count == 4 {
                "four"
            } else {
                "one"
            };
            return format!("{}{}{}", &intro[..prev.start], spoken, &intro[prev.end..]);
        }
    }
    intro.to_string()
}

// A spoken list marker opens a clause: text start, after punctuation, or after "and"/"then"/"so".
fn clause_start(text: &str, ws: &[Word], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let gap = &text[ws[i - 1].end..ws[i].start];
    if gap.contains(['.', ',', ';', ':', '!', '?', '\n']) {
        return true;
    }
    let prev = text[ws[i - 1].start..ws[i - 1].end].to_lowercase();
    matches!(prev.as_str(), "and" | "then" | "so" | "also" | "next")
}

// Drops the commas, spaces and "and"/"then" that glue spoken points together.
fn trim_joiners(s: &str) -> &str {
    let mut t = s.trim_matches(|c: char| c.is_whitespace() || c == ',' || c == ':');
    loop {
        let lower = t.to_lowercase();
        // A bare "and" is all joiner, with no space before it to match below.
        if matches!(lower.as_str(), "and" | "then" | "and then") {
            return "";
        }
        let mut changed = false;
        for joiner in [" and", " then", " and then"] {
            if lower.ends_with(joiner) {
                t = t[..t.len() - joiner.len()].trim_end_matches([' ', ',']);
                changed = true;
                break;
            }
        }
        if !changed {
            return t;
        }
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    // "iPhone" and "eBay" are spelled that way on purpose.
    if chars.clone().nth(1).is_some_and(char::is_uppercase) {
        return s.to_string();
    }
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// ---------- the words list ----------

struct Rule<'a> {
    parts: Vec<Vec<char>>,
    first: char,
    last: char,
    to: &'a str,
}

fn same_char(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

// The heard words match across any run of whitespace, so "open  ai" finds "open ai" and "open\nai".
fn match_at(text: &[char], at: usize, parts: &[Vec<char>]) -> Option<usize> {
    let mut i = at;
    for (n, part) in parts.iter().enumerate() {
        if n > 0 {
            let gap = i;
            while text.get(i).is_some_and(|c| c.is_whitespace()) {
                i += 1;
            }
            if i == gap {
                return None;
            }
        }
        for &want in part {
            if !text.get(i).is_some_and(|&c| same_char(c, want)) {
                return None;
            }
            i += 1;
        }
    }
    Some(i)
}

fn starts_clean(text: &[char], at: usize, first: char) -> bool {
    if !first.is_alphanumeric() || at == 0 {
        return true;
    }
    match text[at - 1] {
        c if c.is_alphanumeric() => false,
        // "we're": an apostrophe inside a word does not start a new one.
        '\'' => !(at >= 2 && text[at - 2].is_alphanumeric()),
        _ => true,
    }
}

fn ends_clean(text: &[char], end: usize, last: char) -> bool {
    if !last.is_alphanumeric() {
        return true;
    }
    match text.get(end) {
        None => true,
        Some(c) if c.is_alphanumeric() => false,
        // "ai's" keeps its name; "ai'll" is another word.
        Some('\'') => match text.get(end + 1) {
            Some(&c) if c.is_alphanumeric() => {
                c.eq_ignore_ascii_case(&'s')
                    && !text.get(end + 2).is_some_and(|c| c.is_alphanumeric())
            }
            _ => true,
        },
        Some(_) => true,
    }
}

/// Swaps heard words for what the user wants written: case-insensitive, whole words, longest match first.
pub fn apply_replacements(text: &str, rules: &[WordReplacement]) -> String {
    let mut compiled: Vec<Rule> = Vec::new();
    for rule in rules {
        let parts: Vec<Vec<char>> = rule
            .from
            .split_whitespace()
            .map(|w| w.chars().collect())
            .collect();
        let first = parts.first().and_then(|p| p.first()).copied();
        let last = parts.last().and_then(|p| p.last()).copied();
        if let (Some(first), Some(last)) = (first, last) {
            compiled.push(Rule {
                parts,
                first,
                last,
                to: &rule.to,
            });
        }
    }
    if compiled.is_empty() {
        return text.to_string();
    }
    let length = |r: &Rule| r.parts.iter().map(|p| p.len() + 1).sum::<usize>();
    compiled.sort_by_key(|r| std::cmp::Reverse(length(r)));
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut deleted = false;
    let mut i = 0;
    'scan: while i < chars.len() {
        for rule in &compiled {
            if !starts_clean(&chars, i, rule.first) {
                continue;
            }
            let Some(end) = match_at(&chars, i, &rule.parts) else {
                continue;
            };
            if ends_clean(&chars, end, rule.last) {
                out.push_str(rule.to);
                deleted |= rule.to.is_empty();
                i = end;
                continue 'scan;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    // A rule that writes nothing leaves a double space or a space before a comma.
    if deleted {
        return fix_spacing(&out).trim().to_string();
    }
    out
}

// The shim keeps 112 tokens of hint; an uncommon name costs about one token per 2.5 characters, so whole entries fit.
pub const MAX_PROMPT_CHARS: usize = 300;

/// The entries that fit the spelling hint: trimmed, in order, whole ones only.
pub fn prompt_entries(vocabulary: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    let mut used = 0;
    for entry in vocabulary {
        let entry = entry.trim();
        let joined = used + entry.chars().count() + 2;
        if entry.is_empty() || joined > MAX_PROMPT_CHARS {
            continue;
        }
        used += if kept.is_empty() { 0 } else { 2 };
        used += entry.chars().count();
        kept.push(entry.to_string());
    }
    kept
}

/// The words list as Whisper's spelling hint: entries in order, as many whole ones as fit.
pub fn vocabulary_prompt(vocabulary: &[String]) -> Option<String> {
    let kept = prompt_entries(vocabulary);
    (!kept.is_empty()).then(|| kept.join(", "))
}

fn plain_words(text: &str) -> Vec<String> {
    words(text)
        .iter()
        .map(|w| text[w.start..w.end].to_lowercase())
        .collect()
}

// Lowest entry index still free after covering all of `heard` with entries in prompt order, gaps allowed; per count 0, 1, 2+.
fn in_prompt_order(heard: &[String], entries: &[Vec<String>]) -> [Option<usize>; 3] {
    let mut next = vec![[None::<usize>; 3]; heard.len() + 1];
    next[0][0] = Some(0);
    for pos in 0..heard.len() {
        for count in 0..3 {
            let Some(from) = next[pos][count] else {
                continue;
            };
            for (j, entry) in entries.iter().enumerate().skip(from) {
                if !heard[pos..].starts_with(entry) {
                    continue;
                }
                let slot = &mut next[pos + entry.len()][(count + 1).min(2)];
                if slot.is_none_or(|k| j + 1 < k) {
                    *slot = Some(j + 1);
                }
            }
        }
    }
    next[heard.len()]
}

// "Orchid, Orchid, Orchid": whole entries in prompt order, said over again (the last pass may be cut off).
fn loops_entries(heard: &[String], entries: &[Vec<String>]) -> bool {
    (1..heard.len()).any(|period| {
        let repeats = (period..heard.len()).all(|i| heard[i] == heard[i - period]);
        repeats && {
            let once = in_prompt_order(&heard[..period], entries);
            once[1].is_some() || once[2].is_some()
        }
    })
}

/// True when the transcript is only whole prompt entries played back (two or more, in order, or looped); one entry is kept.
pub fn echoes_prompt(transcript: &str, entries: &[String]) -> bool {
    let heard = plain_words(transcript);
    let entries: Vec<Vec<String>> = entries
        .iter()
        .map(|e| plain_words(e))
        .filter(|w| !w.is_empty())
        .collect();
    // Dictating one entry, even one like "Bora Bora", is real speech.
    if heard.is_empty() || entries.contains(&heard) {
        return false;
    }
    in_prompt_order(&heard, &entries)[2].is_some() || loops_entries(&heard, &entries)
}

// ---------- spoken edits ----------

// Longest phrase first, so "start a new paragraph" is not read as "new paragraph" after a stray "start a".
const BREAKS: &[(&[&str], &str)] = &[
    (&["start", "a", "new", "paragraph"], "\n\n"),
    (&["new", "paragraph"], "\n\n"),
    (&["new", "line"], "\n"),
    (&["newline"], "\n"),
    (&["next", "line"], "\n"),
    (&["line", "break"], "\n"),
    (&["skip", "a", "line"], "\n"),
];
const MARKS: [char; 4] = ['.', '!', '?', ','];

/// Spoken "new line" / "new paragraph" and "scratch that" as edits; only for one dictation, never a saved note.
pub fn spoken_edits(text: &str) -> String {
    let mut edited = spoken_breaks(text);
    while let Some(next) = scratch_once(&edited) {
        edited = next;
    }
    edited
}

// A command counts only as its own clause, so "a new line of products" stays text; returns where its trailing mark ends.
fn standalone(text: &str, start: usize, end: usize) -> Option<usize> {
    let before = text[..start].trim_end_matches([' ', '\t']);
    if !(before.is_empty() || before.ends_with(['.', '!', '?', ',', '\n'])) {
        return None;
    }
    let rest = &text[end..];
    let after = rest.trim_start_matches(MARKS);
    let marks = rest.len() - after.len();
    let closed = after.is_empty() || (marks > 0 && after.starts_with(char::is_whitespace));
    closed.then_some(end + marks)
}

// The words of a spoken phrase sit side by side, with only spaces between them.
fn spaced(text: &str, span: &[Word]) -> bool {
    span.windows(2)
        .all(|pair| text[pair[0].end..pair[1].start].chars().all(|c| c == ' '))
}

fn push_after_break(out: &mut String, chunk: &str, pending_capital: &mut bool) {
    if !*pending_capital {
        out.push_str(chunk);
        return;
    }
    let chunk = chunk.trim_start();
    if !chunk.is_empty() {
        out.push_str(&capitalize_first(chunk));
        *pending_capital = false;
    }
}

fn spoken_breaks(text: &str) -> String {
    let ws = words(text);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut pending_capital = false;
    let mut i = 0;
    while i < ws.len() {
        let hit = BREAKS.iter().find_map(|(phrase, brk)| {
            let span = ws.get(i..i + phrase.len())?;
            let same = span.iter().zip(*phrase).all(|(w, p)| lower(text, *w) == *p);
            if !same || !spaced(text, span) {
                return None;
            }
            let end = standalone(text, ws[i].start, span.last()?.end)?;
            Some((phrase.len(), end, *brk))
        });
        let Some((len, end, brk)) = hit else {
            i += 1;
            continue;
        };
        push_after_break(&mut out, &text[copied..ws[i].start], &mut pending_capital);
        out.truncate(out.trim_end_matches([' ', '\t']).len());
        // The comma Whisper puts before a spoken command is not part of the text.
        if out.ends_with(',') {
            out.pop();
        }
        out.push_str(brk);
        pending_capital = true;
        copied = end;
        i += len;
    }
    push_after_break(&mut out, &text[copied..], &mut pending_capital);
    out
}

// Start of the last sentence or clause in `before`: just after the last mark (or any newline) that is followed by a space.
fn cut_start(before: &str, marks: &[char]) -> usize {
    let mut cut = 0;
    for (i, c) in before.char_indices() {
        let next = &before[i + c.len_utf8()..];
        if c == '\n' || (marks.contains(&c) && next.starts_with(char::is_whitespace)) {
            cut = before.len() - next.len();
        }
    }
    cut + before[cut..].len() - before[cut..].trim_start_matches([' ', '\t']).len()
}

// ponytail: one "scratch that" drops the sentence (or clause after a comma) before it; splitting at ". " keeps "Mr.".
fn scratch_once(text: &str) -> Option<String> {
    for pair in words(text).windows(2) {
        if lower(text, pair[0]) != "scratch"
            || lower(text, pair[1]) != "that"
            || !spaced(text, pair)
        {
            continue;
        }
        let Some(end) = standalone(text, pair[0].start, pair[1].end) else {
            continue;
        };
        let before = text[..pair[0].start].trim_end_matches([' ', '\t']);
        let kept = match before.chars().last() {
            None | Some('\n') => before,
            Some(mark) => {
                let body = &before[..before.len() - mark.len_utf8()];
                let marks: &[char] = if mark == ',' {
                    &[',', ';', ':', '.', '!', '?']
                } else {
                    &['.', '!', '?']
                };
                body[..cut_start(body, marks)].trim_end_matches([' ', '\t'])
            }
        };
        let rest = text[end..].trim_start_matches([' ', '\t']);
        let capital = kept.is_empty() || kept.ends_with(['.', '!', '?', '\n']);
        let rest = if capital {
            capitalize_first(rest)
        } else {
            rest.to_string()
        };
        let glued =
            kept.is_empty() || kept.ends_with('\n') || rest.is_empty() || rest.starts_with('\n');
        return Some(format!("{kept}{}{rest}", if glued { "" } else { " " }));
    }
    None
}

const SEND: [&[&str]; 2] = [&["press", "enter"], &["send", "it"]];

// A wrong Return sends a cut message, so only a full sentence before counts: no comma, no list number ("2.").
fn ends_a_sentence(before: &str) -> bool {
    let Some(body) = before.strip_suffix('.') else {
        return before.is_empty() || before.ends_with(['!', '?', '\n']);
    };
    !body.ends_with(|c: char| c.is_ascii_digit())
}

/// The text before a closing standalone "press enter" or "send it"; None when the dictation does not end with one.
pub fn strip_send_command(text: &str) -> Option<String> {
    let ws = words(text);
    for phrase in SEND {
        let Some(at) = ws.len().checked_sub(phrase.len()) else {
            continue;
        };
        let span = &ws[at..];
        let same = span.iter().zip(phrase).all(|(w, p)| lower(text, *w) == *p);
        if !same || !spaced(text, span) {
            continue;
        }
        let Some(end) = standalone(text, span[0].start, span[span.len() - 1].end) else {
            continue;
        };
        let kept = text[..span[0].start].trim_end();
        if text[end..].trim().is_empty() && ends_a_sentence(kept) {
            return Some(kept.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_points_become_a_numbered_list() {
        let input = "So learn the template repo and improve it here. So you need to do two things, point one, improve the chart and point to check if any tables can also be improved or not.";
        let want = "So learn the template repo and improve it here. So you need to do two things:\n1. Improve the chart.\n2. Check if any tables can also be improved or not.";
        assert_eq!(tidy(input), want);
    }

    #[test]
    fn point_number_and_digits_work() {
        let input = "Agenda: point number 1 budget, point number 2 hiring, point number 3 travel";
        assert_eq!(tidy(input), "Agenda:\n1. Budget.\n2. Hiring.\n3. Travel.");
    }

    #[test]
    fn a_single_point_is_left_alone() {
        let input = "The point one should remember is simple.";
        assert_eq!(tidy(input), input);
    }

    #[test]
    fn points_out_of_order_are_left_alone() {
        let input = "point two first then point one later";
        assert_eq!(tidy(input), input);
    }

    #[test]
    fn to_is_only_two_when_two_is_due() {
        let input = "I want to go, point one eat, point to sleep";
        assert_eq!(tidy(input), "I want to go:\n1. Eat.\n2. Sleep.");
    }

    #[test]
    fn list_items_keep_intentional_lowercase_brands() {
        assert_eq!(
            tidy("Buy: point one iPhone case, point two eBay voucher"),
            "Buy:\n1. iPhone case.\n2. eBay voucher."
        );
    }

    #[test]
    fn point_inside_a_sentence_is_not_a_marker() {
        let input = "At this point one thing is clear and at that point to be fair we agree.";
        assert_eq!(tidy(input), input);
    }

    #[test]
    fn other_languages_only_get_spacing_fixes() {
        assert_eq!(
            tidy_for("Eu tenho um carro e um cão.", false),
            "Eu tenho um carro e um cão."
        );
        assert_eq!(
            tidy_for("Wir treffen uns um zehn Uhr, um zu reden.", false),
            "Wir treffen uns um zehn Uhr, um zu reden."
        );
        assert_eq!(tidy_for("Hola.Mundo", false), "Hola. Mundo");
        assert_eq!(
            tidy_for("uh, point one a, point two b", true),
            "1. A.\n2. B."
        );
    }

    #[test]
    fn fillers_and_their_commas_are_removed() {
        assert_eq!(
            tidy("Uh, make sure uh, the build, um, passes."),
            "Make sure the build, passes."
        );
    }

    #[test]
    fn only_fillers_become_empty() {
        assert_eq!(tidy("uh, um"), "");
        assert_eq!(tidy("Uh um."), ".");
    }

    #[test]
    fn words_containing_fillers_survive() {
        assert_eq!(tidy("Umbrella and hummus."), "Umbrella and hummus.");
    }

    #[test]
    fn missing_space_after_a_sentence_is_added() {
        assert_eq!(
            tidy("It works here.So try it."),
            "It works here. So try it."
        );
        assert_eq!(
            tidy("Version 1.5 of the U.S. plan"),
            "Version 1.5 of the U.S. plan"
        );
    }

    #[test]
    fn owner_sample_points_after_points_become_a_list() {
        let input = "Hello, are you listening? So I need to points point one is how we are going to go there point two is how we are going to s";
        let want = "Hello, are you listening? So I need two points:\n1. How we are going to go there.\n2. How we are going to s.";
        assert_eq!(tidy(input), want);
    }

    #[test]
    fn owner_sample_mixed_markers_become_a_list() {
        let input = "So first point we need to check how the work is going on. Point two like this should be worked on and we should be working on it.";
        let want = "1. We need to check how the work is going on.\n2. Like this should be worked on and we should be working on it.";
        assert_eq!(tidy(input), want);
    }

    #[test]
    fn mixed_markers_count_up_in_any_form() {
        let input = "Point one, book the room. The second point is the agenda. Number three, send the invite.";
        let want = "1. Book the room.\n2. The agenda.\n3. Send the invite.";
        assert_eq!(tidy(input), want);
    }

    #[test]
    fn whisper_style_capitalised_points_with_is() {
        let input =
            "So I need to points. Point 1 is how we get there. Point 2 is how we pay for it.";
        let want = "So I need two points.\n1. How we get there.\n2. How we pay for it.";
        assert_eq!(tidy(input), want);
    }

    #[test]
    fn number_one_number_two_become_a_list() {
        assert_eq!(
            tidy("Number one, buy milk. Number two, call mom."),
            "1. Buy milk.\n2. Call mom."
        );
    }

    #[test]
    fn ordinals_with_commas_become_a_list() {
        assert_eq!(
            tidy(
                "Before we start. First, check the logs. Second, restart the app. Third, tell me."
            ),
            "Before we start.\n1. Check the logs.\n2. Restart the app.\n3. Tell me."
        );
        assert_eq!(
            tidy("Firstly we test, secondly we ship."),
            "1. We test.\n2. We ship."
        );
        assert_eq!(
            tidy("The first point is speed and the second point is cost."),
            "1. Speed.\n2. Cost."
        );
    }

    #[test]
    fn a_closing_remark_stays_out_of_the_last_item() {
        assert_eq!(
            tidy("Two things: point one call Sam, point two book the room. Thanks everyone."),
            "Two things:\n1. Call Sam.\n2. Book the room.\n\nThanks everyone."
        );
    }

    #[test]
    fn prose_with_numbers_and_ordinals_stays_prose() {
        for input in [
            "My number one priority is speed and my number two is cost.",
            "The first time I saw it, the second guess was right.",
            "We grew point one percent this quarter.",
            "At first it failed, then second time lucky.",
            "He finished first, second was Ana.",
            "Let me make a point. One thing is clear.",
        ] {
            assert_eq!(tidy(input), input);
        }
    }

    #[test]
    fn four_heard_as_for_in_the_lead_in() {
        assert_eq!(
            tidy("I have for points point one apples point two pears point three plums point four figs"),
            "I have four points:\n1. Apples.\n2. Pears.\n3. Plums.\n4. Figs."
        );
    }

    #[test]
    fn non_ascii_list_items_do_not_panic() {
        assert_eq!(
            tidy("Point one, ab€c. Point two, 5€ is the budget."),
            "1. Ab€c.\n2. 5€ is the budget."
        );
    }

    #[test]
    fn markers_with_nothing_after_them_stay_prose() {
        for input in [
            "Agenda: point one, point two",
            "So two things. Point one. Point two.",
            "Number one. Number two. Number three.",
            "Point one, buy milk and point two and",
            "First, and second, ship it.",
        ] {
            assert_eq!(tidy(input), input);
        }
    }

    #[test]
    fn a_period_after_the_marker_is_not_an_item() {
        assert_eq!(
            tidy("Point one. Buy milk. Point two. Call mom."),
            "1. Buy milk.\n2. Call mom."
        );
        assert_eq!(
            tidy("Point one, call Sam. Point two. Thanks everyone."),
            "1. Call Sam.\n2. Thanks everyone."
        );
    }

    // Release builds abort on panic, so one bad slice would take the whole app down.
    #[test]
    fn random_mixed_text_never_panics() {
        const PIECES: &[&str] = &[
            "point", "one", "two", "three", "number", "first,", "second", "the", "is", "is that",
            "and", "then", "uh", "um,", ".", ",", ":", "€", "5€", "ab€c", "Zoë", "日本", "😀", "İ",
            "ß", "é",
        ];
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..100_000 {
            let mut text = String::new();
            let len = next() % 12 + 1;
            for _ in 0..len {
                if next() % 3 != 0 {
                    text.push(' ');
                }
                text.push_str(PIECES[(next() % PIECES.len() as u64) as usize]);
            }
            let _ = tidy(&text);
            let _ = tidy_for(&text, false);
        }
    }

    #[test]
    fn random_spoken_commands_and_echoes_never_panic() {
        const PIECES: &[&str] = &[
            "new",
            "line",
            "paragraph",
            "scratch",
            "that",
            "start",
            "a",
            "skip",
            "next",
            "break",
            "newline",
            ".",
            ",",
            "?",
            "!",
            "\n",
            "Orchid",
            "Priya",
            "Z\u{f6}e",
            "\u{65e5}\u{672c}",
            "\u{1f600}",
            "\u{130}",
            "\u{df}",
        ];
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..50_000 {
            let mut text = String::new();
            for _ in 0..next() % 14 + 1 {
                if next() % 3 != 0 {
                    text.push(' ');
                }
                text.push_str(PIECES[(next() % PIECES.len() as u64) as usize]);
            }
            let _ = spoken_edits(&text);
            let _ = echoes_prompt(&text, &entries(&["Orchid", "Priya Patel", "Z\u{f6}e"]));
        }
    }

    #[test]
    fn er_is_a_filler_too() {
        assert_eq!(tidy("Er, send it today."), "Send it today.");
    }

    #[test]
    fn empty_and_plain_text() {
        assert_eq!(tidy(""), "");
        assert_eq!(tidy("  hello world  "), "hello world");
        assert_eq!(tidy("iPhone works"), "iPhone works");
    }

    fn rule(from: &str, to: &str) -> WordReplacement {
        WordReplacement {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn replacement_ignores_case_and_keeps_the_text_around_it() {
        let rules = [rule("open ai", "OpenAI")];
        assert_eq!(
            apply_replacements("I use OPEN ai every day.", &rules),
            "I use OpenAI every day."
        );
        assert_eq!(apply_replacements("Open Ai", &rules), "OpenAI");
    }

    #[test]
    fn replacement_needs_whole_words() {
        let rules = [rule("ai", "AI"), rule("cat", "dog")];
        assert_eq!(
            apply_replacements("again said ai, concatenate cats", &rules),
            "again said AI, concatenate cats"
        );
        assert_eq!(apply_replacements("a cat sat", &rules), "a dog sat");
    }

    #[test]
    fn replacement_works_next_to_punctuation() {
        let rules = [rule("open ai", "OpenAI")];
        assert_eq!(apply_replacements("open ai.", &rules), "OpenAI.");
        assert_eq!(
            apply_replacements("(open ai), and", &rules),
            "(OpenAI), and"
        );
        assert_eq!(apply_replacements("\"open ai\"!", &rules), "\"OpenAI\"!");
        assert_eq!(
            apply_replacements("is it open ai?", &rules),
            "is it OpenAI?"
        );
    }

    #[test]
    fn a_possessive_keeps_its_name_but_another_contraction_does_not() {
        let rules = [rule("open ai", "OpenAI")];
        assert_eq!(
            apply_replacements("open ai's model", &rules),
            "OpenAI's model"
        );
        assert_eq!(
            apply_replacements("open ai'll ship", &rules),
            "open ai'll ship"
        );
    }

    #[test]
    fn a_short_rule_does_not_fire_inside_a_contraction() {
        let rules = [rule("re", "RE"), rule("s", "S")];
        assert_eq!(
            apply_replacements("we're sure it's re: this", &rules),
            "we're sure it's RE: this"
        );
    }

    #[test]
    fn multi_word_rules_match_across_any_whitespace() {
        let rules = [rule("open   ai", "OpenAI")];
        assert_eq!(apply_replacements("open ai", &rules), "OpenAI");
        assert_eq!(apply_replacements("open\nai", &rules), "OpenAI");
        assert_eq!(apply_replacements("openai", &rules), "openai");
    }

    #[test]
    fn the_longest_heard_text_wins_and_a_replacement_is_not_matched_again() {
        let rules = [rule("open ai", "OpenAI"), rule("open ai chat", "ChatGPT")];
        assert_eq!(apply_replacements("open ai chat", &rules), "ChatGPT");
        let chain = [rule("a", "b"), rule("b", "c")];
        assert_eq!(apply_replacements("a b", &chain), "b c");
    }

    #[test]
    fn a_snippet_expands_and_non_ascii_case_folds() {
        let mail = [rule("my email", "me@example.com")];
        assert_eq!(
            apply_replacements("send it to my email.", &mail),
            "send it to me@example.com."
        );
        let cafe = [rule("caf\u{e9}", "Caf\u{e9}")];
        assert_eq!(
            apply_replacements("CAF\u{c9} au lait", &cafe),
            "Caf\u{e9} au lait"
        );
        let plus = [rule("c++", "C++")];
        assert_eq!(
            apply_replacements("I like c++ a lot", &plus),
            "I like C++ a lot"
        );
    }

    #[test]
    fn a_rule_that_writes_nothing_removes_the_words_and_their_gap() {
        let rules = [rule("you know", "")];
        assert_eq!(
            apply_replacements("it is, you know, fine", &rules),
            "it is, fine"
        );
        assert_eq!(apply_replacements("you know it", &rules), "it");
    }

    #[test]
    fn no_rules_or_blank_rules_change_nothing() {
        assert_eq!(apply_replacements("keep  this", &[]), "keep  this");
        assert_eq!(
            apply_replacements("keep this", &[rule("  ", "x")]),
            "keep this"
        );
    }

    #[test]
    fn replacements_run_after_the_tidy_step() {
        let tidied = tidy("Um, open ai is great.");
        assert_eq!(
            apply_replacements(&tidied, &[rule("open ai", "OpenAI")]),
            "OpenAI is great."
        );
    }

    #[test]
    fn the_prompt_lists_entries_in_order_and_is_none_when_empty() {
        assert_eq!(vocabulary_prompt(&[]), None);
        assert_eq!(vocabulary_prompt(&[" ".to_string()]), None);
        let words = ["Kubernetes".to_string(), " Priya Patel ".to_string()];
        assert_eq!(
            vocabulary_prompt(&words).as_deref(),
            Some("Kubernetes, Priya Patel")
        );
    }

    #[test]
    fn the_prompt_keeps_the_first_whole_entries_within_its_budget() {
        let many: Vec<String> = (0..200).map(|i| format!("term{i}")).collect();
        let prompt = vocabulary_prompt(&many).unwrap();
        assert!(prompt.chars().count() <= MAX_PROMPT_CHARS, "{prompt}");
        assert!(prompt.starts_with("term0, term1, term2,"));
        // Whole entries only: the last one is complete and the next one would not have fit.
        let kept = prompt.split(", ").count();
        assert!(prompt.ends_with(&format!("term{}", kept - 1)));
        assert!(kept > 30, "a normal list of names fits: {kept}");
    }

    #[test]
    fn an_entry_too_big_for_the_budget_is_skipped_not_cut() {
        let huge = "x".repeat(MAX_PROMPT_CHARS);
        let list = vec![huge, "Priya".to_string()];
        assert_eq!(vocabulary_prompt(&list).as_deref(), Some("Priya"));
        let edge = "y".repeat(MAX_PROMPT_CHARS - 2);
        assert_eq!(
            vocabulary_prompt(std::slice::from_ref(&edge)).as_deref(),
            Some(edge.as_str())
        );
    }

    fn entries(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_transcript_that_only_repeats_the_prompt_is_an_echo() {
        let list = entries(&["Kubernetes", "Priya Patel", "Orchid"]);
        assert!(echoes_prompt("Kubernetes, Priya Patel, Orchid.", &list));
        assert!(echoes_prompt("Kubernetes Priya Patel", &list));
        assert!(echoes_prompt("priya patel orchid", &list));
    }

    #[test]
    fn real_speech_and_single_entries_are_not_an_echo() {
        let list = entries(&["Kubernetes", "Priya Patel", "Orchid"]);
        assert!(
            !echoes_prompt("Kubernetes", &list),
            "one name may be the whole dictation"
        );
        assert!(
            !echoes_prompt("Priya Patel", &list),
            "a two-word name is still one entry"
        );
        assert!(
            !echoes_prompt("Kubernetes Priya", &list),
            "a cut-off entry is not a run of whole ones"
        );
        assert!(!echoes_prompt("Ask Priya Patel about Kubernetes.", &list));
        assert!(
            !echoes_prompt("Orchid Kubernetes", &list),
            "out of order is not the prompt"
        );
        assert!(!echoes_prompt("", &list));
        let dotted = entries(&["Node.js", "Wi-Fi"]);
        assert!(!echoes_prompt("Node.js", &dotted));
        assert!(!echoes_prompt("Wi-Fi", &dotted));
        assert!(echoes_prompt("Node.js, Wi-Fi", &dotted));
    }

    #[test]
    fn a_looped_prompt_entry_is_an_echo() {
        let list = entries(&["Kubernetes", "Priya Patel", "Orchid"]);
        assert!(echoes_prompt("Orchid, Orchid, Orchid.", &list));
        assert!(echoes_prompt(
            "Priya Patel. Priya Patel. Priya Patel.",
            &list
        ));
        assert!(echoes_prompt(
            "Kubernetes, Priya Patel, Orchid, Kubernetes.",
            &list
        ));
        assert!(!echoes_prompt("Orchid orchid blossoms", &list));
        assert!(
            !echoes_prompt("Priya Priya", &list),
            "a cut-off entry is not a loop"
        );
    }

    #[test]
    fn one_entry_whose_words_repeat_is_kept() {
        let list = entries(&["Bora Bora", "Orchid"]);
        assert!(!echoes_prompt("Bora Bora", &list));
        let nested = entries(&["Bora", "Bora Bora"]);
        assert!(
            !echoes_prompt("Bora Bora.", &nested),
            "still one whole entry"
        );
    }

    #[test]
    fn entries_in_prompt_order_with_gaps_are_an_echo() {
        let list = entries(&["Kubernetes", "Priya Patel", "Orchid", "Zorblax"]);
        assert!(echoes_prompt("Kubernetes, Orchid.", &list));
        assert!(echoes_prompt("Priya Patel, Zorblax", &list));
        assert!(!echoes_prompt("Orchid, Kubernetes.", &list), "out of order");
        assert!(!echoes_prompt(
            "Kubernetes, Orchid, Kubernetes, Hello.",
            &list
        ));
        assert!(!echoes_prompt("Kubernetes, hello.", &list));
        assert!(!echoes_prompt("Kubernetes Priya", &list));
    }

    #[test]
    fn one_entry_with_a_dangling_comma_is_kept() {
        let list = entries(&["Kubernetes", "Priya Patel", "Orchid"]);
        assert!(!echoes_prompt("Kubernetes,", &list));
        assert!(!echoes_prompt("Priya Patel, ", &list));
        assert!(echoes_prompt("Kubernetes, Orchid,", &list));
        assert!(!echoes_prompt(",", &list));
    }

    fn edited(text: &str) -> String {
        spoken_edits(text)
    }

    #[test]
    fn new_line_and_new_paragraph_become_breaks() {
        assert_eq!(
            edited("Hello. New line. How are you?"),
            "Hello.\nHow are you?"
        );
        assert_eq!(
            edited("Hello. New paragraph. How are you?"),
            "Hello.\n\nHow are you?"
        );
        assert_eq!(
            edited("Hello, new line, how are you?"),
            "Hello\nHow are you?"
        );
        assert_eq!(
            edited("Hello, new line, how are you? New paragraph, I am fine."),
            "Hello\nHow are you?\n\nI am fine."
        );
    }

    #[test]
    fn every_break_phrase_works_in_any_case() {
        for phrase in [
            "Newline",
            "NEW LINE",
            "Next line",
            "Line break",
            "Skip a line",
        ] {
            assert_eq!(
                edited(&format!("One. {phrase}. Two.")),
                "One.\nTwo.",
                "{phrase}"
            );
        }
        for phrase in ["New paragraph", "Start a new paragraph"] {
            assert_eq!(
                edited(&format!("One. {phrase}. Two.")),
                "One.\n\nTwo.",
                "{phrase}"
            );
        }
    }

    #[test]
    fn breaks_at_the_start_end_and_in_a_row() {
        assert_eq!(edited("New line. Hello."), "\nHello.");
        assert_eq!(edited("Hello. New paragraph."), "Hello.\n\n");
        assert_eq!(edited("Hello. New line"), "Hello.\n");
        assert_eq!(edited("Hello. New line. New line. Bye."), "Hello.\n\nBye.");
        assert_eq!(edited("Hello.   New line.   bye."), "Hello.\nBye.");
    }

    #[test]
    fn a_break_phrase_inside_a_sentence_is_text() {
        for text in [
            "Add a new line of products.",
            "Press enter for a new line.",
            "Insert a line break, then save.",
            "We need a new paragraph about pricing.",
            "I will skip a line of code.",
            "The newline character is special.",
            "Hello new line how are you",
            "A new, line.",
        ] {
            assert_eq!(edited(text), text);
        }
    }

    #[test]
    fn scratch_that_removes_the_sentence_before_it() {
        assert_eq!(
            edited("Send it to Bob. Scratch that. Send it to Alice."),
            "Send it to Alice."
        );
        assert_eq!(
            edited("Hi team. Buy milk. Scratch that. Buy eggs."),
            "Hi team. Buy eggs."
        );
        assert_eq!(edited("Hi team. Buy milk. Scratch that."), "Hi team.");
        assert_eq!(edited("Is it ready? Scratch that."), "");
    }

    #[test]
    fn scratch_that_after_a_comma_removes_only_the_clause() {
        assert_eq!(
            edited("Send it to Bob, scratch that, send it to Alice."),
            "Send it to Alice."
        );
        assert_eq!(
            edited("Dear Bob, I will go, scratch that, I will stay."),
            "Dear Bob, I will stay."
        );
        assert_eq!(
            edited("First I went out, then I bought milk, scratch that, then I bought eggs."),
            "First I went out, then I bought eggs."
        );
    }

    #[test]
    fn scratch_that_with_nothing_before_removes_only_itself() {
        assert_eq!(edited("Scratch that. Hello there."), "Hello there.");
        assert_eq!(edited("Scratch that"), "");
        assert_eq!(edited("One.\nScratch that. Two."), "One.\nTwo.");
    }

    #[test]
    fn scratch_that_repeats_and_never_crosses_a_break() {
        assert_eq!(edited("A. B. Scratch that. Scratch that."), "");
        assert_eq!(edited("A. B. Scratch that. Scratch that. C."), "C.");
        assert_eq!(
            edited("Line one. New line. Line two. Scratch that."),
            "Line one.\n"
        );
    }

    #[test]
    fn scratch_that_inside_a_sentence_is_text() {
        for text in [
            "I will scratch that itch.",
            "Scratch that itch for me.",
            "Do not scratch that, it bleeds",
            "Never mind. Hello.",
            "Scratch, that.",
        ] {
            assert_eq!(edited(text), text);
        }
    }

    #[test]
    fn spoken_edits_leave_plain_text_and_the_notes_tidy_alone() {
        let plain = "Please check the September billing numbers.";
        assert_eq!(edited(plain), plain);
        assert_eq!(edited(""), "");
        let said = "Hello. New line. Scratch that. Bye.";
        assert_eq!(tidy_for(said, true), said);
    }

    #[test]
    fn a_closing_press_enter_or_send_it_is_stripped() {
        let strip = |t: &str| strip_send_command(t);
        assert_eq!(
            strip("See you at five. Press enter.").as_deref(),
            Some("See you at five.")
        );
        assert_eq!(strip("Looks good. SEND IT").as_deref(), Some("Looks good."));
        assert_eq!(strip("Press enter.").as_deref(), Some(""));
        assert_eq!(
            strip(" Hi there! Send it!  ").as_deref(),
            Some(" Hi there!")
        );
    }

    #[test]
    fn send_words_inside_a_sentence_are_text() {
        for text in [
            "Please send it.",
            "I will send it tomorrow.",
            "Er, send it today.",
            "Send it to Bob.",
            "Press enter to continue.",
            "You press enter.",
            "Send, it.",
            "Looks good, send it.",
            "If you have the file, send it.",
            "1. Buy milk.\n2. Send it.",
            "We meet at 5. Send it.",
            "Hello",
            "",
        ] {
            assert_eq!(strip_send_command(text), None, "{text}");
        }
    }
}
