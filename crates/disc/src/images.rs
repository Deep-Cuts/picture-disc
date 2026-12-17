//! Disk images (images.py): so far the cue sheet's tracks, which a scan reads to key a disc
//! by its first data track. ISO 9660 and FAT come with the DOS port (task bd3c3826).

use std::path::{Path, PathBuf};

/// A cue sheet's tracks as (file, mode), in order: ("GAME.BIN", "MODE1/2352"), as
/// images.cue_tracks' two regexes read them.
pub fn cue_tracks(cue: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for line in py_lines(cue) {
        let rest = line.trim_start_matches(py_space);
        if let Some(raw) = keyword(rest, "FILE") {
            let after = raw.trim_start_matches(py_space);
            if after.len() < raw.len() {
                // `FILE\s+(?:"([^"]+)"|(\S+))`: a quoted name of at least one character, else a word
                let quoted = after.strip_prefix('"').and_then(|q| q.find('"').filter(|&n| n > 0).map(|n| q[..n].to_string()));
                let word: String = after.chars().take_while(|c| !py_space(*c)).collect();
                let name = quoted.or_else(|| (!word.is_empty()).then_some(word));
                if let Some(name) = name {
                    current = Some(name);
                    continue;
                }
            }
        }
        if let Some(after) = keyword(rest, "TRACK") {
            // `TRACK\s+\d+\s+(\S+)`
            let a = after.trim_start_matches(py_space);
            if a.len() == after.len() {
                continue;
            }
            let digits = a.len() - a.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if digits == 0 {
                continue;
            }
            let b = &a[digits..];
            let c = b.trim_start_matches(py_space);
            if c.len() == b.len() {
                continue;
            }
            let mode: String = c.chars().take_while(|ch| !py_space(*ch)).collect();
            if let (false, Some(file)) = (mode.is_empty(), &current) {
                out.push((file.clone(), mode.to_uppercase()));
            }
        }
    }
    out
}

/// The text after a keyword at the start of `s`, any case.
fn keyword<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let head = s.get(..word.len())?;
    head.eq_ignore_ascii_case(word).then(|| &s[word.len()..])
}

/// Python's `\s` (and str.isspace) on a character.
pub fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// str.splitlines(): every line break Python knows, the breaks left out.
fn py_lines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r' && chars.peek().is_some_and(|(_, n)| *n == '\n') {
                chars.next();
                end += 1;
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// The file of a cue sheet's first data track (its first track, when every one is audio),
/// as the cue names it; None for a cue with no tracks.
pub fn first_data(cue: &str) -> Option<String> {
    let tracks = cue_tracks(cue);
    tracks.iter().find(|(_, mode)| mode != "AUDIO").or(tracks.first()).map(|(f, _)| f.clone())
}

/// A cue sheet's bytes as text, each byte a character (latin-1).
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// The files a cue sheet on disk names, beside it or in a folder under it: (the name as
/// the cue writes it, its path), each once, in its order. A name that differs only in case
/// from the file's finds it too. Err for a file that isn't there or isn't under the cue's
/// folder; an io::Error when the cue can't be read.
pub fn cue_paths(cue: &Path) -> std::io::Result<Result<Vec<(String, PathBuf)>, String>> {
    let text = latin1(&std::fs::read(cue)?);
    let folder = cue.parent().unwrap_or(Path::new(""));
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for (name, _) in cue_tracks(&text) {
        let rel = name.replace('\\', "/");
        let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
        if rel.starts_with('/') || parts.contains(&"..") {
            return Ok(Err(format!("the cue's {name} isn't beside it")));
        }
        let mut p = folder.to_path_buf();
        for part in &parts {
            p.push(part);
        }
        if !p.is_file() {
            let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
            let want = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let same: Vec<PathBuf> = std::fs::read_dir(&dir)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .filter(|q| q.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == want) && q.is_file())
                        .collect()
                })
                .unwrap_or_default();
            if same.len() != 1 {
                return Ok(Err(format!("the cue's {name} isn't there")));
            }
            p = same.into_iter().next().expect("one");
        }
        if !out.iter().any(|(n, _)| *n == name) {
            out.push((name, p));
        } else if let Some(e) = out.iter_mut().find(|(n, _)| *n == name) {
            e.1 = p; // a dict: the later path for a name wins, in the first one's place
        }
    }
    Ok(Ok(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_sheets() {
        let cue =
            "FILE \"Game (Track 1).bin\" BINARY\r\n  TRACK 01 AUDIO\r\nFILE GAME2.BIN BINARY\n  track 2 mode1/2352\n  INDEX 01 00:00:00\n";
        assert_eq!(
            cue_tracks(cue),
            vec![("Game (Track 1).bin".to_string(), "AUDIO".to_string()), ("GAME2.BIN".to_string(), "MODE1/2352".to_string())]
        );
        assert_eq!(first_data(cue).as_deref(), Some("GAME2.BIN"));
        assert_eq!(first_data("FILE a.bin BINARY\nTRACK 01 AUDIO\n").as_deref(), Some("a.bin"));
        assert_eq!(first_data("REM nothing\n"), None);
        assert_eq!(cue_tracks("TRACK 01 MODE1/2352\n"), vec![]);
        assert_eq!(cue_tracks("FILEx a\nTRACKS 1 x\n"), vec![]);
    }

    #[test]
    fn cue_files_on_disk() {
        let dir = std::env::temp_dir().join(format!("pd-cue-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/track.BIN"), b"x").unwrap();
        std::fs::write(dir.join("a.cue"), "FILE \"sub\\track.bin\" BINARY\nTRACK 01 MODE1/2352\n").unwrap();
        let got = cue_paths(&dir.join("a.cue")).unwrap().unwrap();
        assert_eq!(got, vec![("sub\\track.bin".to_string(), dir.join("sub/track.BIN"))]);
        std::fs::write(dir.join("b.cue"), "FILE \"../x.bin\" BINARY\nTRACK 01 MODE1/2352\n").unwrap();
        assert_eq!(cue_paths(&dir.join("b.cue")).unwrap().unwrap_err(), "the cue's ../x.bin isn't beside it");
        std::fs::write(dir.join("c.cue"), "FILE gone.bin BINARY\nTRACK 01 MODE1/2352\n").unwrap();
        assert_eq!(cue_paths(&dir.join("c.cue")).unwrap().unwrap_err(), "the cue's gone.bin isn't there");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
