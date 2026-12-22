//! The words a user fixed in a pasted dictation: a word diff of the text box right after the paste and later.

use std::ops::Range;

/// One swap inside the pasted words: the words as pasted and as the user left them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub heard: String,
    pub fixed: String,
    /// The fix opens a sentence or a line, so a capital letter there says nothing about the word.
    pub sentence_start: bool,
}

/// A fix swaps at most this many words for at most this many.
pub const MAX_FIX_WORDS: usize = 3;
// More fixes than this after one paste is an edit pass, not a few misheard words.
const MAX_FIXES: usize = 3;
// The changed middle of the text box is diffed only up to this many words; more is a rewrite.
const MAX_DIFF_WORDS: usize = 400;

// Smart quotes become straight apostrophes like the pasted text has, and stray control characters (a NUL from a terminal) become spaces.
fn normalize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' => '\'',
            c if c.is_control() && !c.is_whitespace() => ' ',
            c => c,
        })
        .collect()
}

// Words as byte ranges: runs between spaces without punctuation at either end, so "(Kubernetes)," is "Kubernetes".
fn word_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                push_word(text, s..i, &mut out);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        push_word(text, s..text.len(), &mut out);
    }
    out
}

fn push_word(text: &str, range: Range<usize>, out: &mut Vec<Range<usize>>) {
    let chunk = &text[range.clone()];
    let not_word = |c: char| !c.is_alphanumeric();
    let trimmed = chunk.trim_matches(not_word);
    if trimmed.is_empty() {
        return;
    }
    let lead = chunk.len() - chunk.trim_start_matches(not_word).len();
    out.push(range.start + lead..range.start + lead + trimmed.len());
}

fn words_of<'a>(text: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
    ranges.iter().map(|r| &text[r.clone()]).collect()
}

// The last place `needle` sits in `hay` as whole words.
fn find_words(hay: &[&str], needle: &[&str]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len())
        .rev()
        .find(|&i| hay[i..i + needle.len()] == *needle)
}

/// True when the text box holds the pasted words in a row, so the paste has landed.
pub fn shows(text: &str, pasted: &str) -> bool {
    let (text, pasted) = (normalize(text), normalize(pasted));
    let hay = words_of(&text, &word_ranges(&text));
    let needle = words_of(&pasted, &word_ranges(&pasted));
    find_words(&hay, &needle).is_some()
}

// One changed stretch: word positions in the old text and the words that replaced them.
#[derive(Debug, Clone, PartialEq)]
struct Hunk {
    old: Range<usize>,
    new: Range<usize>,
}

// Word diff: the shared start and end are skipped, the middle is a longest-common-subsequence walk.
fn diff(a: &[&str], b: &[&str]) -> Option<Vec<Hunk>> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let room = a.len().min(b.len()) - pre;
    let suf = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(room)
        .take_while(|(x, y)| x == y)
        .count();
    let a_mid = &a[pre..a.len() - suf];
    let b_mid = &b[pre..b.len() - suf];
    if a_mid.len() > MAX_DIFF_WORDS || b_mid.len() > MAX_DIFF_WORDS {
        return None;
    }
    let (n, m) = (a_mid.len(), b_mid.len());
    // lcs[i][j]: length of the longest common run of a_mid[i..] and b_mid[j..].
    let mut lcs = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a_mid[i] == b_mid[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut hunks = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a_mid[i] == b_mid[j] {
            if let Some((oi, oj)) = open.take() {
                hunks.push(Hunk {
                    old: pre + oi..pre + i,
                    new: pre + oj..pre + j,
                });
            }
            i += 1;
            j += 1;
            continue;
        }
        open.get_or_insert((i, j));
        if j >= m || (i < n && lcs[i + 1][j] >= lcs[i][j + 1]) {
            i += 1;
        } else {
            j += 1;
        }
    }
    if let Some((oi, oj)) = open {
        hunks.push(Hunk {
            old: pre + oi..pre + n,
            new: pre + oj..pre + m,
        });
    }
    Some(hunks)
}

// Drops words at either end of a change that differ only in case ("the rupees" to "The Rupesh"):
// a capital at a sentence start is not part of the fix.
fn trim_case_edges(hunk: &Hunk, a: &[&str], b: &[&str]) -> Hunk {
    let same = |x: &str, y: &str| x.to_lowercase() == y.to_lowercase();
    let mut old = hunk.old.clone();
    let mut new = hunk.new.clone();
    while old.len() > 1 && new.len() > 1 && same(a[old.start], b[new.start]) {
        old.start += 1;
        new.start += 1;
    }
    while old.len() > 1 && new.len() > 1 && same(a[old.end - 1], b[new.end - 1]) {
        old.end -= 1;
        new.end -= 1;
    }
    Hunk { old, new }
}

