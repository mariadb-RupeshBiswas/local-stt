//! What Learn from my fixes keeps: fixes seen so far, the Words list rules it added, and the ones taken back.

use super::fixes::{sounds_alike, Fix};
use crate::config::{WordReplacement, MAX_WORD_ENTRIES};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// Fixes waiting for another sighting and refused fixes are capped; the oldest go first.
const MAX_SEEN: usize = 100;
const MAX_REFUSED: usize = 200;
// A learned fix is a name or a term; longer runs are whole sentences in languages written without spaces.
const MAX_LEARNED_CHARS: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Learned {
    /// Fixes seen fewer times than learning needs, oldest first.
    pub seen: Vec<Seen>,
    /// Words list rules this feature added, so the Words tab can mark them and a removal is noticed.
    pub added: Vec<WordReplacement>,
    /// Fixes the user took back, by removing the rule or fixing what it wrote; never learned again.
    pub refused: Vec<WordReplacement>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Seen {
    pub heard: String,
    pub fixed: String,
    pub count: u32,
}

/// What one learning pass changed in the Words list.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct Change {
    pub learned: usize,
    pub unlearned: usize,
}

impl Change {
    pub fn any(&self) -> bool {
        self.learned + self.unlearned > 0
    }
}

fn path() -> PathBuf {
    crate::paths::data_dir().join("learned.json")
}

