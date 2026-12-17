//! Publishing's local file: `<work>/refused.tsv`, the takes the last publish left out and
//! why (publish.py). Publishing itself comes with task d664c3f5.

use std::path::Path;

pub const REFUSED_HEADER: &str = "# Picture Disc refused, format 1: system, sha1, kind, take, why (local, never published)";

/// A refused take: system, sha1, kind, take, why.
pub type Refusal = [String; 5];

/// Write refused.tsv: its header, then a line a take, sorted.
pub fn write_refused(work: &Path, refused: &[Refusal]) -> std::io::Result<()> {
    let mut rows: Vec<&Refusal> = refused.iter().collect();
    rows.sort();
    let lines: Vec<String> = std::iter::once(REFUSED_HEADER.to_string()).chain(rows.iter().map(|r| r.join("\t"))).collect();
    std::fs::create_dir_all(work)?;
    std::fs::write(work.join("refused.tsv"), lines.join("\n") + "\n")
}

/// refused.tsv's lines, comments left out; a line of another width is left out.
pub fn read_refused(work: &Path) -> std::io::Result<Vec<Refusal>> {
    let text = std::fs::read_to_string(work.join("refused.tsv"))?;
    Ok(text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| <[&str; 5]>::try_from(l.split('\t').collect::<Vec<_>>()).ok())
        .map(|cells| cells.map(String::from))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused() {
        let dir = std::env::temp_dir().join(format!("pd-refused-{}", std::process::id()));
        let row = |s: &str, why: &str| [s, "a", "title", "1", why].map(String::from);
        write_refused(&dir, &[row("nes", "no verdict"), row("gb", "unlisted")]).unwrap();
        let text = std::fs::read_to_string(dir.join("refused.tsv")).unwrap();
        assert_eq!(text, format!("{REFUSED_HEADER}\ngb\ta\ttitle\t1\tunlisted\nnes\ta\ttitle\t1\tno verdict\n"));
        assert_eq!(read_refused(&dir).unwrap(), vec![row("gb", "unlisted"), row("nes", "no verdict")]);
        write_refused(&dir, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("refused.tsv")).unwrap(), format!("{REFUSED_HEADER}\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
