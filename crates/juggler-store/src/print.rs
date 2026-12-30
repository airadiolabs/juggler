//! Print setup (SPEC section 27): rules and priority lists, clocks,
//! breaknotes and the clock assignment grids as text. Q-129: the text is the setup file that
//! [`crate::import::setup_toml`] reads, so a printed setup can be read back.

use std::fmt::Write;

use juggler_core::clock::{Assignment, encode_position};
use juggler_core::{ClockCode, StationState, Weekday};

fn quote(s: &str) -> String {
    toml::Value::String(s.into()).to_string()
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = items.into_iter().map(|s| quote(&s)).collect();
    format!("[{}]", v.join(", "))
}

/// Policies used in the policy grid, in number order.
pub fn assigned_policies(st: &StationState) -> Vec<u8> {
    (1..=juggler_core::policy::POLICIES)
        .filter(|n| st.policy.grid.assigned(*n))
        .collect()
}

/// Clocks used in any assignment grid.
pub fn assigned_clocks(st: &StationState) -> Vec<ClockCode> {
    let mut v: Vec<ClockCode> = st
        .assignment
        .cells
        .values()
        .chain(st.grids.more.values().flat_map(|g| g.cells.values()))
        .copied()
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The rule settings and priority lists of policies `ns`, and the policy grid.
pub fn policies(st: &StationState, ns: &[u8]) -> String {
    let mut out = format!("# {} rules and priorities\n", st.info.call_letters);
    for &n in ns {
        let p = st.policy.set(n);
        let _ = write!(out, "\n[[policy]]\nnumber = {n}\n");
        if !p.name.is_empty() {
            let _ = writeln!(out, "name = {}", quote(&p.name));
        }
        let rules = crate::rules_text::encode(&p.rules);
        out.push('\n');
        out.push_str(&rules.replacen("[rules]", "[policy.rules]", 1));
        for (cat, l) in &p.priorities {
            let _ = write!(
                out,
                "\n[[policy.priority]]\ncategory = \"{cat}\"\nunbreakable = {}\nbreakable = {}\n",
                list(l.unbreakable.iter().map(|r| r.to_string())),
                list(l.breakable.iter().map(|r| r.to_string()))
            );
        }
    }
    out.push_str("\n[policy_grid]\n");
    for day in Weekday::ALL {
        let row: String = (0..24)
            .map(|h| (b'0' + st.policy.grid.get(day, h)) as char)
            .collect();
        let _ = writeln!(out, "{} = \"{row}\"", day.short());
    }
    out
}

/// Clocks `codes` with their positions, position rules, artists and floating rules.
pub fn clocks(st: &StationState, codes: &[ClockCode]) -> String {
    let mut out = format!("# {} clocks\n", st.info.call_letters);
    for code in codes {
        let Some(c) = st.clocks.get(code) else {
            continue;
        };
        let _ = write!(
            out,
            "\n[[clock]]\ncode = \"{code}\"\nname = {}\n",
            quote(&c.name)
        );
        if let Some(p) = c.policy {
            let _ = writeln!(out, "policy = {p}");
        }
        if !c.artists.is_empty() {
            let _ = writeln!(out, "artists = {}", list(c.artists.iter().cloned()));
        }
        if !c.floating.is_default() {
            let _ = writeln!(out, "floating = {}", quote(&c.floating.encode()));
        }
        let _ = writeln!(out, "positions = [");
        for (i, p) in c.positions.iter().enumerate() {
            let _ = writeln!(out, "  {},", quote(&encode_position(*p, &c.rules_at(i))));
        }
        out.push_str("]\n");
    }
    out
}

/// Every breaknote.
pub fn breaknotes(st: &StationState) -> String {
    let mut out = format!("# {} breaknotes\n", st.info.call_letters);
    for b in st.breaknotes.values() {
        let _ = write!(
            out,
            "\n[[breaknote]]\nid = {}\ntext = {}\nruntime = \"{}\"\nstopset = {}\n",
            b.id,
            quote(&b.text),
            b.runtime,
            b.stopset
        );
    }
    out
}

fn grid_rows(out: &mut String, a: &Assignment) {
    for day in Weekday::ALL {
        let row: Vec<String> = (0..24)
            .map(|h| a.get(day, h).map(|c| c.to_string()).unwrap_or(".".into()))
            .collect();
        let _ = writeln!(out, "{} = \"{}\"", day.short(), row.join(" "));
    }
}

/// The clock assignment grids 1–9, their names and the rotation.
pub fn grids(st: &StationState) -> String {
    let mut out = format!(
        "# {} clock assignment grids\n\n[assignment]\n",
        st.info.call_letters
    );
    grid_rows(&mut out, &st.assignment);
    for n in 1..=9u8 {
        let name = &st.grids.names[n as usize - 1];
        let more = st.grids.more.get(&n);
        if name.is_empty() && more.is_none() {
            continue;
        }
        let _ = write!(out, "\n[[grid]]\nnumber = {n}\n");
        if !name.is_empty() {
            let _ = writeln!(out, "name = {}", quote(name));
        }
        if let Some(g) = more {
            grid_rows(&mut out, g);
        }
    }
    let rot: Vec<String> = st.grids.rotation.iter().map(|n| n.to_string()).collect();
    let _ = write!(
        out,
        "\n[grids]\nrotation = [{}]\nanchor = \"{}\"\n",
        rot.join(", "),
        st.grids.anchor
    );
    if !st.grids.dates.is_empty() {
        out.push_str("\n[grids.dates]\n");
        for (d, n) in &st.grids.dates {
            let _ = writeln!(out, "{d} = {n}");
        }
    }
    out
}
