//! Reading libretro-database's clrmamepro DATs by hand: each reader matches what its regex
//! matches, scanning as `re.finditer` and `re.search` do.

use std::collections::BTreeSet;

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Python's `\s` on bytes.
fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c')
}

/// `\b` before a literal that starts with a word character.
fn starts_word(s: &[u8], i: usize) -> bool {
    i == 0 || !word(s[i - 1])
}

/// `\b` after a match that ends with a word character.
fn ends_word(s: &[u8], i: usize) -> bool {
    i >= s.len() || !word(s[i])
}

fn find(s: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    s.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

/// `((?:[^"\\]|\\.)*)"` from `i`, just after an opening quote: the closing quote's index.
fn quoted(s: &[u8], mut i: usize) -> Option<usize> {
    while i < s.len() {
        match s[i] {
            b'"' => return Some(i),
            b'\\' if i + 1 < s.len() => i += 2,
            b'\\' => return None,
            _ => i += 1,
        }
    }
    None
}

/// Every match of a pattern that starts with `lead` (`\b` before it when `bounded`), as
/// finditer finds them: `at` tries a match at a start and gives (its end, its value).
fn every<T>(s: &[u8], lead: &[u8], bounded: bool, at: impl Fn(usize) -> Option<(usize, T)>) -> Vec<T> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = find(s, lead, from) {
        match (!bounded || starts_word(s, i)).then(|| at(i)).flatten() {
            Some((end, v)) => {
                out.push(v);
                from = end.max(i + 1);
            }
            None => from = i + 1,
        }
    }
    out
}

/// The first match, as re.search finds it.
fn first<T>(s: &[u8], lead: &[u8], bounded: bool, at: impl Fn(usize) -> Option<(usize, T)>) -> Option<T> {
    let mut from = 0;
    while let Some(i) = find(s, lead, from) {
        if let Some((_, v)) = (!bounded || starts_word(s, i)).then(|| at(i)).flatten() {
            return Some(v);
        }
        from = i + 1;
    }
    None
}

/// `\bsha1\s+([0-9A-Fa-f]{40})\b`: every rom sha1, as written.
fn sha1_matches(dat: &[u8]) -> Vec<String> {
    every(dat, b"sha1", true, |i| {
        let mut j = i + 4;
        let ws = dat[j..].iter().take_while(|b| space(**b)).count();
        if ws == 0 {
            return None;
        }
        j += ws;
        let hex = dat.get(j..j + 40)?;
        (hex.iter().all(u8::is_ascii_hexdigit) && ends_word(dat, j + 40)).then(|| (j + 40, String::from_utf8_lossy(hex).into_owned()))
    })
}

/// Every rom sha1 a clrmamepro DAT gives, lower case, sorted, once each (lists::sha1s).
pub fn sha1s(dat: &[u8]) -> Vec<String> {
    sha1_matches(dat).into_iter().map(|s| s.to_lowercase()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// Every rom sha1 a Logiqx XML DAT gives (TOSEC's own, `sha1="..."`), lower case, sorted, once each.
pub fn xml_sha1s(dat: &[u8]) -> Vec<String> {
    every(dat, b"sha1=\"", true, |i| {
        let j = i + 6;
        let hex = dat.get(j..j + 40)?;
        (hex.iter().all(u8::is_ascii_hexdigit) && dat.get(j + 40) == Some(&b'"'))
            .then(|| (j + 41, String::from_utf8_lossy(hex).to_lowercase()))
    })
    .into_iter()
    .collect::<BTreeSet<_>>()
    .into_iter()
    .collect()
}

/// The sha1s of an entry's body, lower case, in order (takedowns::games).
pub fn sha1s_in_order(body: &[u8]) -> Vec<String> {
    sha1_matches(body).into_iter().map(|s| s.to_lowercase()).collect()
}

/// `\brom \((.*?)\)\s*\n`: the inside of every rom line.
pub fn roms(dat: &[u8]) -> Vec<&[u8]> {
    every(dat, b"rom (", true, |i| {
        let start = i + 5;
        let mut j = start;
        while let Some(close) = find(dat, b")", j) {
            let run = dat[close + 1..].iter().take_while(|b| space(**b)).count();
            if let Some(last) = dat[close + 1..close + 1 + run].iter().rposition(|b| *b == b'\n') {
                return Some((close + 1 + last + 1, &dat[start..close]));
            }
            j = close + 1;
        }
        None
    })
}

/// `\b<key> "((?:[^"\\]|\\.)*)"`, searched: the first such field's value.
pub fn quoted_field<'a>(s: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let lead = format!("{key} \"");
    first(s, lead.as_bytes(), true, |i| {
        let open = i + lead.len();
        quoted(s, open).map(|close| (close + 1, &s[open..close]))
    })
}

/// `\breleaseyear "([^"]*)"`, searched.
pub fn plain_field<'a>(s: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let lead = format!("{key} \"");
    first(s, lead.as_bytes(), true, |i| {
        let open = i + lead.len();
        find(s, b"\"", open).map(|close| (close + 1, &s[open..close]))
    })
}

