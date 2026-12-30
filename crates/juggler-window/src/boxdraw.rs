//! Box-drawing (U+2500–U+257F) and block elements (U+2580–U+259F) drawn as exact geometry
//! into a cell-sized coverage tile. Every line sits at a position computed only from the cell
//! size, so neighbouring cells always meet on the same pixel rows and columns.

const N: u8 = 0; // none
const L: u8 = 1; // light
const H: u8 = 2; // heavy
const D: u8 = 3; // double

#[allow(dead_code)]
pub fn is_geometric(c: char) -> bool {
    matches!(c as u32, 0x2500..=0x259F) || SHAPES.contains(c)
}

/// Symbols the bundled font lacks, drawn as filled outlines.
const SHAPES: &str = "■▲►▼◄⇧♪≡♦★⚠";

/// The outline of a symbol as polygons in a unit square (x right, y down); the second list is
/// cut out of the first.
type Polygons = Vec<Vec<(f32, f32)>>;

fn shape(c: char) -> Option<(Polygons, Polygons)> {
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    Some(match c {
        '■' => (vec![rect(0.15, 0.15, 0.85, 0.85)], vec![]),
        '▲' => (vec![vec![(0.5, 0.1), (0.95, 0.9), (0.05, 0.9)]], vec![]),
        '▼' => (vec![vec![(0.05, 0.1), (0.95, 0.1), (0.5, 0.9)]], vec![]),
        '►' => (vec![vec![(0.1, 0.05), (0.9, 0.5), (0.1, 0.95)]], vec![]),
        '◄' => (vec![vec![(0.9, 0.05), (0.9, 0.95), (0.1, 0.5)]], vec![]),
        '♦' => (
            vec![vec![(0.5, 0.0), (0.95, 0.5), (0.5, 1.0), (0.05, 0.5)]],
            vec![],
        ),
        '≡' => (
            vec![
                rect(0.05, 0.15, 0.95, 0.27),
                rect(0.05, 0.44, 0.95, 0.56),
                rect(0.05, 0.73, 0.95, 0.85),
            ],
            vec![],
        ),
        '⇧' => (
            vec![
                vec![(0.5, 0.0), (1.0, 0.5), (0.72, 0.5), (0.72, 1.0)],
                vec![(0.72, 1.0), (0.28, 1.0), (0.28, 0.5), (0.0, 0.5)],
                vec![(0.0, 0.5), (0.5, 0.0), (0.72, 1.0)],
            ],
            vec![],
        ),
        '♪' => (
            vec![
                vec![
                    (0.1, 0.78),
                    (0.3, 0.66),
                    (0.55, 0.72),
                    (0.55, 0.86),
                    (0.35, 0.98),
                    (0.1, 0.92),
                ],
                rect(0.45, 0.05, 0.57, 0.8),
                vec![(0.57, 0.05), (0.9, 0.3), (0.9, 0.42), (0.57, 0.22)],
            ],
            vec![],
        ),
        '★' => {
            let mut p = Vec::new();
            for i in 0..10 {
                let r = if i % 2 == 0 { 0.5 } else { 0.2 };
                let a = std::f32::consts::PI * (i as f32 / 5.0) - std::f32::consts::FRAC_PI_2;
                p.push((0.5 + r * a.cos(), 0.55 + r * a.sin()));
            }
            (vec![p], vec![])
        }
        '⚠' => (
            vec![vec![(0.5, 0.0), (1.0, 0.95), (0.0, 0.95)]],
            vec![rect(0.44, 0.3, 0.56, 0.65), rect(0.44, 0.73, 0.56, 0.85)],
        ),
        _ => return None,
    })
}

