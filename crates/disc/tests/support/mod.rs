//! What several test programs need: a folder of their own, zips, hashes.

#![allow(dead_code)]

use std::io::Write;
use std::path::PathBuf;

use sha1::{Digest, Sha1};

/// A DOS program: no new header.
pub fn exe() -> Vec<u8> {
    let mut b = b"MZ".to_vec();
    b.resize(64, 0);
    b
}

pub fn sha(b: &[u8]) -> String {
    Sha1::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// A fresh folder, gone with the test.
pub struct Tmp(pub PathBuf);

impl Tmp {
    pub fn new(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("pd-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    pub fn put(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        p
    }

    /// A file of `size` bytes that starts with `data`, sparse after it.
    pub fn sparse(&self, name: &str, data: &[u8], size: u64) -> PathBuf {
        let p = self.put(name, data);
        std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_len(size).unwrap();
        p
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A zip of these members in this order, deflated or stored, all dated `date` (DOS's form).
pub fn zipped(members: &[(&str, &[u8], bool)], date: u16) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data, deflate) in members {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let body = if *deflate {
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(data).unwrap();
            z.finish().unwrap()
        } else {
            data.to_vec()
        };
        let mut head = Vec::new();
        for v in [20, 0, if *deflate { 8 } else { 0 }, 0, date] {
            head.extend(u16::to_le_bytes(v));
        }
        for v in [crc.sum(), body.len() as u32, data.len() as u32] {
            head.extend(v.to_le_bytes());
        }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0; 2]);
        let at = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(body);
        central.extend(b"PK\x01\x02\x14\x00");
        central.extend(&head);
        central.extend([0; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([(members.len() as u16).to_le_bytes(), (members.len() as u16).to_le_bytes()].concat());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0; 2]);
    out
}

pub fn deflated(members: &[(&str, &[u8])]) -> Vec<u8> {
    zipped(&members.iter().map(|(n, d)| (*n, *d, true)).collect::<Vec<_>>(), 0x2A44)
}
