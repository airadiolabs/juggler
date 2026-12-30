//! Colors by role. Screen code names a [`Role`]; only the theme knows RGB values.

use crate::grid::Rgb;

macro_rules! roles {
    ($($v:ident = $name:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Role { $($v),* }
        impl Role {
            pub const ALL: &'static [Role] = &[$(Role::$v),*];
            pub fn name(self) -> &'static str { match self { $(Role::$v => $name),* } }
        }
    };
}

roles! {
    ListBg = "list_bg";
    PanelBg = "panel_bg";
    Body = "body";
    Bright = "bright";
    TitleFg = "title_fg";
    TitleBg = "title_bg";
    Label = "label";
    CursorFg = "cursor_fg";
    CursorBg = "cursor_bg";
    Warning = "warning";
    Dim = "dim";
    White = "white";
    FieldBg = "field_bg";
    EventBg = "event_bg";
}

/// A foreground and background role pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub fg: Role,
    pub bg: Role,
}

impl Style {
    pub const fn new(fg: Role, bg: Role) -> Self {
        Style { fg, bg }
    }
}

/// Fonts bundled with the program that a theme may name.
pub const BUNDLED_FONTS: &[&str] = &["ibm-plex-mono"];

pub const CLASSIC: &str = include_str!("../../../assets/themes/classic.toml");

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    pub font: String,
    colors: Vec<Rgb>,
}

impl Theme {
    pub fn classic() -> Theme {
        Theme::load(CLASSIC).expect("classic theme is valid")
    }

    pub fn rgb(&self, role: Role) -> Rgb {
        self.colors[role as usize]
    }

    /// Parse a theme file. Every role must be given exactly once; unknown roles are errors.
    pub fn load(text: &str) -> Result<Theme, Vec<String>> {
        let mut errors = Vec::new();
        let table: toml::Table = text.parse().map_err(|e| vec![format!("theme: {e}")])?;
        let name = table
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            errors.push("theme: `name` is missing".into());
        }
        let font = table
            .get("font")
            .and_then(|v| v.as_str())
            .unwrap_or("ibm-plex-mono")
            .to_string();
        if !BUNDLED_FONTS.contains(&font.as_str()) {
            errors.push(format!(
                "theme: font `{font}` is not bundled (have: {})",
                BUNDLED_FONTS.join(", ")
            ));
        }
        for k in table.keys() {
            if !["name", "font", "colors"].contains(&k.as_str()) {
                errors.push(format!("theme: unknown key `{k}`"));
            }
        }
        let mut colors = vec![None; Role::ALL.len()];
        match table.get("colors").and_then(|v| v.as_table()) {
            None => errors.push("theme: [colors] is missing".into()),
            Some(c) => {
                for (k, v) in c {
                    let Some(role) = Role::ALL.iter().find(|r| r.name() == k) else {
                        errors.push(format!("theme: unknown role `{k}`"));
                        continue;
                    };
                    match v.as_str().and_then(parse_hex) {
                        Some(rgb) => colors[*role as usize] = Some(rgb),
                        None => errors.push(format!("theme: {k} must be a color like \"#00AAAA\"")),
                    }
                }
            }
        }
        for r in Role::ALL {
            if colors[*r as usize].is_none() && table.get("colors").is_some() {
                errors.push(format!("theme: role `{}` has no color", r.name()));
            }
        }
        if errors.is_empty() {
            Ok(Theme {
                name,
                font,
                colors: colors.into_iter().map(|c| c.unwrap()).collect(),
            })
        } else {
            Err(errors)
        }
    }
}

fn parse_hex(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_has_the_specified_colors() {
        let t = Theme::classic();
        let hex = |r: Role| {
            let Rgb(a, b, c) = t.rgb(r);
            format!("#{a:02X}{b:02X}{c:02X}")
        };
        for (role, want) in [
            (Role::ListBg, "#000000"),
            (Role::PanelBg, "#0000AA"),
            (Role::Body, "#00AAAA"),
            (Role::Bright, "#55FFFF"),
            (Role::TitleFg, "#FFFFFF"),
            (Role::TitleBg, "#AA0000"),
            (Role::Label, "#FFFF55"),
            (Role::CursorFg, "#000000"),
            (Role::CursorBg, "#AAAAAA"),
            (Role::Warning, "#FF5555"),
            (Role::Dim, "#555555"),
            (Role::White, "#FFFFFF"),
        ] {
            assert_eq!(hex(role), want, "{}", role.name());
        }
    }

    #[test]
    fn rejects_incomplete_or_unknown() {
        let e = Theme::load("name = \"x\"\nfont = \"comic\"\n[colors]\nbody = \"#00AAAA\"\nsparkle = \"#FFFFFF\"\nlabel = \"yellow\"\n")
            .err()
            .unwrap()
            .join("\n");
        assert!(e.contains("font `comic`"), "{e}");
        assert!(e.contains("unknown role `sparkle`"), "{e}");
        assert!(e.contains("label must be a color"), "{e}");
        assert!(e.contains("role `bright` has no color"), "{e}");
    }
}