fn inside(p: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut c = false;
    let n = p.len();
    for i in 0..n {
        let (a, b) = (p[i], p[(i + n - 1) % n]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

/// Fill a symbol into a square centred in the cell, four samples a pixel.
fn draw_shape(c: char, w: usize, h: usize, out: &mut [u8]) -> bool {
    let Some((fill, cut)) = shape(c) else {
        return false;
    };
    let side = (w as f32).min(h as f32 * 0.7);
    let (ox, oy) = ((w as f32 - side) / 2.0, (h as f32 - side) / 2.0);
    for y in 0..h {
        for x in 0..w {
            let mut n = 0;
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let u = (x as f32 + sx - ox) / side;
                let v = (y as f32 + sy - oy) / side;
                if fill.iter().any(|p| inside(p, u, v)) && !cut.iter().any(|p| inside(p, u, v)) {
                    n += 1;
                }
            }
            out[y * w + x] = (n * 255 / 4) as u8;
        }
    }
    true
}

/// Arms as [up, right, down, left].
fn arms(c: u32) -> Option<[u8; 4]> {
    Some(match c {
        0x2500 => [N, L, N, L],
        0x2501 => [N, H, N, H],
        0x2502 => [L, N, L, N],
        0x2503 => [H, N, H, N],
        0x250C => [N, L, L, N],
        0x250D => [N, H, L, N],
        0x250E => [N, L, H, N],
        0x250F => [N, H, H, N],
        0x2510 => [N, N, L, L],
        0x2511 => [N, N, L, H],
        0x2512 => [N, N, H, L],
        0x2513 => [N, N, H, H],
        0x2514 => [L, L, N, N],
        0x2515 => [L, H, N, N],
        0x2516 => [H, L, N, N],
        0x2517 => [H, H, N, N],
        0x2518 => [L, N, N, L],
        0x2519 => [L, N, N, H],
        0x251A => [H, N, N, L],
        0x251B => [H, N, N, H],
        0x251C => [L, L, L, N],
        0x251D => [L, H, L, N],
        0x251E => [H, L, L, N],
        0x251F => [L, L, H, N],
        0x2520 => [H, L, H, N],
        0x2521 => [H, H, L, N],
        0x2522 => [L, H, H, N],
        0x2523 => [H, H, H, N],
        0x2524 => [L, N, L, L],
        0x2525 => [L, N, L, H],
        0x2526 => [H, N, L, L],
        0x2527 => [L, N, H, L],
        0x2528 => [H, N, H, L],
        0x2529 => [H, N, L, H],
        0x252A => [L, N, H, H],
        0x252B => [H, N, H, H],
        0x252C => [N, L, L, L],
        0x252D => [N, L, L, H],
        0x252E => [N, H, L, L],
        0x252F => [N, H, L, H],
        0x2530 => [N, L, H, L],
        0x2531 => [N, L, H, H],
        0x2532 => [N, H, H, L],
        0x2533 => [N, H, H, H],
        0x2534 => [L, L, N, L],
        0x2535 => [L, L, N, H],
        0x2536 => [L, H, N, L],
        0x2537 => [L, H, N, H],
        0x2538 => [H, L, N, L],
        0x2539 => [H, L, N, H],
        0x253A => [H, H, N, L],
        0x253B => [H, H, N, H],
        0x253C => [L, L, L, L],
        0x253D => [L, L, L, H],
        0x253E => [L, H, L, L],
        0x253F => [L, H, L, H],
        0x2540 => [H, L, L, L],
        0x2541 => [L, L, H, L],
        0x2542 => [H, L, H, L],
        0x2543 => [H, L, L, H],
        0x2544 => [H, H, L, L],
        0x2545 => [L, L, H, H],
        0x2546 => [L, H, H, L],
        0x2547 => [H, H, L, H],
        0x2548 => [L, H, H, H],
        0x2549 => [H, L, H, H],
        0x254A => [H, H, H, L],
        0x254B => [H, H, H, H],
        0x2550 => [N, D, N, D],
        0x2551 => [D, N, D, N],
        0x2552 => [N, D, L, N],
        0x2553 => [N, L, D, N],
        0x2554 => [N, D, D, N],
        0x2555 => [N, N, L, D],
        0x2556 => [N, N, D, L],
        0x2557 => [N, N, D, D],
        0x2558 => [L, D, N, N],
        0x2559 => [D, L, N, N],
        0x255A => [D, D, N, N],
        0x255B => [L, N, N, D],
        0x255C => [D, N, N, L],
        0x255D => [D, N, N, D],
        0x255E => [L, D, L, N],
        0x255F => [D, L, D, N],
        0x2560 => [D, D, D, N],
        0x2561 => [L, N, L, D],
        0x2562 => [D, N, D, L],
        0x2563 => [D, N, D, D],
        0x2564 => [N, D, L, D],
        0x2565 => [N, L, D, L],
        0x2566 => [N, D, D, D],
        0x2567 => [L, D, N, D],
        0x2568 => [D, L, N, L],
        0x2569 => [D, D, N, D],
        0x256A => [L, D, L, D],
        0x256B => [D, L, D, L],
        0x256C => [D, D, D, D],
        // Rounded corners are drawn square in the spike.
        0x256D => [N, L, L, N],
        0x256E => [N, N, L, L],
        0x256F => [L, N, N, L],
        0x2570 => [L, L, N, N],
        0x2574 => [N, N, N, L],
        0x2575 => [L, N, N, N],
        0x2576 => [N, L, N, N],
        0x2577 => [N, N, L, N],
        0x2578 => [N, N, N, H],
        0x2579 => [H, N, N, N],
        0x257A => [N, H, N, N],
        0x257B => [N, N, H, N],
        0x257C => [N, H, N, L],
        0x257D => [L, N, H, N],
        0x257E => [N, L, N, H],
        0x257F => [H, N, L, N],
        _ => return None,
    })
}

/// Dashed lines: (horizontal?, weight, segments).
fn dashes(c: u32) -> Option<(bool, u8, usize)> {
    Some(match c {
        0x2504 => (true, L, 3),
        0x2505 => (true, H, 3),
        0x2506 => (false, L, 3),
        0x2507 => (false, H, 3),
        0x2508 => (true, L, 4),
        0x2509 => (true, H, 4),
        0x250A => (false, L, 4),
        0x250B => (false, H, 4),
        0x254C => (true, L, 2),
        0x254D => (true, H, 2),
        0x254E => (false, L, 2),
        0x254F => (false, H, 2),
        _ => return None,
    })
}

struct Tile<'a> {
    w: usize,
    h: usize,
    px: &'a mut [u8],
}

impl Tile<'_> {
    fn fill(&mut self, x0: usize, x1: usize, y0: usize, y1: usize, v: u8) {
        for y in y0.min(self.h)..y1.min(self.h) {
            for x in x0.min(self.w)..x1.min(self.w) {
                self.px[y * self.w + x] = v;
            }
        }
    }
}

