//! Draw screens as the window would, without opening one.
//!
//! `preview STATION WxH OUT.ppm [KEY…]` opens a copy of the station, types the keys and writes
//! the frame as a PPM image, and its characters as OUT.ppm.txt.
//! `preview STATION WxH DIR --all` writes every screen a menu opens, one image per menu path.

use juggler_ui::screens::menu::{MAIN, MenuDef, Target};
use juggler_ui::testing::Harness;

fn harness(station: &str) -> Result<Harness, String> {
    let copy = std::env::temp_dir().join(format!("juggler-preview-{}.juggler", std::process::id()));
    std::fs::copy(station, &copy).map_err(|e| e.to_string())?;
    let (st, writer) = juggler_store::open(&copy, |_| {}).map_err(|e| e.to_string())?;
    writer.close().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&copy);
    let today = juggler_core::Date::from_ymd(2026, 10, 12).unwrap();
    Ok(Harness::new(st, today))
}

fn write(h: &Harness, w: u32, ht: u32, out: &str) -> Result<(), String> {
    let grid = h.screen(80, 25);
    // The characters too, beside the image.
    std::fs::write(format!("{out}.txt"), grid.text()).map_err(|e| e.to_string())?;
    let (pw, ph, rgb) = juggler_window::preview(&grid, w, ht)?;
    let mut ppm = format!("P6\n{pw} {ph}\n255\n").into_bytes();
    ppm.extend_from_slice(&rgb);
    std::fs::write(out, ppm).map_err(|e| e.to_string())
}

fn walk(def: &'static MenuDef, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    for (i, (_, _, target)) in def.options.iter().enumerate() {
        path.push((i + 1).to_string());
        match target {
            Target::Menu(sub) => {
                out.push(path.clone());
                walk(sub, path, out)
            }
            Target::Open(_) => out.push(path.clone()),
        }
        path.pop();
    }
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [station, size, out, keys @ ..] = a.as_slice() else {
        return Err(
            "usage: preview STATION WxH OUT.ppm [KEY…] | preview STATION WxH DIR --all".into(),
        );
    };
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
        .ok_or("size is WxH")?;
    if keys.first().map(String::as_str) == Some("--all") {
        let mut paths = Vec::new();
        walk(&MAIN, &mut Vec::new(), &mut paths);
        std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
        for p in paths {
            let mut hn = harness(station)?;
            let ks: Vec<&str> = p.iter().map(String::as_str).collect();
            hn.keys(&ks);
            write(&hn, w, h, &format!("{out}/{}.ppm", p.join("-")))?;
        }
        return Ok(());
    }
    let mut hn = harness(station)?;
    for k in keys {
        hn.key(k);
    }
    write(&hn, w, h, out)
}
