//! Sprint 28h z170 (D58 (e)) — WHAT RECALLED KNOWLEDGE THIS SESSION HAS ALREADY BEEN SHOWN.
//!
//! A recall that repeats what the session was shown minutes ago adds nothing and fills the context: measured on 2026-11-27, nine of
//! ten characters pushed in by the recall had been shown before, and two "Prompt is too long" stalls came from one step whose many
//! calls each drew the same block. So each stored item is shown once per session, and no more than [`STEP_BUDGET_CHARS`] of it in one
//! step: the parallel calls of a step reach the hook within seconds of each other, so a step is read as [`STEP_WINDOW_MILLIS`].
//!
//! After a compaction the context no longer holds what was shown, so the memo is dropped then.
//!
//! **Best effort, failing OPEN**, as [`crate::areamemo`] does: a memo that cannot be read or written means an item is shown again.

#[cfg(test)]
use crate::testdir::TestDir;

use std::path::{Path, PathBuf};

use crate::state::StateDir;

/// How many characters of recalled knowledge one step may add.
pub const STEP_BUDGET_CHARS: usize = 8_000;

/// The span within which calls count as one step.
pub const STEP_WINDOW_MILLIS: u128 = 20_000;

fn file(state: &StateDir, session: &str) -> PathBuf {
    crate::areamemo::memo_dir(state, &crate::pipeline::sanitize_session(session)).join("shown-items")
}

fn starts_item(line: &str) -> bool {
    line.starts_with('[') || line.starts_with("In a similar situation:")
}

/// What identifies an item: its text up to the first mark of how it matched, which differs from question to question.
fn key_of(item: &str) -> String {
    let first = item.lines().next().unwrap_or("");
    let stored = first.split("  · ").next().unwrap_or(first).trim();
    let hash = stored.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}

/// A lock file held while the memo is read and written, because the calls of one step run as separate processes at once. Gives up
/// after a short wait and goes on without it.
struct Held(Option<PathBuf>);

impl Held {
    fn take(memo: &Path) -> Held {
        let lock = memo.with_extension("lock");
        for _ in 0..100 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
                Ok(_) => return Held(Some(lock)),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(3)),
            }
        }
        // A lock left by a process that died: take it away so it does not slow every later call.
        let _ = std::fs::remove_file(&lock);
        Held(None)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(lock) = &self.0 {
            let _ = std::fs::remove_file(lock);
        }
    }
}

/// A recall's answer in its three parts: the lines before the first item, the items (a row, with the lines that continue it), and
/// the closing search line. The one reading of the answer's shape, for this memo and for what a hire is given ([`crate::hire::rows`]).
pub(crate) fn parts(text: &str) -> (Vec<&str>, Vec<String>, Vec<&str>) {
    let mut heading: Vec<&str> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut closing: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.starts_with("SEARCHED:") {
            closing.push(line);
        } else if starts_item(line) {
            items.push(line.to_string());
        } else if let Some(item) = items.last_mut() {
            item.push('\n');
            item.push_str(line);
        } else {
            heading.push(line);
        }
    }
    (heading, items, closing)
}