/// Light line thickness for a cell; heavy is twice that, double is two light lines with a
/// light-width gap.
pub fn thickness(w: usize) -> usize {
    (w / 8).max(1)
}

/// (start, end) of a band of the given weight across a span of `len` pixels.
fn band(weight: u8, len: usize, t: usize) -> (usize, usize) {
    let bw = match weight {
        L => t,
        H => 2 * t,
        _ => 3 * t,
    };
    let s = len.saturating_sub(bw) / 2;
    (s, s + bw)
}

/// Draw `c` into `out` (w*h coverage bytes). Returns false if `c` is not geometric.
pub fn draw(c: char, w: usize, h: usize, out: &mut [u8]) -> bool {
    out.iter_mut().for_each(|p| *p = 0);
    if draw_shape(c, w, h, out) {
        return true;
    }
    let c = c as u32;
    let t = thickness(w);
    let mut tile = Tile { w, h, px: out };
    if let Some(a) = arms(c) {
        draw_arms(&mut tile, a, t);
        return true;
    }
    if let Some((horiz, weight, n)) = dashes(c) {
        let len = if horiz { w } else { h };
        let seg = len as f32 / n as f32;
        for i in 0..n {
            let a = (i as f32 * seg + seg * 0.2).round() as usize;
            let b = (i as f32 * seg + seg * 0.8).round() as usize;
            if horiz {
                let (y0, y1) = band(weight, h, t);
                tile.fill(a, b, y0, y1, 255);
            } else {
                let (x0, x1) = band(weight, w, t);
                tile.fill(x0, x1, a, b, 255);
            }
        }
        return true;
    }
    match c {
        0x2571..=0x2573 => {
            let tf = t as f32;
            for y in 0..h {
                for x in 0..w {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let len = ((w * w + h * h) as f32).sqrt();
                    // ╱: from (w,0) to (0,h); ╲: from (0,0) to (w,h)
                    let d1 = ((h as f32) * px + (w as f32) * py - (w * h) as f32).abs() / len;
                    let d2 = ((h as f32) * px - (w as f32) * py).abs() / len;
                    let d = match c {
                        0x2571 => d1,
                        0x2572 => d2,
                        _ => d1.min(d2),
                    };
                    let cov = (tf / 2.0 + 0.5 - d).clamp(0.0, 1.0);
                    tile.px[y * w + x] = (cov * 255.0) as u8;
                }
            }
            true
        }
        0x2580..=0x259F => {
            draw_block(&mut tile, c);
            true
        }
        _ => false,
    }
}