/// `\bsize (\d+)\b`, searched: the size's digits.
fn size(s: &[u8]) -> Option<&[u8]> {
    first(s, b"size ", true, |i| {
        let j = i + 5;
        let n = s[j..].iter().take_while(|b| b.is_ascii_digit()).count();
        (n > 0 && ends_word(s, j + n)).then(|| (j + n, &s[j..j + n]))
    })
}

/// `\bcrc ([0-9A-Fa-f]{8})\b`, searched.
fn crc(s: &[u8]) -> Option<&[u8]> {
    first(s, b"crc ", true, |i| {
        let j = i + 4;
        let hex = s.get(j..j + 8)?;
        (hex.iter().all(u8::is_ascii_hexdigit) && ends_word(s, j + 8)).then_some((j + 8, hex))
    })
}

/// Whether a file name is a program (.exe, .com, .bat), case aside.
pub fn is_program(name: &[u8]) -> bool {
    let low = name.to_ascii_lowercase();
    [&b".exe"[..], b".com", b".bat"].iter().any(|x| low.ends_with(x))
}

/// Every program (.exe, .com, .bat) a clrmamepro DAT names, as `<crc32>:<size>` (crc32
/// lower case), sorted, once each (lists::program_keys).
pub fn program_keys(dat: &[u8]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for rom in roms(dat) {
        let (Some(name), Some(size), Some(crc)) = (quoted_field(rom, "name"), size(rom), crc(rom)) else { continue };
        if is_program(name) {
            let digits = String::from_utf8_lossy(size);
            let digits = digits.trim_start_matches('0');
            out.insert(format!("{}:{}", String::from_utf8_lossy(crc).to_lowercase(), if digits.is_empty() { "0" } else { digits }));
        }
    }
    out.into_iter().collect()
}

/// `game \(\s*name "((?:[^"\\]|\\.)*)"(.*?)\n\)`: every entry's name and body.
pub fn entries(dat: &[u8]) -> Vec<(String, &[u8])> {
    every(dat, b"game (", false, |i| {
        let mut j = i + 6;
        j += dat[j..].iter().take_while(|b| space(**b)).count();
        if !dat[j..].starts_with(b"name \"") {
            return None;
        }
        let open = j + 6;
        let close = quoted(dat, open)?;
        let end = find(dat, b"\n)", close + 1)?;
        Some((end + 2, (String::from_utf8_lossy(&dat[open..close]).into_owned(), &dat[close + 1..end])))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAT: &[u8] = b"clrmamepro (\n\tname \"x\"\n)\n\ngame (\n\tname \"Thwaite (World)\"\n\treleaseyear \"2011\"\n\
        \trom ( name \"Thwaite (World).nes\" size 40976 crc 0BCDEF12 sha1 AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA )\n)\n\n\
        game ( name \"Say \\\"Hi\\\"\"\n\trom ( name \"HI.EXE\" size 0012 crc 12345678 )\n\trom ( name \"hi.dat\" size 3 crc 11111111 )\n)\n";

    #[test]
    fn reads_a_dat() {
        assert_eq!(sha1s(DAT), ["a".repeat(40)]);
        assert_eq!(sha1s(b"xsha1 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), Vec::<String>::new());
        assert_eq!(sha1s(b"sha1 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), Vec::<String>::new());
        let e = entries(DAT);
        assert_eq!(e.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Thwaite (World)", "Say \\\"Hi\\\""]);
        assert_eq!(plain_field(e[0].1, "releaseyear"), Some(&b"2011"[..]));
        assert_eq!(roms(DAT).len(), 3);
        assert_eq!(quoted_field(roms(DAT)[0], "name"), Some(&b"Thwaite (World).nes"[..]));
        assert_eq!(program_keys(DAT), ["12345678:12"]);
    }
}
