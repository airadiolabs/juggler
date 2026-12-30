//! The abstract cell grid every screen draws into. One cell is a character with an exact
//! foreground and background color. The grid knows nothing about windows or fonts.

use crate::theme::{Role, Style, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn packed(self) -> u32 {
        (self.0 as u32) << 16 | (self.1 as u32) << 8 | self.2 as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    pub bg: Rgb,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
}

/// Smallest grid the UI lays out for (SPEC section 3).
pub const MIN_COLS: usize = 80;
pub const MIN_ROWS: usize = 25;

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Grid {
        let blank = Cell {
            ch: ' ',
            fg: Rgb(0, 0, 0),
            bg: Rgb(0, 0, 0),
        };
        Grid {
            cols,
            rows,
            cells: vec![blank; cols * rows],
        }
    }
    pub fn cols(&self) -> usize {
        self.cols
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn get(&self, x: usize, y: usize) -> Option<&Cell> {
        (x < self.cols && y < self.rows).then(|| &self.cells[y * self.cols + x])
    }
    pub fn set(&mut self, x: usize, y: usize, cell: Cell) {
        if x < self.cols && y < self.rows {
            self.cells[y * self.cols + x] = cell;
        }
    }
    /// The characters of one row, for tests and the text dump.
    pub fn row_text(&self, y: usize) -> String {
        self.cells[y * self.cols..(y + 1) * self.cols]
            .iter()
            .map(|c| c.ch)
            .collect()
    }
    pub fn text(&self) -> String {
        (0..self.rows)
            .map(|y| self.row_text(y).trim_end().to_string() + "\n")
            .collect()
    }
}

/// Draws roles into a grid through a theme.
pub struct Canvas<'a> {
    pub grid: &'a mut Grid,
    pub theme: &'a Theme,
}

impl Canvas<'_> {
    pub fn cols(&self) -> usize {
        self.grid.cols
    }
    pub fn rows(&self) -> usize {
        self.grid.rows
    }
    pub fn put(&mut self, x: usize, y: usize, ch: char, s: Style) {
        let cell = Cell {
            ch,
            fg: self.theme.rgb(s.fg),
            bg: self.theme.rgb(s.bg),
        };
        self.grid.set(x, y, cell);
    }
    /// Write text, clipped at `max` columns; returns the columns used.
    pub fn text_max(&mut self, x: usize, y: usize, s: &str, style: Style, max: usize) -> usize {
        let mut n = 0;
        for c in s.chars() {
            if n >= max || x + n >= self.grid.cols {
                break;
            }
            self.put(x + n, y, c, style);
            n += 1;
        }
        n
    }
    pub fn text(&mut self, x: usize, y: usize, s: &str, style: Style) -> usize {
        self.text_max(x, y, s, style, usize::MAX)
    }
    pub fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, style: Style) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.put(xx, yy, ' ', style);
            }
        }
    }
    pub fn clear(&mut self, bg: Role) {
        let (c, r) = (self.grid.cols, self.grid.rows);
        self.fill(0, 0, c, r, Style::new(Role::Body, bg));
    }
    /// A double-line frame with a filled inside.
    /// A single-line box, filled.
    pub fn single_frame(&mut self, x: usize, y: usize, w: usize, h: usize, style: Style) {
        if w < 2 || h < 2 {
            return;
        }
        self.fill(x, y, w, h, style);
        for xx in x + 1..x + w - 1 {
            self.put(xx, y, '─', style);
            self.put(xx, y + h - 1, '─', style);
        }
        for yy in y + 1..y + h - 1 {
            self.put(x, yy, '│', style);
            self.put(x + w - 1, yy, '│', style);
        }
        self.put(x, y, '┌', style);
        self.put(x + w - 1, y, '┐', style);
        self.put(x, y + h - 1, '└', style);
        self.put(x + w - 1, y + h - 1, '┘', style);
    }

    pub fn frame(&mut self, x: usize, y: usize, w: usize, h: usize, style: Style) {
        if w < 2 || h < 2 {
            return;
        }
        self.fill(x, y, w, h, style);
        for xx in x + 1..x + w - 1 {
            self.put(xx, y, '═', style);
            self.put(xx, y + h - 1, '═', style);
        }
        for yy in y + 1..y + h - 1 {
            self.put(x, yy, '║', style);
            self.put(x + w - 1, yy, '║', style);
        }
        self.put(x, y, '╔', style);
        self.put(x + w - 1, y, '╗', style);
        self.put(x, y + h - 1, '╚', style);
        self.put(x + w - 1, y + h - 1, '╝', style);
    }
}
