//! Disk images built for the tests from files, as tests/diskimages.py builds them: an ISO
//! 9660 CD, a FAT12 floppy, a booter. Only as much of each format as images.rs and DOSBox
//! Pure read: files at the top of the disk, 8.3 names, no dates that mean anything.

const SECTOR: usize = 2048;

fn both16(n: u16) -> Vec<u8> {
    [n.to_le_bytes(), n.to_be_bytes()].concat()
}

fn both32(n: u32) -> Vec<u8> {
    [n.to_le_bytes(), n.to_be_bytes()].concat()
}

fn record(name: &[u8], lba: u32, size: u32) -> Vec<u8> {
    let folder = name.len() == 1;
    let mut body = vec![0];
    body.extend([both32(lba), both32(size), vec![0; 7], vec![if folder { 2 } else { 0 }, 0, 0], both16(1)].concat());
    body.push(name.len() as u8);
    body.extend(name);
    let len = body.len() + 1 + (body.len() + 1) % 2;
    let mut rec = vec![len as u8];
    rec.extend(body);
    rec.resize(len, 0);
    rec
}

fn put(out: &mut [u8], at: usize, data: &[u8]) {
    out[at..at + data.len()].copy_from_slice(data);
}

/// An ISO 9660 image holding these files (8.3 names) at its top.
pub fn iso(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files = files.to_vec();
    files.sort();
    let root_lba = 20;
    let mut at = 21;
    let mut root = [record(b"\x00", root_lba, SECTOR as u32), record(b"\x01", root_lba, SECTOR as u32)].concat();
    let mut placed = Vec::new();
    for (n, d) in &files {
        root.extend(record(format!("{n};1").as_bytes(), at, d.len() as u32));
        placed.push(at as usize);
        at += (d.len().div_ceil(SECTOR)).max(1) as u32;
    }
    assert!(root.len() <= SECTOR, "one sector of directory");
    let mut pvd = vec![0u8; SECTOR];
    put(&mut pvd, 0, b"\x01CD001\x01");
    put(&mut pvd, 40, format!("{:32}", "PDTEST").as_bytes());
    put(&mut pvd, 80, &both32(at));
    put(&mut pvd, 120, &both16(1));
    put(&mut pvd, 124, &both16(1));
    put(&mut pvd, 128, &both16(SECTOR as u16));
    put(&mut pvd, 132, &both32(10));
    put(&mut pvd, 140, &18u32.to_le_bytes());
    put(&mut pvd, 148, &19u32.to_be_bytes());
    put(&mut pvd, 156, &record(b"\x00", root_lba, SECTOR as u32));
    pvd[881] = 1;
    let path = |lba: [u8; 4], one: [u8; 2]| [&[1, 0][..], &lba, &one, &[0, 0]].concat();
    let mut out = vec![0u8; at as usize * SECTOR];
    put(&mut out, 16 * SECTOR, &pvd);
    put(&mut out, 17 * SECTOR, b"\xffCD001\x01");
    put(&mut out, 18 * SECTOR, &path(root_lba.to_le_bytes(), 1u16.to_le_bytes()));
    put(&mut out, 19 * SECTOR, &path(root_lba.to_be_bytes(), 1u16.to_be_bytes()));
    put(&mut out, root_lba as usize * SECTOR, &root);
    for ((_, d), lba) in files.iter().zip(placed) {
        put(&mut out, lba * SECTOR, d);
    }
    out
}

/// An ISO's sectors as a raw 2352-byte track (MODE1/2352): 16 bytes before each sector's
/// data, the rest after it left empty.
pub fn raw_track(image: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; image.len().div_ceil(SECTOR) * 2352];
    for (n, s) in image.chunks(SECTOR).enumerate() {
        put(&mut out, n * 2352 + 16, s);
    }
    out
}

/// A 1.44 MB FAT12 floppy holding these files (8.3 names) at its top. `boot` is code put
/// after the BIOS parameter block (a boot sector that prints and stops).
pub fn floppy(files: &[(&str, &[u8])], boot: &[u8]) -> Vec<u8> {
    let mut files = files.to_vec();
    files.sort();
    let mut sector = vec![0u8; 512];
    put(&mut sector, 0, b"\xeb\x3c\x90PDTEST  ");
    let bpb: [&[u8]; 11] = [
        &512u16.to_le_bytes(),
        &[1],
        &1u16.to_le_bytes(),
        &[2],
        &224u16.to_le_bytes(),
        &2880u16.to_le_bytes(),
        &[0xF0],
        &9u16.to_le_bytes(),
        &18u16.to_le_bytes(),
        &2u16.to_le_bytes(),
        &[0; 4],
    ];
    put(&mut sector, 11, &bpb.concat());
    put(&mut sector, 36, b"\x00\x00\x29\x78\x56\x34\x12PDTEST     FAT12   ");
    put(&mut sector, 62, boot);
    put(&mut sector, 510, b"\x55\xaa");
    let mut fat: Vec<u16> = vec![0xFF0, 0xFFF];
    let mut root = vec![0u8; 224 * 32];
    let mut data = Vec::new();
    for (k, (name, d)) in files.iter().enumerate() {
        let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
        let clusters = d.len().div_ceil(512).max(1);
        let start = fat.len() as u16;
        fat.extend((1..clusters as u16).map(|c| start + c));
        fat.push(0xFFF);
        let mut entry = format!("{stem:8}{ext:3}\x20").into_bytes();
        entry.extend([0; 14]);
        entry.extend(start.to_le_bytes());
        entry.extend((d.len() as u32).to_le_bytes());
        put(&mut root, k * 32, &entry);
        data.extend_from_slice(d);
        data.resize(data.len().next_multiple_of(512).max((start as usize - 2 + clusters) * 512), 0);
    }
    let mut table = vec![0u8; 9 * 512];
    for (c, v) in fat.iter().enumerate() {
        let at = c * 3 / 2;
        if c & 1 == 1 {
            table[at] = table[at] & 0x0F | (v << 4) as u8;
            table[at + 1] = (v >> 4) as u8;
        } else {
            table[at] = *v as u8;
            table[at + 1] = table[at + 1] & 0xF0 | (v >> 8) as u8;
        }
    }
    let mut image = [sector, table.clone(), table, root, data].concat();
    image.resize(2880 * 512, 0);
    image
}

/// A boot sector's code: print BOOTED through the BIOS (INT 10h, AH=0Eh) and stop
/// (tests/diskimages.py has it by instruction).
pub const BOOTED: &[u8] = b"\x31\xc0\x8e\xd8\x31\xdb\xbe\x52\x7c\xac\x08\xc0\x74\xfe\xb4\x0e\xcd\x10\xeb\xf5BOOTED\x00";
