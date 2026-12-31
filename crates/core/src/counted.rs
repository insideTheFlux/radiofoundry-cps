// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! What an import says it changed or left out: "1 channel was left out.", "12 channels were left out." A line break in
//! such a text parts the note from more about it.

/// `n` and what follows it. `many` is written for many, with `(s)` after each noun that `n` counts.
pub(crate) fn counted(n: usize, many: &str) -> String {
    let (note, more) = many.split_at(many.find('\n').unwrap_or(many.len()));
    let note = if n == 1 {
        note.replace("(s)", "").replace(" were ", " was ").replace(" have ", " has ")
    } else {
        note.replace("(s)", "s")
    };
    format!("{n} {note}{more}")
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn one_is_not_many() {
        assert_eq!(counted(1, "name(s) were too long and were shortened."), "1 name was too long and was shortened.");
        assert_eq!(counted(3, "name(s) were too long and were shortened."), "3 names were too long and were shortened.");
        assert_eq!(counted(1, "system(s) have keys.\nThe files have none."), "1 system has keys.\nThe files have none.");
        assert_eq!(counted(0, "zone(s) did not fit."), "0 zones did not fit.");
    }

    /// Every note of every import and export reads well for one and for many, and its first line is short.
    #[test]
    fn every_note_is_a_short_line() {
        use crate::{chirp, g77, merge, qdmr, stock_dm32};
        let texts = |n| {
            let mut all: Vec<String> = stock_dm32::Note::ALL.iter().map(|x| x.text(n)).collect();
            all.extend(chirp::Note::ALL.iter().map(|x| x.text(n)));
            all.extend(qdmr::Note::ALL.iter().map(|x| x.text(n)));
            all.extend(g77::Note::ALL.iter().map(|x| x.text(n)));
            all.extend(merge::Note::ALL.iter().map(|x| x.text(n)));
            all
        };
        for t in texts(1).iter().chain(&texts(12)) {
            assert!(!t.contains("(s)") && t.ends_with('.'), "{t}");
            let first = t.lines().next().unwrap();
            assert!(first.chars().count() <= 90 && first.ends_with('.') && t.lines().count() <= 2, "{t}");
        }
        for t in texts(1).iter().filter(|t| t.starts_with("1 ")) {
            let first = t.lines().next().unwrap();
            assert!(!first.contains(" were ") && !first.contains(" have "), "{t}");
            assert!(!first.split_whitespace().nth(1).unwrap().ends_with("ies"), "{t}");
        }
    }
}
