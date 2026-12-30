//! Where a finished grid goes. The window crate implements this on the GPU; [`MemBackend`]
//! keeps the frame in memory for tests and benchmarks.

use crate::grid::Grid;

pub trait GridBackend {
    /// Show `grid`, writing only cells that changed since the last frame.
    fn present(&mut self, grid: &Grid);
}

/// In-memory backend: keeps the front buffer and counts what each frame changed.
#[derive(Default)]
pub struct MemBackend {
    front: Option<Grid>,
    pub frames: u64,
    pub cells_written: u64,
}

impl MemBackend {
    pub fn front(&self) -> Option<&Grid> {
        self.front.as_ref()
    }
}

impl GridBackend for MemBackend {
    fn present(&mut self, grid: &Grid) {
        self.frames += 1;
        match &mut self.front {
            Some(f) if f.cols() == grid.cols() && f.rows() == grid.rows() => {
                for y in 0..grid.rows() {
                    for x in 0..grid.cols() {
                        let c = *grid.get(x, y).unwrap();
                        if f.get(x, y) != Some(&c) {
                            f.set(x, y, c);
                            self.cells_written += 1;
                        }
                    }
                }
            }
            _ => {
                self.cells_written += grid.cells().len() as u64;
                self.front = Some(grid.clone());
            }
        }
    }
}
