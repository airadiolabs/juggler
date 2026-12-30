//! Rule settings as TOML: the `[rules]` table of a setup file, and the form the station file
//! stores them in. One parser and one writer serve both.

use std::fmt::Write as _;

use juggler_core::ids::{CatCode, LEVELS, LevelKey};
use juggler_core::rules::*;

/// `H:MM` (or `HH:MM`).
pub fn parse_hm(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (m < 60).then_some(h * 3600 + m * 60)
}

/// `D:HH:MM`.
pub fn parse_dhm(s: &str) -> Option<u32> {
    let mut it = s.trim().split(':');
    let (d, h, m): (u32, u32, u32) = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    (it.next().is_none() && h < 24 && m < 60).then_some(d * 86_400 + h * 3600 + m * 60)
}

pub fn hm(secs: u32) -> String {
    format!("{}:{:02}", secs / 3600, secs % 3600 / 60)
}

pub fn dhm(secs: u32) -> String {
    format!(
        "{}:{:02}:{:02}",
        secs / 86_400,
        secs % 86_400 / 3600,
        secs % 3600 / 60
    )
}

pub fn parse_spacing(s: &str) -> Option<Spacing> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(n) = s.strip_prefix("in a row") {
        return n
            .trim()
            .parse()
            .ok()
            .filter(|n| *n > 0)
            .map(Spacing::InARow);
    }
    let (n, unit) = s.split_once(' ')?;
    match unit.trim() {
        "min" | "minutes" => n.parse().ok().map(Spacing::Minutes),
        "pos" | "positions" => n.parse().ok().map(Spacing::Positions),
        _ => None,
    }
}

pub fn spacing(s: Spacing) -> String {
    match s {
        Spacing::InARow(n) => format!("in a row {n}"),
        Spacing::Minutes(n) => format!("{n} min"),
        Spacing::Positions(n) => format!("{n} positions"),
    }
}

fn tempo(s: &str) -> Option<Tempo> {
    let b = s.trim().as_bytes();
    (b.len() == 2 && b.iter().all(|c| b"SMF".contains(&c.to_ascii_uppercase())))
        .then(|| [b[0].to_ascii_uppercase(), b[1].to_ascii_uppercase()])
}

fn s2(t: Tempo) -> String {
    String::from_utf8_lossy(&t).into_owned()
}

/// Write settings as a `[rules]` table.
pub fn encode(r: &RuleSettings) -> String {
    let mut out = String::from("[rules]\n");
    let a = r.segue_across_stopsets;
    let _ = writeln!(
        out,
        "segue_across_stopsets = {{ energy = {}, tempo = {}, sound = {}, mood = {}, texture = {}, bpm = {}, role = {}, type = {}, era = {}, media = {}, harmony = {} }}",
        a.energy,
        a.tempo,
        a.sound,
        a.mood,
        a.texture,
        a.bpm,
        a.role,
        a.kind,
        a.era,
        a.media,
        a.harmony
    );
    let map = |out: &mut String, name: &str, items: Vec<(String, String)>| {
        if items.is_empty() {
            return;
        }
        let body: Vec<String> = items
            .into_iter()
            .map(|(k, v)| format!("{} = {}", q(&k), q(&v)))
            .collect();
        let _ = writeln!(out, "{name} = {{ {} }}", body.join(", "));
    };
    map(
        &mut out,
        "min_separation",
        r.min_separation
            .iter()
            .map(|(k, v)| (k.to_string(), dhm(*v)))
            .collect(),
    );
    map(
        &mut out,
        "yesterday",
        r.yesterday
            .iter()
            .map(|(k, v)| (k.to_string(), hm(*v)))
            .collect(),
    );
    for (slot, suffix) in [(0, ""), (1, "_preferred")] {
        map(
            &mut out,
            &format!("artist{suffix}"),
            r.artist[slot]
                .iter()
                .map(|(k, v)| (k.to_string(), hm(*v)))
                .collect(),
        );
        map(
            &mut out,
            &format!("title{suffix}"),
            r.title[slot]
                .iter()
                .map(|(k, v)| (k.to_string(), hm(*v)))
                .collect(),
        );
        map(
            &mut out,
            &format!("artist_group{suffix}"),
            r.artist_group[slot]
                .iter()
                .map(|(k, v)| (k.to_string(), hm(*v)))
                .collect(),
        );
        if let Some(e) = r.energy[slot] {
            let rows: Vec<String> = e
                .max_in_row
                .iter()
                .map(|v| v.unwrap_or(0).to_string())
                .collect();
            let _ = writeln!(
                out,
                "energy{suffix} = {{ max_in_row = [{}], total = \"{}-{}\", step_up = {}, step_down = {} }}",
                rows.join(", "),
                e.total_min,
                e.total_max,
                e.step_up,
                e.step_down
            );
        }
        if let Some(t) = &r.tempo[slot] {
            let pairs: Vec<String> = t
                .forbidden
                .iter()
                .map(|(a, b)| format!("\"{}>{}\"", s2(*a), s2(*b)))
                .collect();
            let _ = writeln!(
                out,
                "tempo{suffix} = {{ forbidden = [{}] }}",
                pairs.join(", ")
            );
        }
        if !r.sound[slot].is_empty() {
            let mut codes = Vec::new();
            for (c, s) in &r.sound[slot] {
                let mut parts = Vec::new();
                if let Some(m) = s.max_per_hour {
                    parts.push(format!("max_per_hour = {m}"));
                }
                if let Some(sp) = s.same {
                    parts.push(format!("same = \"{}\"", spacing(sp)));
                }
                if !s.protect.is_empty() {
                    let p: Vec<String> = s
                        .protect
                        .iter()
                        .map(|(r, sp)| format!("\"{r}\" = \"{}\"", spacing(*sp)))
                        .collect();
                    parts.push(format!("protect = {{ {} }}", p.join(", ")));
                }
                codes.push(format!("\"{c}\" = {{ {} }}", parts.join(", ")));
            }
            let _ = writeln!(out, "sound{suffix} = {{ {} }}", codes.join(", "));
        }
    }
    encode_2b(r, &mut out, &map);
    out
}

