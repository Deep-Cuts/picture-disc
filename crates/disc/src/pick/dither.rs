//! What a session reads differently of a picture dithered afresh every frame
//! (System.dithered, docs/n64.md).

use super::*;

impl<M: Machine> Session<M> {
    /// The measures of the pixels last read against the last sample's grid, and this sample's
    /// grid for its signature. A dithered system gives the grid as drawn too, the one the next
    /// sample is compared with.
    pub(super) fn measure(&mut self, previous: Option<&Grid>, cells: usize) -> (pixels::Measures, Grid, Option<Grid>) {
        let mut grid = Grid::default();
        if !self.system.dithered {
            return (self.sampler.measure(previous, cells, &mut grid), grid, None);
        }
        let mut drawn = Grid::default();
        let m = self.sampler.measure_dithered(previous, cells, &mut drawn, &mut grid);
        (m, grid, Some(drawn))
    }

    /// Whether two screens are one, past a dithered system's noise.
    pub(super) fn same_shots(&self, a: &Shot, b: &Shot) -> Result<bool, Error> {
        if a.data == b.data || !self.system.dithered {
            return Ok(a.data == b.data);
        }
        let (x, y) = (a.rgb(1)?, b.rgb(1)?);
        let apart = |p: u32, q: u32| [16, 8, 0].iter().any(|s| ((p >> s) & 0xFF).abs_diff((q >> s) & 0xFF) > pixels::DITHER);
        Ok(x.len() == y.len() && !x.iter().zip(&y).any(|(&p, &q)| apart(p, q)))
    }
}