// A change touches the pasted words when it removes one of them or adds words between two of them.
fn touches(hunk: &Hunk, span: &Range<usize>) -> bool {
    if hunk.old.is_empty() {
        span.start < hunk.old.start && hunk.old.start < span.end
    } else {
        hunk.old.start < span.end && span.start < hunk.old.end
    }
}

// The words as they read in the text, with any run of spaces or line breaks as one space.
fn spaced(text: &str, words: &[Range<usize>]) -> String {
    let first = words[0].start;
    let last = words[words.len() - 1].end;
    text[first..last]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// True at the start of the text, a line, a sentence, a quote or a list item.
fn starts_sentence(text: &str, at: usize) -> bool {
    for c in text[..at].chars().rev() {
        if c == '\n' || c == '\r' {
            return true;
        }
        if !c.is_whitespace() {
            return matches!(
                c,
                '.' | '!' | '?' | ':' | '"' | '\u{201C}' | '-' | '*' | '\u{2022}'
            );
        }
    }
    true
}

// The pasted words in the old text, and the changes that touch them; None when the paste is not there or the diff is too big.
fn changes_to_paste(
    before_words: &[&str],
    after_words: &[&str],
    pasted_words: &[&str],
) -> Option<(Range<usize>, Vec<Hunk>)> {
    let start = find_words(before_words, pasted_words)?;
    let span = start..start + pasted_words.len();
    let hunks = diff(before_words, after_words)?;
    let touching = hunks.into_iter().filter(|h| touches(h, &span)).collect();
    Some((span, touching))
}

fn changed_words(hunks: &[Hunk]) -> usize {
    hunks.iter().map(|h| h.old.len().max(h.new.len())).sum()
}

/// True while the box still holds the pasted words, fixed or not; a sent message, a placeholder or a rewrite does not.
pub fn intact(before: &str, now: &str, pasted: &str) -> bool {
    let (before, now, pasted) = (normalize(before), normalize(now), normalize(pasted));
    let before_words = words_of(&before, &word_ranges(&before));
    let now_words = words_of(&now, &word_ranges(&now));
    let pasted_words = words_of(&pasted, &word_ranges(&pasted));
    let Some((span, hunks)) = changes_to_paste(&before_words, &now_words, &pasted_words) else {
        return false;
    };
    let deleted: usize = hunks
        .iter()
        .filter(|h| h.new.is_empty())
        .map(|h| h.old.len())
        .sum();
    deleted < span.len() && changed_words(&hunks) <= MAX_FIX_WORDS.max(span.len() / 2)
}

/// The fixes inside the pasted words between the text box `before` and `after`; none when it looks like a rewrite.
pub fn fixes(before: &str, after: &str, pasted: &str) -> Vec<Fix> {
    let (before, after, pasted) = (normalize(before), normalize(after), normalize(pasted));
    let before_at = word_ranges(&before);
    let after_at = word_ranges(&after);
    let before_words = words_of(&before, &before_at);
    let after_words = words_of(&after, &after_at);
    let pasted_words = words_of(&pasted, &word_ranges(&pasted));
    let Some((span, touching)) = changes_to_paste(&before_words, &after_words, &pasted_words)
    else {
        return Vec::new();
    };
    // A short dictation may be wholly misheard; a longer one with a quarter changed was rewritten.
    if changed_words(&touching) > MAX_FIX_WORDS.max(pasted_words.len() / 4) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for hunk in &touching {
        let hunk = trim_case_edges(hunk, &before_words, &after_words);
        let inside = span.start <= hunk.old.start && hunk.old.end <= span.end;
        let sized = (1..=MAX_FIX_WORDS).contains(&hunk.old.len())
            && (1..=MAX_FIX_WORDS).contains(&hunk.new.len());
        if !inside || !sized {
            continue;
        }
        let heard = spaced(&before, &before_at[hunk.old.clone()]);
        let fixed = spaced(&after, &after_at[hunk.new.clone()]);
        let from = after_at[hunk.new.start].start;
        out.push(Fix {
            heard,
            fixed,
            sentence_start: starts_sentence(&after, from),
        });
    }
    if out.len() > MAX_FIXES {
        return Vec::new();
    }
    out
}

// The sounds a letter stands for; vowels and h, w, y stand for none past the first letter.
fn sounds_of(c: char, first: bool) -> Vec<char> {
    match c {
        'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h' | 'w' if first => vec!['a'],
        'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h' | 'w' => Vec::new(),
        'b' | 'p' => vec!['p'],
        'c' | 'k' | 'q' | 'g' => vec!['k'],
        'x' => vec!['k', 's'],
        'd' | 't' => vec!['t'],
        'f' | 'v' => vec!['f'],
        's' | 'z' => vec!['s'],
        'm' | 'n' => vec!['n'],
        other => vec![other],
    }
}

// Consonant sounds in order, repeats collapsed: "cooper netties" and "Kubernetes" are both k-p-r-n-t-s.
fn skeleton(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    let letters = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase);
    for (n, c) in letters.enumerate() {
        for code in sounds_of(c, n == 0) {
            if out.last() != Some(&code) {
                out.push(code);
            }
        }
    }
    out
}

fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            let cost = usize::from(ca != cb);
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + cost);
            diagonal = above;
        }
    }
    row[b.len()]
}

/// True when two spellings sound alike: the same consonant sounds in order, give or take one in three.
pub fn sounds_alike(a: &str, b: &str) -> bool {
    let (sa, sb) = (skeleton(a), skeleton(b));
    if sa.is_empty() || sb.is_empty() {
        return false;
    }
    let longest = sa.len().max(sb.len());
    edit_distance(&sa, &sb) <= longest / 3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(heard: &str, fixed: &str) -> Fix {
        Fix {
            heard: heard.into(),
            fixed: fixed.into(),
            sentence_start: false,
        }
    }

    #[test]
    fn a_misheard_name_fixed_in_place_is_found() {
        let pasted = "We moved the cluster to cooper netties last week.";
        let before = format!("Hi team, {pasted}");
        let after = "Hi team, We moved the cluster to Kubernetes last week.";
        assert_eq!(
            fixes(&before, after, pasted),
            vec![fix("cooper netties", "Kubernetes")]
        );
    }

    #[test]
    fn edits_outside_the_pasted_words_are_ignored() {
        let pasted = "the build is green";
        let before = "Hello Sam, the build is green";
        let after = "Hello Samantha, the build is green and shipped";
        assert!(fixes(before, after, pasted).is_empty());
    }

    #[test]
    fn typing_more_after_the_dictation_is_not_a_fix() {
        let pasted = "ship it today";
        let after = "ship it today please, thanks";
        assert!(fixes(pasted, after, pasted).is_empty());
    }

    #[test]
    fn a_rewrite_is_not_a_fix() {
        let pasted = "can you send me the report by Friday";
        let after = "please share the numbers when ready";
        assert!(fixes(pasted, after, pasted).is_empty());
    }

    #[test]
    fn a_short_dictation_may_be_fixed_whole() {
        let whole = Fix {
            sentence_start: true,
            ..fix("open ai", "OpenAI")
        };
        assert_eq!(fixes("open ai", "OpenAI", "open ai"), vec![whole]);
    }

    #[test]
    fn punctuation_only_edits_find_nothing() {
        let pasted = "yes that works for me";
        assert!(fixes(pasted, "Yes, that works for me!", pasted)
            .iter()
            .all(|f| f.heard.to_lowercase() == f.fixed.to_lowercase()));
        assert!(fixes(pasted, "yes, that works for me.", pasted).is_empty());
    }

    #[test]
    fn a_capital_at_a_sentence_start_is_marked() {
        let pasted = "github is down";
        let found = fixes(pasted, "GitHub is down", pasted);
        assert_eq!(found.len(), 1);
        assert!(found[0].sentence_start);
        let found = fixes(
            "so github is down",
            "so GitHub is down",
            "so github is down",
        );
        assert_eq!(found, vec![fix("github", "GitHub")]);
    }

    #[test]
    fn smart_quotes_and_line_breaks_in_the_text_box_still_match() {
        let pasted = "don't move the rupees file";
        let before = "Note:\ndon\u{2019}t move the rupees file";
        let after = "Note:\ndon\u{2019}t move the Rupesh file";
        assert_eq!(fixes(before, after, pasted), vec![fix("rupees", "Rupesh")]);
    }

    #[test]
    fn the_last_copy_of_the_pasted_words_is_the_one_watched() {
        let pasted = "see you there";
        let before = "see you there\nsee you there";
        let after = "see you there\nsee you their";
        assert_eq!(fixes(before, after, pasted), vec![fix("there", "their")]);
    }

    #[test]
    fn heard_words_keep_the_punctuation_between_them() {
        let pasted = "call cooper, netties now";
        let after = "call (Kubernetes) now";
        assert_eq!(
            fixes(pasted, after, pasted),
            vec![fix("cooper, netties", "Kubernetes")]
        );
    }

    #[test]
    fn a_fixed_side_keeps_its_inner_punctuation() {
        let pasted = "we use node js here";
        assert_eq!(
            fixes(pasted, "we use Node.js here", pasted),
            vec![fix("node js", "Node.js")]
        );
    }

    #[test]
    fn two_separate_fixes_are_both_found() {
        let pasted = "ask rupees about the cooper netties plan";
        let after = "ask Rupesh about the Kubernetes plan";
        assert_eq!(
            fixes(pasted, after, pasted),
            vec![fix("rupees", "Rupesh"), fix("cooper netties", "Kubernetes")]
        );
    }

    #[test]
    fn more_than_three_fixes_after_one_paste_is_an_edit_pass() {
        let lead = "the plan is fine ".repeat(9);
        let pasted = format!("{lead}rupees and kat and jon and mery");
        let three = format!("{lead}Rupesh and Kate and John and mery");
        let four = format!("{lead}Rupesh and Kate and John and Mary");
        assert_eq!(fixes(&pasted, &three, &pasted).len(), 3);
        assert!(fixes(&pasted, &four, &pasted).is_empty());
    }

    #[test]
    fn the_pasted_words_stay_intact_through_fixes_but_not_a_send_or_a_new_message() {
        let pasted = "ask rupees about the plan";
        assert!(intact(pasted, "ask Rupesh about the plan", pasted));
        assert!(intact(
            pasted,
            "ask Rupesh about the plan today, thanks",
            pasted
        ));
        assert!(!intact(pasted, "", pasted));
        assert!(!intact(pasted, "Message #general", pasted));
        assert!(!intact(
            pasted,
            "totally different words typed in here now",
            pasted
        ));
        assert!(intact("ask rupees", "ask Rupesh", "ask rupees"));
        assert!(!intact("ask rupees", "", "ask rupees"));
    }

    #[test]
    fn a_nul_from_a_terminal_does_not_glue_words() {
        let pasted = "I don't know";
        assert!(shows("I\0don't know", "I don't know"));
        assert!(fixes("I\0don't know", "I\0don't now", pasted).len() <= 1);
    }

    #[test]
    fn a_sentence_capital_beside_the_fix_is_left_out() {
        let pasted = "the rupees file is ready";
        assert_eq!(
            fixes(pasted, "The Rupesh file is ready", pasted),
            vec![fix("rupees", "Rupesh")]
        );
    }

    #[test]
    fn nothing_is_found_when_the_paste_never_landed() {
        assert!(fixes("other text", "other texts", "hello world").is_empty());
        assert!(!shows("other text", "hello world"));
        assert!(shows("x hello  world y", "hello world"));
    }

    #[test]
    fn sound_alike_spellings_match_and_wording_changes_do_not() {
        assert!(sounds_alike("cooper netties", "Kubernetes"));
        assert!(sounds_alike("rupees", "Rupesh"));
        assert!(sounds_alike("open ai", "OpenAI"));
        assert!(sounds_alike("get hub", "GitHub"));
        assert!(sounds_alike("sequel", "SQL"));
        assert!(!sounds_alike("great", "excellent"));
        assert!(!sounds_alike("Kubernetes", "Kafka"));
        assert!(!sounds_alike("send", "share"));
        assert!(!sounds_alike("", "abc"));
    }

    #[test]
    fn huge_or_odd_input_never_panics() {
        let long = "word ".repeat(5_000);
        let changed = long.replacen("word", "ward", 1);
        assert!(fixes(&long, &changed, "word word").len() <= 1);
        for text in [
            "",
            "'",
            "''' '' '",
            "\u{1F600} \u{2019}x\u{2019}",
            "a\u{0301}b c",
        ] {
            let _ = fixes(text, "x", text);
            let _ = fixes("x", text, "x");
            let _ = sounds_alike(text, "x");
        }
    }
}
