//! Big states kept in an unnamed file instead of memory.
//!
//! A line keeps a state a second, and a DOS game that fills its 16 MB saves states of up
//! to 11 MB: Liquid War's 90 s walk kept 87 of them, 675 MB, and its child ran out of
//! memory under the 768 MB cap (2026-12-16). A state under SPILL stays in memory.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::rc::Rc;

/// A state this big or bigger is kept on disk, not in memory.
pub const SPILL: usize = 1 << 20;

/// A saved state: its bytes, or where a Spill's file keeps them.
#[derive(Clone, Debug)]
pub enum State {
    Memory(Vec<u8>),
    Disk { file: Rc<File>, at: u64, size: usize },
}

impl State {
    pub fn len(&self) -> usize {
        match self {
            State::Memory(b) => b.len(),
            State::Disk { size, .. } => *size,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The state's bytes, read back when they were kept on disk.
    pub fn bytes(&self) -> io::Result<std::borrow::Cow<'_, [u8]>> {
        match self {
            State::Memory(b) => Ok(b.into()),
            State::Disk { file, at, size } => {
                let mut out = vec![0; *size];
                file.read_exact_at(&mut out, *at).map_err(|e| io::Error::new(e.kind(), "a state kept on disk came back short"))?;
                Ok(out.into())
            }
        }
    }
}

/// Big states kept in an unnamed temporary file instead of memory. A line keeps a state a
/// second, and a DOS game that fills its 16 MB saves states of up to 11 MB: Liquid War's 90 s
/// walk kept 87 of them, 675 MB, and its child ran out of memory under the 768 MB cap
/// (2026-12-16). A state under SPILL stays as it is. `keep` gives the state or a stand-in for
/// it, which Core::restore takes as it takes the bytes; the file goes with the process. They sit
/// in an unnamed file (O_TMPFILE) in `folder`, the run's own.
pub struct Spill {
    folder: PathBuf,
    file: Option<(Rc<File>, u64)>,
}

impl Spill {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Spill { folder: folder.into(), file: None }
    }

    /// The state as it is when under SPILL, else written to the file.
    pub fn keep(&mut self, state: Vec<u8>) -> io::Result<State> {
        if state.len() < SPILL {
            return Ok(State::Memory(state));
        }
        self.put(&state)
    }

    /// A state written to the file whatever its size: one of hundreds.
    pub fn put(&mut self, state: &[u8]) -> io::Result<State> {
        if self.file.is_none() {
            self.file = Some((Rc::new(crate::sys::unnamed_file(&self.folder)?), 0));
        }
        let (file, end) = self.file.as_mut().expect("opened above");
        let at = *end;
        file.write_all_at(state, at)?;
        *end += state.len() as u64;
        Ok(State::Disk { file: file.clone(), at, size: state.len() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_stays_big_spills() {
        let mut s = Spill::new(std::env::temp_dir());
        let small = s.keep(vec![1, 2, 3]).unwrap();
        assert!(matches!(small, State::Memory(_)));
        let big: Vec<u8> = (0..SPILL + 7).map(|i| (i % 251) as u8).collect();
        let a = s.keep(big.clone()).unwrap();
        let b = s.keep(big.iter().rev().copied().collect()).unwrap();
        assert!(matches!(a, State::Disk { .. }));
        assert_eq!(a.len(), big.len());
        assert_eq!(&*a.bytes().unwrap(), &big[..]);
        assert_eq!(b.bytes().unwrap()[0], big[big.len() - 1]);
    }
}
