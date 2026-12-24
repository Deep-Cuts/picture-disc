//! Games removed outright: never captured, never given a formula, never picked or published.
//!
//! These are sexual games built around minors or non-consent. The list holds only hashes, a
//! day and a short reason, never a name or a picture. `excluded.tsv` beside this file is
//! compiled in, so a copy that turns up again is refused by every build of Picture Disc; a
//! work folder's own `excluded.tsv` adds more. Ordinary adult games are not on it (adult.rs).
//!
//! A line is tab-separated: `system`, `sha1`, `day`, `reason` (`# ` lines are comments).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use crate::verdicts::py_lines;

pub const BUILT_IN: &str = include_str!("excluded.tsv");

fn sha1s(text: &str) -> impl Iterator<Item = String> + '_ {
    py_lines(text)
        .into_iter()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(1))
        .map(str::to_lowercase)
}

static BUILT: LazyLock<BTreeSet<String>> = LazyLock::new(|| sha1s(BUILT_IN).collect());

/// Whether a dump is on the list every build carries.
pub fn built_in(sha1: &str) -> bool {
    BUILT.contains(sha1)
}

/// The compiled list and the work folder's own.
pub fn set(work: &Path) -> BTreeSet<String> {
    let mut out = BUILT.clone();
    if let Ok(text) = std::fs::read_to_string(work.join("excluded.tsv")) {
        out.extend(sha1s(&text));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_hashes_only() {
        assert_eq!(BUILT.len(), 3);
        assert!(built_in("406108bcea8f98c5badab98e42c881f2998b89b2"));
        assert!(BUILT.iter().all(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())));
        let dir = std::env::temp_dir().join(format!("pd-exclude-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("excluded.tsv"), format!("# x\nc64\t{}\t2027-01-01\tremoved\n", "A".repeat(40))).unwrap();
        assert!(set(&dir).contains(&"a".repeat(40)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