/// A TOML string literal.
fn q(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

fn code_settings(m: &std::collections::BTreeMap<char, SoundSettings>) -> String {
    let mut codes = Vec::new();
    for (c, s) in m {
        let mut parts = Vec::new();
        if let Some(m) = s.max_per_hour {
            parts.push(format!("max_per_hour = {m}"));
        }
        if let Some(sp) = s.same {
            parts.push(format!("same = \"{}\"", spacing(sp)));
        }
        if !s.protect.is_empty() {
            let p: Vec<String> = s
                .protect
                .iter()
                .map(|(r, sp)| format!("\"{r}\" = \"{}\"", spacing(*sp)))
                .collect();
            parts.push(format!("protect = {{ {} }}", p.join(", ")));
        }
        codes.push(format!("\"{c}\" = {{ {} }}", parts.join(", ")));
    }
    format!("{{ {} }}", codes.join(", "))
}

fn energy_text(e: &EnergySettings) -> String {
    let rows: Vec<String> = e
        .max_in_row
        .iter()
        .map(|v| v.unwrap_or(0).to_string())
        .collect();
    format!(
        "{{ max_in_row = [{}], total = \"{}-{}\", step_up = {}, step_down = {} }}",
        rows.join(", "),
        e.total_min,
        e.total_max,
        e.step_up,
        e.step_down
    )
}

/// `M:SS`.
pub fn ms(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

pub fn parse_ms(s: &str) -> Option<u32> {
    let (m, sec) = s.trim().split_once(':')?;
    let (m, sec): (u32, u32) = (m.parse().ok()?, sec.parse().ok()?);
    (sec < 60).then_some(m * 60 + sec)
}

pub fn media_protect(p: MediaProtect) -> String {
    match p {
        MediaProtect::BackToBack => "back to back".into(),
        MediaProtect::Seconds(s) => ms(s),
    }
}

pub fn parse_media_protect(s: &str) -> Option<MediaProtect> {
    match s.trim() {
        "back to back" => Some(MediaProtect::BackToBack),
        t => parse_ms(t).filter(|s| *s > 0).map(MediaProtect::Seconds),
    }
}

/// Letters A–H as bits, and back: `"AD"`.
pub fn letters(bits: u8) -> String {
    (0..8)
        .filter(|i| bits & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .collect()
}

pub fn parse_letters(s: &str) -> Option<u8> {
    let mut b = 0u8;
    for c in s.trim().chars() {
        let c = c.to_ascii_uppercase();
        if !('A'..='H').contains(&c) {
            return None;
        }
        b |= 1 << (c as u8 - b'A');
    }
    (b.count_ones() <= 2).then_some(b)
}

/// One AM/PM row as `"7:C 8:AD"`.
pub fn am_pm_row(row: &[u8; 24]) -> String {
    row.iter()
        .enumerate()
        .filter(|(_, b)| **b != 0)
        .map(|(h, b)| format!("{h}:{}", letters(*b)))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_am_pm_row(s: &str) -> Option<[u8; 24]> {
    let mut row = [0u8; 24];
    for item in s.split_whitespace() {
        let (h, l) = item.split_once(':')?;
        let h: usize = h.parse().ok().filter(|h| *h < 24)?;
        row[h] = parse_letters(l)?;
    }
    Some(row)
}

/// A Type or Era table: `{ forbidden = ["3>1"], max_in_row = { "2" = 2 } }`.
pub fn code_table_text(t: &CodeTable) -> String {
    let f: Vec<String> = t
        .forbidden
        .iter()
        .map(|(a, b)| format!("\"{a}>{b}\""))
        .collect();
    let m: Vec<String> = t
        .max_in_row
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|n| format!("\"{}\" = {n}", i + 1)))
        .collect();
    format!(
        "{{ forbidden = [{}], max_in_row = {{ {} }} }}",
        f.join(", "),
        m.join(", ")
    )
}

/// Writes one `name = { "key" = "value", … }` line.
type MapWriter = dyn Fn(&mut String, &str, Vec<(String, String)>);

fn encode_2b(r: &RuleSettings, out: &mut String, map: &MapWriter) {
    map(
        out,
        "max_separation",
        r.max_separation
            .iter()
            .map(|(k, v)| (k.to_string(), dhm(*v)))
            .collect(),
    );
    map(
        out,
        "play_window",
        r.play_window
            .iter()
            .map(|(k, (b, a))| (k.to_string(), format!("{}/{}", hm(*b), hm(*a))))
            .collect(),
    );
    if !r.history_cutoff.is_empty() {
        let v: Vec<String> = r
            .history_cutoff
            .iter()
            .map(|(k, d)| format!("\"{k}\" = {d}"))
            .collect();
        let _ = writeln!(out, "history_cutoff = {{ {} }}", v.join(", "));
    }
    for (name, m) in [
        ("yesterday_title", &r.yesterday_title),
        ("yesterday_artist", &r.yesterday_artist),
        ("prior_day_song", &r.prior_day[0]),
        ("prior_day_title", &r.prior_day[1]),
        ("prior_day_artist", &r.prior_day[2]),
    ] {
        map(
            out,
            name,
            m.iter().map(|(k, v)| (k.to_string(), hm(*v))).collect(),
        );
    }
    let days: Vec<(String, String)> = juggler_core::time::Weekday::ALL
        .iter()
        .filter_map(|d| {
            r.prior_days[d.index()].map(|p| (d.short().to_string(), p.short().to_string()))
        })
        .collect();
    map(out, "prior_days", days);
    if !r.am_pm.is_empty() {
        let _ = writeln!(
            out,
            "am_pm = {{ yesterday = {}, today = {} }}",
            q(&am_pm_row(&r.am_pm.yesterday)),
            q(&am_pm_row(&r.am_pm.today))
        );
    }
    map(
        out,
        "special_artist",
        r.special_artist
            .iter()
            .map(|(k, v)| (k.clone(), dhm(*v)))
            .collect(),
    );
    for (slot, suffix) in [(0, ""), (1, "_preferred")] {
        map(
            out,
            &format!("album{suffix}"),
            r.album[slot]
                .iter()
                .map(|(k, v)| (k.to_string(), hm(*v)))
                .collect(),
        );
        if let Some(e) = &r.mood[slot] {
            let _ = writeln!(out, "mood{suffix} = {}", energy_text(e));
        }
        if !r.texture[slot].is_empty() {
            let f: Vec<String> = r.texture[slot]
                .iter()
                .map(|(a, b)| format!("\"{a}>{b}\""))
                .collect();
            let _ = writeln!(
                out,
                "texture{suffix} = {{ forbidden = [{}] }}",
                f.join(", ")
            );
        }
        if !r.bpm[slot].is_empty() {
            let v: Vec<String> = r.bpm[slot]
                .iter()
                .map(|(a, p)| format!("[{a}, {p}]"))
                .collect();
            let _ = writeln!(out, "bpm{suffix} = {{ ranges = [{}] }}", v.join(", "));
        }
        if !r.role[slot].is_empty() {
            let _ = writeln!(out, "role{suffix} = {}", code_settings(&r.role[slot]));
        }
        if !r.kind[slot].is_empty() {
            let _ = writeln!(out, "type{suffix} = {}", code_table_text(&r.kind[slot]));
        }
        if !r.era[slot].is_empty() {
            let _ = writeln!(out, "era{suffix} = {}", code_table_text(&r.era[slot]));
        }
    }
    if let Some(c) = r.content {
        let frame = match c.frame {
            QuotaFrame::Hour => "hour".to_string(),
            QuotaFrame::Policy => "policy".into(),
            QuotaFrame::Day => "day".into(),
            QuotaFrame::Hours(a, b) => format!("{a}-{b}"),
        };
        let _ = writeln!(
            out,
            "content_quota = {{ min = {}, max = {}, frame = \"{frame}\" }}",
            c.min, c.max
        );
    }
    if let Some(m) = &r.media {
        let ex: Vec<String> = m
            .exceptions
            .iter()
            .map(|(c, p)| format!("{} = {}", q(&c.to_string()), q(&media_protect(*p))))
            .collect();
        let _ = writeln!(
            out,
            "media = {{ length = {}, same = {}, exceptions = {{ {} }} }}",
            m.length,
            q(&media_protect(m.same)),
            ex.join(", ")
        );
    }
}

/// Parse a `[rules]` table. Every problem is reported.
pub fn decode(t: &toml::Table) -> Result<RuleSettings, Vec<String>> {
    let mut r = RuleSettings::default();
    let mut errors = Vec::new();
    let table = |k: &str| t.get(k).and_then(|v| v.as_table());
    let strings = |k: &str| -> Vec<(String, String)> {
        table(k)
            .map(|m| {
                m.iter()
                    .map(|(a, b)| (a.clone(), b.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let known = [
        "segue_across_stopsets",
        "min_separation",
        "yesterday",
        "artist",
        "artist_preferred",
        "title",
        "title_preferred",
        "artist_group",
        "artist_group_preferred",
        "energy",
        "energy_preferred",
        "tempo",
        "tempo_preferred",
        "sound",
        "sound_preferred",
        "max_separation",
        "play_window",
        "history_cutoff",
        "yesterday_title",
        "yesterday_artist",
        "prior_day_song",
        "prior_day_title",
        "prior_day_artist",
        "prior_days",
        "am_pm",
        "special_artist",
        "album",
        "album_preferred",
        "mood",
        "mood_preferred",
        "texture",
        "texture_preferred",
        "bpm",
        "bpm_preferred",
        "role",
        "role_preferred",
        "type",
        "type_preferred",
        "era",
        "era_preferred",
        "content_quota",
        "media",
    ];
    for k in t.keys() {
        if !known.contains(&k.as_str()) {
            errors.push(format!("rules: unknown setting `{k}`"));
        }
    }
    if let Some(a) = table("segue_across_stopsets") {
        let b = |k: &str| a.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        r.segue_across_stopsets = SegueAcross {
            energy: b("energy"),
            tempo: b("tempo"),
            sound: b("sound"),
            mood: b("mood"),
            texture: b("texture"),
            bpm: b("bpm"),
            role: b("role"),
            kind: b("type"),
            era: b("era"),
            media: b("media"),
            harmony: b("harmony"),
        };
    }
    for (k, v) in strings("min_separation") {
        let Some(secs) = parse_dhm(&v).filter(|s| *s <= MIN_SEPARATION_MAX) else {
            errors.push(format!("rules.min_separation.{k}: D:HH:MM, up to 45 days"));
            continue;
        };
        match parse_key(&k) {
            Ok(keys) => keys.into_iter().for_each(|key| {
                r.min_separation.insert(key, secs);
            }),
            Err(e) => errors.push(format!("rules.min_separation: {e}")),
        }
    }
    for (k, v) in strings("yesterday") {
        match (
            CatCode::parse(&k),
            parse_hm(&v).filter(|s| *s <= YESTERDAY_MAX),
        ) {
            (Ok(c), Some(s)) => {
                r.yesterday.insert(c, s);
            }
            _ => errors.push(format!("rules.yesterday.{k}: H:MM, up to 7:59")),
        }
    }
    for (slot, suffix) in [(0usize, ""), (1, "_preferred")] {
        for (name, target) in [
            ("artist", &mut r.artist[slot]),
            ("title", &mut r.title[slot]),
        ] {
            for (k, v) in strings(&format!("{name}{suffix}")) {
                match (
                    CatCode::parse(&k),
                    parse_hm(&v).filter(|s| *s <= SEPARATION_MAX),
                ) {
                    (Ok(c), Some(s)) => {
                        target.insert(c, s);
                    }
                    _ => errors.push(format!("rules.{name}{suffix}.{k}: H:MM, up to 24:00")),
                }
            }
        }
        for (k, v) in strings(&format!("artist_group{suffix}")) {
            let mut cs = k.chars();
            match (
                cs.next().filter(|c| c.is_ascii_alphabetic()),
                cs.next(),
                parse_hm(&v).filter(|s| *s <= SEPARATION_MAX),
            ) {
                (Some(c), None, Some(s)) => {
                    r.artist_group[slot].insert(c, s);
                }
                _ => errors.push(format!(
                    "rules.artist_group{suffix}.{k}: one letter, H:MM up to 24:00"
                )),
            }
        }
        if let Some(e) = table(&format!("energy{suffix}")) {
            match energy(e) {
                Ok(s) => r.energy[slot] = Some(s),
                Err(m) => errors.push(format!("rules.energy{suffix}: {m}")),
            }
        }
        if let Some(tt) = table(&format!("tempo{suffix}")) {
            let mut table = TempoTable::default();
            for p in tt
                .get("forbidden")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
            {
                let s = p.as_str().unwrap_or("");
                match s
                    .split_once('>')
                    .and_then(|(a, b)| Some((tempo(a)?, tempo(b)?)))
                {
                    Some(pair) => {
                        table.forbidden.insert(pair);
                    }
                    None => {
                        errors.push(format!("rules.tempo{suffix}: `{s}` is not like \"SF>FS\""))
                    }
                }
            }
            r.tempo[slot] = Some(table);
        }
        if let Some(sm) = table(&format!("sound{suffix}")) {
            for (code, v) in sm {
                match sound(code, v) {
                    Ok((c, s)) => {
                        r.sound[slot].insert(c, s);
                    }
                    Err(m) => errors.push(format!("rules.sound{suffix}.{code}: {m}")),
                }
            }
        }
    }
    decode_2b(t, &mut r, &mut errors);
    if errors.is_empty() {
        Ok(r)
    } else {
        Err(errors)
    }
}

fn decode_2b(t: &toml::Table, r: &mut RuleSettings, errors: &mut Vec<String>) {
    let table = |k: &str| t.get(k).and_then(|v| v.as_table());
    let strings = |k: &str| -> Vec<(String, String)> {
        table(k)
            .map(|m| {
                m.iter()
                    .map(|(a, b)| (a.clone(), b.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    for (k, v) in strings("max_separation") {
        let Some(secs) = parse_dhm(&v).filter(|s| *s <= MAX_SEPARATION_MAX) else {
            errors.push(format!("rules.max_separation.{k}: D:HH:MM, up to 45 days"));
            continue;
        };
        match parse_key(&k) {
            Ok(keys) => keys.into_iter().for_each(|key| {
                r.max_separation.insert(key, secs);
            }),
            Err(e) => errors.push(format!("rules.max_separation: {e}")),
        }
    }
    for (k, v) in strings("play_window") {
        let parsed = v.split_once('/').and_then(|(b, a)| {
            Some((
                parse_hm(b).filter(|s| *s <= PLAY_WINDOW_MAX)?,
                parse_hm(a).filter(|s| *s <= PLAY_WINDOW_MAX)?,
            ))
        });
        match (CatCode::parse(&k), parsed) {
            (Ok(c), Some(w)) => {
                r.play_window.insert(c, w);
            }
            _ => errors.push(format!(
                "rules.play_window.{k}: \"H:MM/H:MM\", before/after"
            )),
        }
    }
    if let Some(m) = table("history_cutoff") {
        for (k, v) in m {
            match (
                CatCode::parse(k),
                v.as_integer().filter(|n| (1..=250).contains(n)),
            ) {
                (Ok(c), Some(d)) => {
                    r.history_cutoff.insert(c, d as u16);
                }
                _ => errors.push(format!("rules.history_cutoff.{k}: days 1–250")),
            }
        }
    }
    for (name, idx) in [
        ("yesterday_title", 0usize),
        ("yesterday_artist", 1),
        ("prior_day_song", 2),
        ("prior_day_title", 3),
        ("prior_day_artist", 4),
    ] {
        for (k, v) in strings(name) {
            match (
                CatCode::parse(&k),
                parse_hm(&v).filter(|s| *s <= YESTERDAY_MAX),
            ) {
                (Ok(c), Some(s)) => {
                    let m = match idx {
                        0 => &mut r.yesterday_title,
                        1 => &mut r.yesterday_artist,
                        i => &mut r.prior_day[i - 2],
                    };
                    m.insert(c, s);
                }
                _ => errors.push(format!("rules.{name}.{k}: H:MM, up to 7:59")),
            }
        }
    }
    for (k, v) in strings("prior_days") {
        match (
            juggler_core::time::Weekday::parse(&k),
            juggler_core::time::Weekday::parse(&v),
        ) {
            (Some(on), Some(p)) => r.prior_days[on.index()] = Some(p),
            _ => errors.push(format!("rules.prior_days.{k}: a day of the week")),
        }
    }
    if let Some(a) = table("am_pm") {
        let row = |k: &str| a.get(k).and_then(|v| v.as_str()).unwrap_or("");
        match (
            parse_am_pm_row(row("yesterday")),
            parse_am_pm_row(row("today")),
        ) {
            (Some(y), Some(t)) => {
                r.am_pm = AmPm {
                    yesterday: y,
                    today: t,
                }
            }
            _ => errors.push(
                "rules.am_pm: rows like \"8:A 17:BD\", hours 0–23, letters A–H, two at most".into(),
            ),
        }
    }
    for (k, v) in strings("special_artist") {
        match parse_dhm(&v).filter(|s| *s > 0 && *s <= SPECIAL_ARTIST_MAX) {
            Some(s) if !k.trim().is_empty() => {
                r.special_artist.insert(k, s);
            }
            _ => errors.push(format!(
                "rules.special_artist.{k}: D:HH:MM, 0:00:01 to 45 days"
            )),
        }
    }
    for (slot, suffix) in [(0usize, ""), (1, "_preferred")] {
        for (k, v) in strings(&format!("album{suffix}")) {
            match (
                CatCode::parse(&k),
                parse_hm(&v).filter(|s| *s <= SEPARATION_MAX),
            ) {
                (Ok(c), Some(s)) => {
                    r.album[slot].insert(c, s);
                }
                _ => errors.push(format!("rules.album{suffix}.{k}: H:MM, up to 24:00")),
            }
        }
        if let Some(e) = table(&format!("mood{suffix}")) {
            match energy(e) {
                Ok(s) => r.mood[slot] = Some(s),
                Err(m) => errors.push(format!("rules.mood{suffix}: {m}")),
            }
        }
        if let Some(tt) = table(&format!("texture{suffix}")) {
            for p in tt
                .get("forbidden")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
            {
                match p.as_str().and_then(|s| pair(s, 5)) {
                    Some(x) => {
                        r.texture[slot].insert(x);
                    }
                    None => errors.push(format!("rules.texture{suffix}: pairs like \"5>1\", 1–5")),
                }
            }
        }
        if let Some(b) = table(&format!("bpm{suffix}")) {
            let mut ranges = Vec::new();
            for v in b
                .get("ranges")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
            {
                let x: Vec<i64> = v
                    .as_array()
                    .map(|a| a.iter().filter_map(|n| n.as_integer()).collect())
                    .unwrap_or_default();
                match x.as_slice() {
                    [from, pct] if (1..=250).contains(from) && (1..=100).contains(pct) => {
                        ranges.push((*from as u8, *pct as u8))
                    }
                    _ => errors.push(format!(
                        "rules.bpm{suffix}: ranges like [[1, 5], [100, 15]]: BPM 1–250, percent 1–100"
                    )),
                }
            }
            ranges.sort();
            if ranges.len() > 5 {
                errors.push(format!("rules.bpm{suffix}: up to five ranges"));
            }
            r.bpm[slot] = ranges;
        }
        if let Some(sm) = table(&format!("role{suffix}")) {
            for (code, v) in sm {
                match sound(code, v) {
                    Ok((c, s)) if c.is_ascii_uppercase() => {
                        r.role[slot].insert(c, s);
                    }
                    Ok(_) => errors.push(format!("rules.role{suffix}.{code}: roles are A–Z")),
                    Err(m) => errors.push(format!("rules.role{suffix}.{code}: {m}")),
                }
            }
        }
        for (name, target) in [("type", &mut r.kind[slot]), ("era", &mut r.era[slot])] {
            if let Some(tt) = table(&format!("{name}{suffix}")) {
                match code_table(tt) {
                    Ok(x) => *target = x,
                    Err(m) => errors.push(format!("rules.{name}{suffix}: {m}")),
                }
            }
        }
    }
    if let Some(c) = table("content_quota") {
        let n = |k: &str| {
            c.get(k)
                .and_then(|v| v.as_integer())
                .filter(|n| (0..=100).contains(n))
                .map(|n| n as u8)
        };
        let frame = match c.get("frame").and_then(|v| v.as_str()).unwrap_or("day") {
            "hour" => Some(QuotaFrame::Hour),
            "policy" => Some(QuotaFrame::Policy),
            "day" => Some(QuotaFrame::Day),
            other => other.split_once('-').and_then(|(a, b)| {
                let (a, b): (u8, u8) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
                (a <= b && b < 24).then_some(QuotaFrame::Hours(a, b))
            }),
        };
        match (n("min"), n("max"), frame) {
            (Some(min), Some(max), Some(frame)) if min <= max => {
                r.content = Some(ContentQuota { min, max, frame })
            }
            _ => errors.push(
                "rules.content_quota: min and max 0–100, frame hour, policy, day or \"6-23\""
                    .into(),
            ),
        }
    }
    if let Some(m) = table("media") {
        let length = m
            .get("length")
            .and_then(|v| v.as_integer())
            .filter(|n| (1..=4).contains(n));
        let same = m
            .get("same")
            .and_then(|v| v.as_str())
            .and_then(parse_media_protect);
        let mut exceptions = Vec::new();
        if let Some(ex) = m.get("exceptions").and_then(|v| v.as_table()) {
            for (k, v) in ex {
                let c = k.chars().next().filter(|_| k.chars().count() == 1);
                match (c, v.as_str().and_then(parse_media_protect)) {
                    (Some(c), Some(p)) => exceptions.push((c, p)),
                    _ => errors.push(format!(
                        "rules.media.exceptions.{k}: one character, \"back to back\" or M:SS"
                    )),
                }
            }
        }
        if exceptions.len() > 5 {
            errors.push("rules.media: up to five exceptions".into());
        }
        match (length, same) {
            (Some(l), Some(same)) => {
                r.media = Some(MediaSettings {
                    length: l as u8,
                    same,
                    exceptions,
                })
            }
            _ => errors.push("rules.media: length 1–4, same \"back to back\" or M:SS".into()),
        }
    }
}

/// `"3>1"` with both codes in 1..=max.
fn pair(s: &str, max: u8) -> Option<(u8, u8)> {
    let (a, b) = s.split_once('>')?;
    let (a, b): (u8, u8) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    ((1..=max).contains(&a) && (1..=max).contains(&b)).then_some((a, b))
}

fn code_table(t: &toml::Table) -> Result<CodeTable, String> {
    let mut out = CodeTable::default();
    for p in t
        .get("forbidden")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        let x = p
            .as_str()
            .and_then(|s| pair(s, 9))
            .ok_or("forbidden: pairs like \"3>1\", codes 1–9")?;
        out.forbidden.insert(x);
    }
    if let Some(m) = t.get("max_in_row").and_then(|v| v.as_table()) {
        for (k, v) in m {
            let code: usize = k
                .parse()
                .ok()
                .filter(|c| (1..=9).contains(c))
                .ok_or("max_in_row: codes 1–9")?;
            let n = v
                .as_integer()
                .filter(|n| (1..=9).contains(n))
                .ok_or("max_in_row: 1–9")?;
            out.max_in_row[code - 1] = Some(n as u8);
        }
    }
    Ok(out)
}

/// `G1` is one level; `G` is every level of the category.
fn parse_key(k: &str) -> Result<Vec<LevelKey>, String> {
    let cat = CatCode::parse(&k[..k.len().min(1)])?;
    match &k[1..] {
        "" => Ok((1..=LEVELS).map(|l| LevelKey::new(cat, l)).collect()),
        l => match l.parse::<u8>() {
            Ok(n) if (1..=LEVELS).contains(&n) => Ok(vec![LevelKey::new(cat, n)]),
            _ => Err(format!("`{k}` is a category, optionally with a level 1–3")),
        },
    }
}

fn energy(e: &toml::Table) -> Result<EnergySettings, String> {
    let int = |k: &str| {
        e.get(k)
            .and_then(|v| v.as_integer())
            .filter(|n| (0..=4).contains(n))
            .map(|n| n as u8)
    };
    let rows = e
        .get("max_in_row")
        .and_then(|v| v.as_array())
        .ok_or("max_in_row: five numbers (0 = no limit)")?;
    if rows.len() != 5 {
        return Err("max_in_row: five numbers (0 = no limit)".into());
    }
    let mut max_in_row = [None; 5];
    for (i, v) in rows.iter().enumerate() {
        max_in_row[i] = match v.as_integer() {
            Some(0) => None,
            Some(n @ 1..=2) => Some(n as u8),
            _ => return Err("max_in_row: blank (0), 1 or 2".into()),
        };
    }
    let total = e
        .get("total")
        .and_then(|v| v.as_str())
        .ok_or("total: \"MIN-MAX\"")?;
    let (lo, hi) = total.split_once('-').ok_or("total: \"MIN-MAX\"")?;
    let (lo, hi): (u8, u8) = (
        lo.trim().parse().map_err(|_| "total")?,
        hi.trim().parse().map_err(|_| "total")?,
    );
    if lo < 3 || hi > 15 || lo > hi {
        return Err("total: 3–15, low to high".into());
    }
    Ok(EnergySettings {
        max_in_row,
        total_min: lo,
        total_max: hi,
        step_up: int("step_up").ok_or("step_up: 0–4")?,
        step_down: int("step_down").ok_or("step_down: 0–4")?,
    })
}

fn sound(code: &str, v: &toml::Value) -> Result<(char, SoundSettings), String> {
    let mut cs = code.chars();
    let c = match (cs.next(), cs.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => c,
        _ => return Err("a sound code is one letter A–Z or a–z".into()),
    };
    let t = v.as_table().ok_or("settings are a table")?;
    let mut s = SoundSettings::default();
    if let Some(m) = t.get("max_per_hour") {
        s.max_per_hour = Some(
            m.as_integer()
                .filter(|n| (1..=99).contains(n))
                .ok_or("max_per_hour: 1–99")? as u8,
        );
    }
    if let Some(sp) = t.get("same") {
        s.same = Some(
            sp.as_str()
                .and_then(parse_spacing)
                .ok_or("same: \"in a row N\", \"N min\" or \"N positions\"")?,
        );
    }
    if let Some(p) = t.get("protect").and_then(|v| v.as_table()) {
        if p.len() > 4 {
            return Err("protect: up to four codes".into());
        }
        for (r, sp) in p {
            let rc = r
                .chars()
                .next()
                .filter(|c| c.is_ascii_alphabetic() && r.len() == 1)
                .ok_or("protect: one-letter codes")?;
            let sp = sp
                .as_str()
                .and_then(parse_spacing)
                .filter(|s| !matches!(s, Spacing::InARow(_)));
            s.protect
                .push((rc, sp.ok_or("protect: \"N min\" or \"N positions\"")?));
        }
    }
    Ok((c, s))
}

/// Priority list text: `unbreakable` and `breakable` arrays of rule codes.
pub fn priority(t: &toml::Table) -> Result<PriorityList, Vec<String>> {
    let mut errors = Vec::new();
    let mut read = |k: &str| -> Vec<RuleRef> {
        let mut out = Vec::new();
        for v in t
            .get(k)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
        {
            match v.as_str().map(RuleRef::parse) {
                Some(Ok(r)) => out.push(r),
                Some(Err(e)) => errors.push(e),
                None => errors.push(format!("{k}: rule codes are strings")),
            }
        }
        out
    };
    let list = PriorityList {
        unbreakable: read("unbreakable"),
        breakable: read("breakable"),
    };
    if let Err(e) = list.validate() {
        errors.push(e);
    }
    if errors.is_empty() {
        Ok(list)
    } else {
        Err(errors)
    }
}

/// Daypart region cells as text: `.` blank, `A`–`D`, `*` every region.
pub fn region_char(c: u8) -> char {
    match c {
        juggler_core::daypart::REGION_BLANK => '.',
        1..=4 => (b'A' + c - 1) as char,
        _ => '*',
    }
}

pub fn region_cell(c: u8) -> u8 {
    match c {
        b'.' => juggler_core::daypart::REGION_BLANK,
        b'A'..=b'D' => c - b'A' + 1,
        _ => juggler_core::daypart::REGION_ALL,
    }
}

/// For the history map and grids: hour lists like `0-5,22-23`.
pub fn parse_hours(s: &str) -> Option<[bool; 24]> {
    let mut out = [false; 24];
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (
                a.trim().parse::<usize>().ok()?,
                b.trim().parse::<usize>().ok()?,
            ),
            None => {
                let h = part.parse::<usize>().ok()?;
                (h, h)
            }
        };
        if a > b || b > 23 {
            return None;
        }
        out[a..=b].iter_mut().for_each(|x| *x = true);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut r = RuleSettings::default();
        r.min_separation.insert(
            LevelKey::new(CatCode::new('G').unwrap(), 2),
            3 * 86_400 + 3600 * 5 + 60 * 7,
        );
        r.yesterday.insert(CatCode::new('G').unwrap(), 4500);
        r.artist[1].insert(CatCode::new('C').unwrap(), 2700);
        r.artist_group[0].insert('x', 3600);
        r.energy[0] = Some(EnergySettings {
            max_in_row: [Some(1), None, Some(2), Some(2), Some(1)],
            total_min: 7,
            total_max: 13,
            step_up: 3,
            step_down: 2,
        });
        r.tempo[1] = Some(TempoTable {
            forbidden: [(*b"SF", *b"SS")].into(),
        });
        r.sound[0].insert(
            'A',
            SoundSettings {
                max_per_hour: Some(2),
                same: Some(Spacing::InARow(1)),
                protect: vec![('U', Spacing::Positions(4))],
            },
        );
        r.segue_across_stopsets.tempo = true;
        r.segue_across_stopsets.media = true;
        let g = CatCode::new('G').unwrap();
        r.max_separation.insert(LevelKey::new(g, 1), 20 * 3600);
        r.play_window.insert(g, (8100, 8100));
        r.history_cutoff.insert(g, 45);
        r.yesterday_artist.insert(g, 3900);
        r.prior_day[1].insert(g, 2700);
        r.prior_days[0] = Some(juggler_core::time::Weekday::Fri);
        r.am_pm.today[8] = 0b1001;
        r.am_pm.yesterday[17] = 1;
        r.special_artist.insert("MADONNA \"Q\"".into(), 2700);
        r.album[1].insert(g, 18600);
        r.mood[0] = r.energy[0];
        r.texture[1].insert((5, 1));
        r.bpm[0] = vec![(1, 5), (150, 20)];
        r.role[1].insert(
            'F',
            SoundSettings {
                max_per_hour: None,
                same: Some(Spacing::InARow(1)),
                protect: vec![],
            },
        );
        r.kind[0].forbidden.insert((3, 1));
        r.kind[0].max_in_row[1] = Some(2);
        r.era[1].max_in_row[0] = Some(1);
        r.content = Some(ContentQuota {
            min: 20,
            max: 40,
            frame: QuotaFrame::Hours(6, 23),
        });
        r.media = Some(MediaSettings {
            length: 4,
            same: MediaProtect::BackToBack,
            exceptions: vec![('J', MediaProtect::Seconds(140))],
        });
        let text = encode(&r);
        let t: toml::Table = text.parse().unwrap();
        let back = decode(t["rules"].as_table().unwrap()).unwrap();
        assert_eq!(back, r, "{text}");
    }
}
