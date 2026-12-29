//! SAD disk images for MAME's SAM driver, which reads none.

/// A SAD image (a 22-byte header, then one side after the other) as MGT (the sides of each
/// track together). Some files named `.sad` are already raw MGT images of a whole disk.
pub(super) fn to_mgt(sad: &[u8]) -> Option<Vec<u8>> {
    let Some(header) = sad.get(..22).filter(|h| h.starts_with(b"Aley's disk backup")) else {
        return (sad.len() == 819_200).then(|| sad.to_vec());
    };
    let (sides, tracks, sectors) = (header[18] as usize, header[19] as usize, header[20] as usize);
    let track = sectors * header[21] as usize * 64;
    let body = sad.get(22..22 + sides * tracks * track)?;
    let order = (0..tracks).flat_map(|t| (0..sides).map(move |s| (s * tracks + t) * track));
    Some(order.flat_map(|at| &body[at..at + track]).copied().collect())
}

#[cfg(test)]
mod tests {
    use super::to_mgt;

    #[test]
    fn a_raw_disk_named_sad_is_taken_as_mgt() {
        let raw = vec![7u8; 819_200];
        assert_eq!(to_mgt(&raw), Some(raw.clone()));
        assert_eq!(to_mgt(&raw[..1000]), None);
    }
}