fn draw_arms(tile: &mut Tile, a: [u8; 4], t: usize) {
    let (w, h) = (tile.w, tile.h);
    let [up, right, down, left] = a;
    let has_v = up != N || down != N;
    let has_h = left != N || right != N;
    let v_double = up == D || down == D;
    let h_double = left == D || right == D;
    let v_both = up != N && down != N;
    let h_both = left != N && right != N;
    let v_single_present = (up != N && up != D) || (down != N && down != D);
    let h_single_present = (left != N && left != D) || (right != N && right != D);

    let (dx0, _) = band(D, w, t); // double band in x (vertical double lines)
    let (dy0, _) = band(D, h, t); // double band in y (horizontal double lines)

    // Extent of the vertical structure in x, used where horizontal arms meet it.
    let v_span = |which: &[u8]| -> Option<(usize, usize)> {
        which
            .iter()
            .filter(|&&wt| wt != N)
            .map(|&wt| band(wt, w, t))
            .reduce(|p, q| (p.0.min(q.0), p.1.max(q.1)))
    };
    let h_span = |which: &[u8]| -> Option<(usize, usize)> {
        which
            .iter()
            .filter(|&&wt| wt != N)
            .map(|&wt| band(wt, h, t))
            .reduce(|p, q| (p.0.min(q.0), p.1.max(q.1)))
    };
    let vs = v_span(&[up, down]);
    let hs = h_span(&[left, right]);

    // Horizontal arms.
    for (is_right, wt) in [(true, right), (false, left)] {
        if wt == N {
            continue;
        }
        let (y0, y1) = band(wt, h, t);
        let (x0, x1) = if wt != D && v_double {
            // Single meeting a double vertical: stop at the near line if the double passes
            // through, otherwise run across it and cap it.
            if v_both {
                if is_right {
                    (dx0 + 2 * t, w)
                } else {
                    (0, dx0 + t)
                }
            } else if is_right {
                (dx0, w)
            } else {
                (0, dx0 + 3 * t)
            }
        } else if let Some((sx0, sx1)) = vs {
            if is_right { (sx0, w) } else { (0, sx1) }
        } else {
            let (c0, c1) = band(wt, w, t);
            if is_right { (c0, w) } else { (0, c1) }
        };
        tile.fill(x0, x1, y0, y1, 255);
    }
    // Vertical arms.
    for (is_down, wt) in [(true, down), (false, up)] {
        if wt == N {
            continue;
        }
        let (x0, x1) = band(wt, w, t);
        let (y0, y1) = if wt != D && h_double {
            if h_both {
                if is_down {
                    (dy0 + 2 * t, h)
                } else {
                    (0, dy0 + t)
                }
            } else if is_down {
                (dy0, h)
            } else {
                (0, dy0 + 3 * t)
            }
        } else if let Some((sy0, sy1)) = hs {
            if is_down { (sy0, h) } else { (0, sy1) }
        } else {
            let (c0, c1) = band(wt, h, t);
            if is_down { (c0, h) } else { (0, c1) }
        };
        tile.fill(x0, x1, y0, y1, 255);
    }
    // Cut the gaps out of double arms.
    if h_double {
        let (gy0, gy1) = (dy0 + t, dy0 + 2 * t);
        let v_single_breaks = v_single_present && (!h_both || v_both);
        let (lx0, lx1) = band(L, w, t);
        for (is_right, wt) in [(true, right), (false, left)] {
            if wt != D {
                continue;
            }
            let (x0, x1) = if v_double {
                if is_right {
                    (dx0 + t, w)
                } else {
                    (0, dx0 + 2 * t)
                }
            } else if v_single_breaks {
                let (sx0, sx1) = vs.unwrap_or((lx0, lx1));
                if is_right { (sx1, w) } else { (0, sx0) }
            } else {
                (0, w)
            };
            tile.fill(x0, x1, gy0, gy1, 0);
        }
    }
    if v_double {
        let (gx0, gx1) = (dx0 + t, dx0 + 2 * t);
        let h_single_breaks = h_single_present && (!v_both || h_both);
        let (ly0, ly1) = band(L, h, t);
        for (is_down, wt) in [(true, down), (false, up)] {
            if wt != D {
                continue;
            }
            let (y0, y1) = if h_double {
                if is_down {
                    (dy0 + t, h)
                } else {
                    (0, dy0 + 2 * t)
                }
            } else if h_single_breaks {
                let (sy0, sy1) = hs.unwrap_or((ly0, ly1));
                if is_down { (sy1, h) } else { (0, sy0) }
            } else {
                (0, h)
            };
            tile.fill(gx0, gx1, y0, y1, 0);
        }
    }
    let _ = (has_v, has_h);
}