/// The saved state; a missing or unreadable file starts fresh, since learning is never worth an error.
pub fn load() -> Learned {
    std::fs::read(path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(learned: &Learned) {
    let file = path();
    if let Some(dir) = file.parent() {
        let _ = crate::paths::private_dir(dir);
    }
    if let Ok(bytes) = serde_json::to_vec(learned) {
        let _ = crate::history::replace(&file, &bytes);
    }
}

/// Deletes everything learning kept; the rules it added stay in the Words list as ordinary entries.
pub fn forget() {
    let _ = std::fs::remove_file(path());
}

// Heard words compare the way rules match them: any case, any run of spaces.
fn key(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn same_rule(a: &WordReplacement, b: &WordReplacement) -> bool {
    key(&a.from) == key(&b.from) && a.to == b.to
}

// Everyday English words and sound-alike pairs: swapping one for another depends on the sentence, not the word.
const COMMON: &[&str] = &[
    "a", "about", "accept", "ad", "add", "affect", "after", "again", "against", "ago", "air",
    "all", "allowed", "aloud", "already", "also", "always", "am", "an", "and", "another", "any",
    "anyone", "anything", "are", "around", "as", "ask", "asked", "at", "ate", "away", "back",
    "bad", "bare", "be", "bear", "because", "been", "bee", "before", "being", "best", "better",
    "between", "big", "blew", "blue", "board", "bored", "both", "brake", "break", "bring", "build",
    "business", "but", "buy", "by", "bye", "call", "came", "can", "can't", "case", "cell", "cent",
    "change", "cite", "come", "could", "couldn't", "course", "coarse", "day", "dear", "deer",
    "did", "didn't", "die", "do", "does", "doesn't", "don't", "done", "down", "due", "dew",
    "dye", "each", "early", "easy", "effect", "eight", "either", "else", "email", "end", "enough",
    "even", "ever", "every", "everyone", "everything", "except", "eye", "fair", "fare", "feel",
    "few", "find", "fined", "first", "flew", "flour", "flower", "flu", "for", "fore", "four",
    "free", "friend", "from", "full", "gave", "get", "give", "go", "going", "gone", "good", "got",
    "grate", "great", "had", "hair", "hand", "hard", "has", "have", "he", "he's", "heal", "hear",
    "heard", "heel", "hello", "help", "her", "herd", "here", "hers", "hey", "hi", "high", "him",
    "his", "hold", "hole", "home", "hour", "how", "however", "i", "i'd", "i'll", "i'm", "i've",
    "idea", "if", "in", "inn", "into", "is", "isn't", "it", "it's", "its", "job", "just", "keep",
    "kind", "knew", "knight", "knot", "know", "last", "late", "later", "lead", "led", "less",
    "lesson", "lessen", "let", "let's", "life", "like", "line", "little", "live", "long", "look",
    "loose", "lose", "lot", "love", "made", "maid", "mail", "make", "male", "man", "many", "may",
    "maybe", "me", "mean", "meat", "meet", "meeting", "might", "mine", "missed", "mist", "moment",
    "money", "month", "more", "morning", "most", "much", "must", "my", "name", "need", "never",
    "new", "next", "night", "no", "none", "not", "nothing", "now", "number", "of", "off", "often",
    "ok", "okay", "old", "on", "once", "one", "only", "open", "or", "other", "our", "out", "over",
    "own", "pain", "pane", "pair", "pare", "part", "passed", "past", "pay", "peace", "pear",
    "people", "piece", "place", "plain", "plane", "please", "point", "poor", "pour", "principal",
    "principle", "put", "rain", "read", "real", "really", "red", "reel", "reign", "right", "road",
    "rode", "role", "roll", "room", "run", "said", "sail", "sale", "same", "saw", "say", "says",
    "scene", "sea", "see", "seem", "seen", "sell", "send", "sent", "set", "she", "she's", "should",
    "show", "side", "sight", "site", "so", "some", "someone", "something", "son", "soon", "sorry",
    "start", "stay", "steal", "steel", "still", "stop", "such", "sum", "sun", "sure", "tail",
    "take", "tale", "talk", "team", "tell", "than", "thank", "thanks", "that", "that's", "the",
    "their", "theirs", "them", "then", "there", "there's", "these", "they", "they'd", "they'll",
    "they're", "they've", "thing", "things", "think", "this", "those", "though", "thought",
    "threw", "through", "time", "to", "today", "told", "tomorrow", "too", "took", "try", "turn",
    "two", "under", "until", "up", "us", "use", "very", "wait", "want", "was", "wasn't", "waist",
    "waste", "watch", "way", "we", "we'd", "we'll", "we're", "we've", "weak", "wear", "weather",
    "week", "weigh", "weight", "well", "went", "were", "weren't", "what", "what's", "when",
    "where", "whether", "which", "while", "who", "who's", "whole", "whom", "whose", "why", "will",
    "witch", "with", "without", "won", "won't", "wood", "word", "work", "would", "wouldn't",
    "write", "wrote", "year", "yes", "yesterday", "yet", "you", "you'd", "you'll", "you're",
    "you've", "your", "yours",
];

fn is_common(word: &str) -> bool {
    COMMON.contains(&word.to_lowercase().as_str())
}

// The words without punctuation, lower case.
fn plain(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

// A fix that only adds or drops an ending ("Kubernetes's", "reports") changes the grammar, not the word.
fn inflection_only(fix: &Fix) -> bool {
    let (heard, fixed) = (fix.heard.to_lowercase(), fix.fixed.to_lowercase());
    heard != fixed && (heard.starts_with(&fixed) || fixed.starts_with(&heard))
}

// A mishearing sounds like what was meant or differs only in capitals; anything else is a wording change.
fn related(fix: &Fix) -> bool {
    let case_only = fix.heard.to_lowercase() == fix.fixed.to_lowercase();
    case_only || (!inflection_only(fix) && sounds_alike(&fix.heard, &fix.fixed))
}

/// How many times a fix must be seen before it is learned; None when it is a wording or style choice.
pub fn sightings_needed(fix: &Fix) -> Option<u32> {
    let fits = |text: &str| {
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        letters >= 3
            && text.chars().count() <= MAX_LEARNED_CHARS
            && !text.chars().any(char::is_numeric)
    };
    if !fits(&fix.heard) || !fits(&fix.fixed) || !related(fix) {
        return None;
    }
    let heard = plain(&fix.heard);
    let fixed_common = plain(&fix.fixed).iter().all(|w| is_common(w));
    if fix.heard.to_lowercase() == fix.fixed.to_lowercase() {
        // Only a capital added mid-sentence names something, as in "github" to "GitHub".
        let capitals = |text: &str| text.chars().filter(|c| c.is_uppercase()).count();
        if fix.sentence_start || capitals(&fix.fixed) <= capitals(&fix.heard) {
            return None;
        }
        return Some(if fixed_common { 3 } else { 2 });
    }
    if fixed_common {
        // "their" to "there" is right only in its sentence; a phrase like "pull request" can still be learned.
        return (heard.len() >= 2).then_some(3);
    }
    let garbled = heard.len() >= 2 && !heard.iter().any(|w| is_common(w));
    Some(if garbled { 1 } else { 2 })
}

impl Learned {
    /// Forgets added rules the user removed or changed in the Words list, and never adds them again.
    pub fn notice_removals(&mut self, rules: &[WordReplacement]) -> bool {
        let gone: Vec<WordReplacement> = self
            .added
            .iter()
            .filter(|a| !rules.iter().any(|r| same_rule(a, r)))
            .cloned()
            .collect();
        for rule in &gone {
            self.added.retain(|a| !same_rule(a, rule));
            self.refuse(rule.clone());
        }
        !gone.is_empty()
    }

    /// True when the Words list rule was added by learning.
    pub fn added_by_learning(&self, rule: &WordReplacement) -> bool {
        self.added.iter().any(|a| same_rule(a, rule))
    }

    fn refuse(&mut self, rule: WordReplacement) {
        self.refused.retain(|r| !same_rule(r, &rule));
        self.refused.push(rule);
        if self.refused.len() > MAX_REFUSED {
            self.refused.remove(0);
        }
    }

    // One more sighting of this fix, newest last; a different fix for the same words starts over.
    fn saw(&mut self, fix: &Fix) -> u32 {
        let heard = key(&fix.heard);
        let mut count = 1;
        if let Some(at) = self.seen.iter().position(|s| key(&s.heard) == heard) {
            let earlier = self.seen.remove(at);
            if earlier.fixed == fix.fixed {
                count = earlier.count + 1;
            }
        }
        self.seen.push(Seen {
            heard: fix.heard.clone(),
            fixed: fix.fixed.clone(),
            count,
        });
        if self.seen.len() > MAX_SEEN {
            self.seen.remove(0);
        }
        count
    }

    /// One learning pass over the fixes found in one dictation; adds to and removes from `rules` in place.
    pub fn learn(&mut self, fixes: &[Fix], rules: &mut Vec<WordReplacement>) -> Change {
        let mut change = Change::default();
        for fix in fixes {
            if !related(fix) {
                continue;
            }
            // The user fixed what a learned rule wrote, so that rule was wrong.
            if let Some(rule) = self.added.iter().find(|r| r.to == fix.heard).cloned() {
                rules.retain(|r| !same_rule(r, &rule));
                self.added.retain(|a| !same_rule(a, &rule));
                self.refuse(rule);
                change.unlearned += 1;
                continue;
            }
            // The user's own rule wrote it, or already says what to write: theirs to change.
            let owned = rules
                .iter()
                .any(|r| r.to == fix.heard || key(&r.from) == key(&fix.heard));
            let refused = self
                .refused
                .iter()
                .any(|r| key(&r.from) == key(&fix.heard) && r.to == fix.fixed);
            if owned || refused {
                continue;
            }
            let Some(needed) = sightings_needed(fix) else {
                continue;
            };
            if self.saw(fix) < needed || rules.len() >= MAX_WORD_ENTRIES {
                continue;
            }
            self.seen.retain(|s| key(&s.heard) != key(&fix.heard));
            let rule = WordReplacement {
                from: fix.heard.clone(),
                to: fix.fixed.clone(),
            };
            rules.push(rule.clone());
            self.added.push(rule);
            change.learned += 1;
        }
        change
    }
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

    fn rule(from: &str, to: &str) -> WordReplacement {
        WordReplacement {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn a_garbled_term_is_learned_at_once() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        let change = learned.learn(&[fix("cooper netties", "Kubernetes")], &mut rules);
        assert_eq!(change.learned, 1);
        assert_eq!(rules, vec![rule("cooper netties", "Kubernetes")]);
        assert!(learned.added_by_learning(&rules[0]));
        assert!(learned.seen.is_empty());
    }

    #[test]
    fn a_single_misheard_word_needs_two_sightings() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        assert_eq!(learned.learn(&[fix("rupees", "Rupesh")], &mut rules).learned, 0);
        assert!(rules.is_empty());
        assert_eq!(learned.learn(&[fix("Rupees", "Rupesh")], &mut rules).learned, 1);
        assert_eq!(rules, vec![rule("Rupees", "Rupesh")]);
    }

    #[test]
    fn a_different_fix_for_the_same_words_starts_the_count_over() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        learned.learn(&[fix("rupees", "Rupesh")], &mut rules);
        learned.learn(&[fix("rupees", "Rupash")], &mut rules);
        assert!(rules.is_empty());
        assert_eq!(learned.seen.len(), 1);
        assert_eq!(learned.seen[0].count, 1);
    }

    #[test]
    fn sound_alike_everyday_words_are_never_learned() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        for _ in 0..5 {
            learned.learn(
                &[fix("their", "there"), fix("to", "too"), fix("right", "write")],
                &mut rules,
            );
        }
        assert!(rules.is_empty());
    }

    #[test]
    fn an_everyday_phrase_needs_three_sightings() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        assert_eq!(sightings_needed(&fix("pole request", "pull request")), Some(1));
        assert_eq!(sightings_needed(&fix("get hub", "GitHub")), Some(2));
        let common = [fix("see you their", "see you there")];
        assert_eq!(sightings_needed(&common[0]), Some(3));
        learned.learn(&common, &mut rules);
        learned.learn(&common, &mut rules);
        assert!(rules.is_empty());
        learned.learn(&common, &mut rules);
        assert_eq!(rules.len(), 1);
    }

    #[test]
    fn wording_changes_and_endings_are_not_mishearings() {
        assert_eq!(sightings_needed(&fix("great", "excellent")), None);
        assert_eq!(sightings_needed(&fix("Kubernetes", "Kubernetes's")), None);
        assert_eq!(sightings_needed(&fix("report", "reports")), None);
        assert_eq!(sightings_needed(&fix("version two", "version 2")), None);
        assert_eq!(sightings_needed(&fix("al", "AI")), None);
    }

    #[test]
    fn a_capital_counts_only_mid_sentence() {
        assert_eq!(sightings_needed(&fix("github", "GitHub")), Some(2));
        let opening = Fix {
            sentence_start: true,
            ..fix("github", "GitHub")
        };
        assert_eq!(sightings_needed(&opening), None);
        assert_eq!(sightings_needed(&fix("GitHub", "github")), None);
        assert_eq!(sightings_needed(&fix("hello", "Hello")), Some(3));
    }

    #[test]
    fn fixing_what_a_learned_rule_wrote_takes_it_back_for_good() {
        let mut learned = Learned::default();
        let mut rules = vec![rule("my own", "rule")];
        learned.learn(&[fix("cooper netties", "Kubernetes")], &mut rules);
        assert_eq!(rules.len(), 2);
        let change = learned.learn(&[fix("Kubernetes", "cooper netties")], &mut rules);
        assert_eq!(change.unlearned, 1);
        assert_eq!(rules, vec![rule("my own", "rule")]);
        learned.learn(&[fix("cooper netties", "Kubernetes")], &mut rules);
        assert_eq!(rules.len(), 1, "a refused fix is not learned again");
    }

    #[test]
    fn a_wording_change_to_a_learned_word_keeps_the_rule() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        learned.learn(&[fix("cooper netties", "Kubernetes")], &mut rules);
        let change = learned.learn(&[fix("Kubernetes", "Kafka")], &mut rules);
        assert_eq!(change, Change::default());
        assert_eq!(rules.len(), 1);
    }

    #[test]
    fn the_users_own_rules_are_left_alone() {
        let mut learned = Learned::default();
        let mut rules = vec![rule("open ai", "Open AI")];
        let change = learned.learn(&[fix("Open AI", "OpenAI"), fix("open ai", "OpenAI")], &mut rules);
        assert_eq!(change, Change::default());
        assert_eq!(rules, vec![rule("open ai", "Open AI")]);
    }

    #[test]
    fn removing_a_learned_rule_in_the_words_list_refuses_it() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        learned.learn(&[fix("cooper netties", "Kubernetes")], &mut rules);
        rules.clear();
        assert!(learned.notice_removals(&rules));
        assert!(learned.added.is_empty());
        learned.learn(&[fix("cooper netties", "Kubernetes")], &mut rules);
        assert!(rules.is_empty());
        assert!(!learned.notice_removals(&rules));
    }

    #[test]
    fn a_full_words_list_is_never_overfilled() {
        let mut learned = Learned::default();
        let mut rules: Vec<WordReplacement> = (0..MAX_WORD_ENTRIES)
            .map(|n| rule(&format!("word{n}"), "x"))
            .collect();
        learned.learn(&[fix("cooper netties", "Kubernetes")], &mut rules);
        assert_eq!(rules.len(), MAX_WORD_ENTRIES);
        assert!(learned.added.is_empty());
    }

    // A different made-up word for each number: 0 is "zora", 1 is "zorb", 26 is "zorba".
    fn made_up(mut n: usize) -> String {
        let mut word = String::from("zor");
        loop {
            word.push(char::from(b'a' + (n % 26) as u8));
            n /= 26;
            if n == 0 {
                return word;
            }
        }
    }

    #[test]
    fn waiting_fixes_and_refusals_stay_bounded() {
        let mut learned = Learned::default();
        let mut rules = Vec::new();
        for n in 0..(MAX_SEEN + 20) {
            let heard = made_up(n);
            let fixed = heard.to_uppercase();
            learned.learn(&[fix(&heard, &fixed)], &mut rules);
        }
        assert!(rules.is_empty(), "a capital needs two sightings");
        assert_eq!(learned.seen.len(), MAX_SEEN);
        assert_eq!(learned.seen[0].heard, made_up(20), "the oldest went first");
        for n in 0..(MAX_REFUSED + 20) {
            learned.refuse(rule(&format!("w{n}"), "x"));
        }
        assert_eq!(learned.refused.len(), MAX_REFUSED);
    }
}