/// The part of a recall's answer this session has not been shown and this step still has room for; `None` when no item of it is left.
/// The lines before the first item and the closing search line stay only beside an item. An answer with no item line is passed on as it is.
pub fn fresh(state: &StateDir, session: &str, text: &str, now_millis: u128) -> Option<String> {
    let (heading, items, closing) = parts(text);
    if items.is_empty() {
        return Some(text.to_string());
    }
    let memo = file(state, session);
    let _ = memo.parent().map(std::fs::create_dir_all);
    let _held = Held::take(&memo);
    let seen = std::fs::read_to_string(&memo).unwrap_or_default();
    let mut shown: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut used = 0usize;
    for line in seen.lines() {
        match line.split(' ').collect::<Vec<_>>().as_slice() {
            ["K", key] => {
                shown.insert((*key).to_string());
            }
            ["B", at, chars] => {
                if at.parse::<u128>().is_ok_and(|at| now_millis.saturating_sub(at) < STEP_WINDOW_MILLIS) {
                    used += chars.parse::<usize>().unwrap_or(0);
                }
            }
            _ => {}
        }
    }
    let mut added = String::new();
    let mut kept: Vec<String> = Vec::new();
    for item in items {
        let key = key_of(&item);
        if shown.contains(&key) {
            continue;
        }
        // One item larger than the whole budget is still shown when the step has had nothing, or it could never be shown at all.
        if used + item.len() > STEP_BUDGET_CHARS && used > 0 {
            continue;
        }
        used += item.len();
        added.push_str(&format!("K {key}\nB {now_millis} {}\n", item.len()));
        shown.insert(key);
        kept.push(item);
    }
    if kept.is_empty() {
        return None;
    }
    use std::io::Write;
    if let Ok(mut out) = std::fs::OpenOptions::new().append(true).create(true).open(&memo) {
        let _ = out.write_all(added.as_bytes());
    }
    let lines: Vec<&str> = heading.into_iter().chain(kept.iter().map(String::as_str)).chain(closing).collect();
    Some(lines.join("\n"))
}

/// Drop what a session was shown: after a compaction its context no longer holds it.
pub fn forget(state: &StateDir, session: &str) {
    let _ = std::fs::remove_file(file(state, session));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> (TestDir, StateDir) {
        let dir = TestDir::new("jawata-shownmemo");
        let state = StateDir::new(dir.to_path_buf());
        (dir, state)
    }

    const ANSWER: &str = "NOTHING IS ANCHORED TO THIS CUE\n[job] what greet is for  · [meaning-near]\nIn a similar situation: do not retry  · worked\nSEARCHED: experience 3 rows.";

    #[test]
    fn only_what_was_not_shown_comes_back_and_the_heading_stays_with_it() {
        let (_dir, home) = temp();
        assert_eq!(ANSWER, fresh(&home, "s1", ANSWER, 1_000).unwrap());
        assert!(fresh(&home, "s1", ANSWER, 2_000).is_none(), "every item was shown");
        let mixed = "[job] what greet is for  · [a different match]\n[job] something new";
        assert_eq!("[job] something new", fresh(&home, "s1", mixed, 3_000).unwrap(), "the same stored item however it matched");
        assert_eq!(ANSWER, fresh(&home, "s2", ANSWER, 4_000).unwrap(), "another session has seen nothing");
        forget(&home, "s1");
        assert_eq!(ANSWER, fresh(&home, "s1", ANSWER, 5_000).unwrap(), "and a dropped memo shows it again");
    }

    #[test]
    fn one_step_adds_no_more_than_its_budget_and_what_did_not_fit_comes_later() {
        let (_dir, home) = temp();
        let big = |n: usize| format!("[lesson] {n} {}", "x".repeat(5_000));
        let first = fresh(&home, "s1", &big(1), 1_000).unwrap();
        assert!(first.len() > 5_000);
        assert!(fresh(&home, "s1", &big(2), 1_500).is_none(), "the step's budget is spent");
        assert!(fresh(&home, "s1", &big(2), 1_000 + STEP_WINDOW_MILLIS + 1).is_some(), "a later step has room, and it was not marked shown");
    }

    #[test]
    fn calls_arriving_at_once_share_one_budget() {
        let (_dir, home) = temp();
        let path = home.clone();
        let given: Vec<bool> = std::thread::scope(|s| {
            (0..12)
                .map(|n| {
                    let path = path.clone();
                    s.spawn(move || fresh(&path, "s1", &format!("[lesson] {n} {}", "y".repeat(3_000)), 1_000).is_some())
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|t| t.join().unwrap())
                .collect()
        });
        assert_eq!(2, given.iter().filter(|g| **g).count(), "two of 3,000 characters fit in 8,000: {given:?}");
    }
}
