//! The core's clock.
//!
//! DOSBox Pure reads the machine's real-time clock from the host's: libc's time() and
//! localtime() on every read. A game that seeds from it runs another way on every run,
//! and nothing inside the machine can set it; VICE seeds the random numbers it delays
//! keys by from it too. So the host puts its own time() in the core's table of imported
//! functions (its GOT): seconds from a fixed moment, counted in frames run (Core's
//! clock), and gmtime() for localtime(), so the host's time zone stays out too.

use std::collections::BTreeMap;
use std::ffi::{c_void, CStr};
use std::path::Path;

/// x86-64 and arm64: their GLOB_DAT and JUMP_SLOT relocation types.
fn slot_types(machine: u16) -> Option<[u32; 2]> {
    match machine {
        62 => Some([6, 7]),
        183 => Some([1025, 1026]),
        _ => None,
    }
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(d: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?))
}

struct Section {
    kind: u32,
    offset: usize,
    size: usize,
    link: usize,
    entsize: usize,
}

/// Where a shared library's GOT holds the address of each of these imported functions:
/// name -> offset from the library's load address. Read from its ELF file (64-bit,
/// little endian, x86-64 or arm64); empty for anything else.
pub fn got_slots(path: &Path, names: &[&str]) -> BTreeMap<String, u64> {
    std::fs::read(path).ok().and_then(|d| slots_in(&d, names)).unwrap_or_default()
}

fn slots_in(data: &[u8], names: &[&str]) -> Option<BTreeMap<String, u64>> {
    if data.len() < 64 || &data[..4] != b"\x7fELF" || data[4] != 2 || data[5] != 1 {
        return None;
    }
    let types = slot_types(u16_at(data, 18)?)?;
    let shoff = u64_at(data, 40)? as usize;
    let shentsize = u16_at(data, 58)? as usize;
    let shnum = u16_at(data, 60)? as usize;
    let mut sections = Vec::with_capacity(shnum);
    for i in 0..shnum {
        let at = shoff + i * shentsize;
        sections.push(Section {
            kind: u32_at(data, at + 4)?,
            offset: u64_at(data, at + 24)? as usize,
            size: u64_at(data, at + 32)? as usize,
            link: u32_at(data, at + 40)? as usize,
            entsize: u64_at(data, at + 56)? as usize,
        });
    }
    let mut out = BTreeMap::new();
    for s in &sections {
        if s.kind != 4 || s.entsize == 0 {
            continue; // SHT_RELA only
        }
        let symbols = sections.get(s.link)?; // its symbols (.dynsym)
        let strings = sections.get(symbols.link)?;
        let mut at = s.offset;
        while at < s.offset + s.size {
            let place = u64_at(data, at)?;
            let info = u64_at(data, at + 8)?;
            at += s.entsize;
            let (kind, sym) = ((info & 0xFFFF_FFFF) as u32, (info >> 32) as usize);
            if !types.contains(&kind) || sym == 0 {
                continue;
            }
            let name_at = strings.offset + u32_at(data, symbols.offset + sym * symbols.entsize)? as usize;
            let name = CStr::from_bytes_until_nul(data.get(name_at..)?).ok()?;
            let name: String = name.to_bytes().iter().map(|&b| b as char).collect(); // latin-1
            if names.contains(&name.as_str()) {
                out.insert(name, place);
            }
        }
    }
    Some(out)
}

/// Where the dynamic linker put a library opened with this handle (its link map's
/// l_addr), or None.
pub(crate) fn load_address(handle: *mut c_void) -> Option<usize> {
    let mut map: *mut usize = std::ptr::null_mut();
    // SAFETY: a handle dlopen gave; RTLD_DI_LINKMAP writes one pointer.
    let ok = unsafe { libc::dlinfo(handle, libc::RTLD_DI_LINKMAP, &mut map as *mut _ as *mut c_void) } == 0;
    if ok && !map.is_null() {
        // SAFETY: the link map the dynamic linker keeps for a loaded library; its first
        // field is l_addr.
        Some(unsafe { *map })
    } else {
        None
    }
}

/// Write a function's address into a GOT slot, making its page writable first (a
/// library linked with full RELRO has it read-only by now).
///
/// # Safety
/// `address` must be a GOT slot of a loaded library and `target` a function of the
/// signature the slot's import has.
pub(crate) unsafe fn point(address: usize, target: usize) -> Result<(), String> {
    let page = libc::sysconf(libc::_SC_PAGESIZE) as usize;
    let start = address & !(page - 1);
    if libc::mprotect(start as *mut c_void, address + 8 - start, libc::PROT_READ | libc::PROT_WRITE) != 0 {
        return Err("mprotect refused the GOT".into());
    }
    *(address as *mut usize) = target;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_elf() {
        assert!(slots_in(b"not an elf file at all, just some words to fill sixty-four bytes", &["time"]).is_none());
        assert!(got_slots(Path::new("/nonexistent"), &["time"]).is_empty());
        let png = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/dos-prompt.png");
        assert!(got_slots(Path::new(png), &["time"]).is_empty());
    }

    #[test]
    fn libc_imports() {
        // The test binary itself imports from libc through its GOT, as a core does.
        let me = std::env::current_exe().unwrap();
        let found = got_slots(&me, &["dlinfo", "mprotect"]);
        assert!(!found.is_empty(), "no GOT slots found in {me:?}");
    }
}