fn draw_block(tile: &mut Tile, c: u32) {
    let (w, h) = (tile.w, tile.h);
    let frac_h = |k: usize| (h as f32 * k as f32 / 8.0).round() as usize;
    let frac_w = |k: usize| (w as f32 * k as f32 / 8.0).round() as usize;
    let yh = h - frac_h(4); // split between upper and lower halves
    let xh = frac_w(4); // split between left and right halves
    match c {
        0x2580 => tile.fill(0, w, 0, yh, 255),
        0x2581..=0x2588 => {
            let k = (c - 0x2580) as usize;
            tile.fill(0, w, h - frac_h(k), h, 255);
        }
        0x2589..=0x258F => {
            let k = (0x2590 - c) as usize;
            tile.fill(0, frac_w(k), 0, h, 255);
        }
        0x2590 => tile.fill(xh, w, 0, h, 255),
        0x2591..=0x2593 => {
            let v = [64u8, 128, 191][(c - 0x2591) as usize];
            tile.fill(0, w, 0, h, v);
        }
        0x2594 => tile.fill(0, w, 0, frac_h(1), 255),
        0x2595 => tile.fill(w - frac_w(1), w, 0, h, 255),
        0x2596..=0x259F => {
            // Quadrant bits: UL, UR, LL, LR.
            let q: u8 = match c {
                0x2596 => 0b0010,
                0x2597 => 0b0001,
                0x2598 => 0b1000,
                0x2599 => 0b1011,
                0x259A => 0b1001,
                0x259B => 0b1110,
                0x259C => 0b1101,
                0x259D => 0b0100,
                0x259E => 0b0110,
                _ => 0b0111,
            };
            if q & 0b1000 != 0 {
                tile.fill(0, xh, 0, yh, 255);
            }
            if q & 0b0100 != 0 {
                tile.fill(xh, w, 0, yh, 255);
            }
            if q & 0b0010 != 0 {
                tile.fill(0, xh, yh, h, 255);
            }
            if q & 0b0001 != 0 {
                tile.fill(xh, w, yh, h, 255);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(c: char, w: usize, h: usize) -> Vec<u8> {
        let mut v = vec![0; w * h];
        assert!(draw(c, w, h, &mut v));
        v
    }

    fn row(t: &[u8], w: usize, y: usize) -> Vec<bool> {
        (0..w).map(|x| t[y * w + x] > 0).collect()
    }
    fn col(t: &[u8], w: usize, h: usize, x: usize) -> Vec<bool> {
        (0..h).map(|y| t[y * w + x] > 0).collect()
    }

    /// Every pair of chars that should connect horizontally must have identical coverage on
    /// the shared edge columns, at every cell size.
    #[test]
    fn edges_join_at_many_sizes() {
        let right_conn = [
            '─', '━', '┌', '┏', '├', '┼', '╋', '═', '╔', '╠', '╬', '╦', '╤', '╒',
        ];
        let left_conn = [
            '─', '━', '┐', '┓', '┤', '┼', '╋', '═', '╗', '╣', '╬', '╦', '╤', '╕',
        ];
        for (w, h) in [
            (7, 15),
            (8, 16),
            (10, 21),
            (12, 26),
            (17, 36),
            (24, 50),
            (40, 84),
        ] {
            for &a in &right_conn {
                for &b in &left_conn {
                    let wa = arms(a as u32).unwrap()[1];
                    let wb = arms(b as u32).unwrap()[3];
                    if wa != wb {
                        continue;
                    }
                    let ta = render(a, w, h);
                    let tb = render(b, w, h);
                    assert_eq!(
                        col(&ta, w, h, w - 1),
                        col(&tb, w, h, 0),
                        "{a}{b} at {w}x{h}"
                    );
                }
            }
            let down_conn = ['│', '┌', '┬', '║', '╔', '╦', '╥'];
            let up_conn = ['│', '└', '┴', '║', '╚', '╩', '╨'];
            for &a in &down_conn {
                for &b in &up_conn {
                    if arms(a as u32).unwrap()[2] != arms(b as u32).unwrap()[0] {
                        continue;
                    }
                    let ta = render(a, w, h);
                    let tb = render(b, w, h);
                    assert_eq!(row(&ta, w, h - 1), row(&tb, w, 0), "{a}/{b} at {w}x{h}");
                }
            }
        }
    }

    #[test]
    fn half_blocks_tile_exactly() {
        for (w, h) in [(7, 15), (12, 26), (17, 37)] {
            let up = render('▀', w, h);
            let lo = render('▄', w, h);
            for i in 0..w * h {
                assert!((up[i] > 0) ^ (lo[i] > 0), "▀▄ overlap or gap at {w}x{h}");
            }
        }
    }
}
