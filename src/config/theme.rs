//! Colors of the live view: `[theme]` in the settings.
//!
//! A new preset is one line in [`PRESETS`].

use std::{fmt, str::FromStr};

use ratatui::style::Color;
use serde::{Deserialize, Deserializer, de};

use crate::checks::Level;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub accent: Color,
    pub ok: Color,
    pub warning: Color,
    pub critical: Color,
    pub dim: Color,
}

const fn rgb(accent: u32, ok: u32, warning: u32, critical: u32, dim: u32) -> Colors {
    Colors {
        accent: Color::from_u32(accent),
        ok: Color::from_u32(ok),
        warning: Color::from_u32(warning),
        critical: Color::from_u32(critical),
        dim: Color::from_u32(dim),
    }
}

/// No colors at all: critical is shown reversed instead.
pub const MONO: Colors = Colors {
    accent: Color::Reset,
    ok: Color::Reset,
    warning: Color::Reset,
    critical: Color::Reset,
    dim: Color::Reset,
};

pub const PRESETS: &[(&str, Colors)] = &[
    ("codeblue", rgb(0x3b82f6, 0x22c55e, 0xeab308, 0xef4444, 0x6b7280)),
    ("riff", rgb(0xfa2d48, 0xff8a99, 0xffb347, 0xfa2d48, 0x7a5a60)),
    ("nord", rgb(0x88c0d0, 0xa3be8c, 0xebcb8b, 0xbf616a, 0x616e88)),
    ("gruvbox", rgb(0xfe8019, 0xb8bb26, 0xfabd2f, 0xfb4934, 0x928374)),
    ("mono", MONO),
    // The 16 colors of your own terminal theme.
    (
        "terminal",
        Colors {
            accent: Color::Blue,
            ok: Color::Green,
            warning: Color::Yellow,
            critical: Color::Red,
            dim: Color::DarkGray,
        },
    ),
];

impl Colors {
    pub fn level(&self, level: Level) -> Color {
        match level {
            Level::Ok => self.ok,
            Level::Unknown => self.dim,
            Level::Warning => self.warning,
            Level::Critical => self.critical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Border {
    Rounded,
    Plain,
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Name shown when you switch themes; "yours" if single colors were changed.
    pub name: &'static str,
    pub colors: Colors,
    pub border: Border,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    preset: String,
    border: Border,
    accent: Option<Paint>,
    ok: Option<Paint>,
    warning: Option<Paint>,
    critical: Option<Paint>,
    dim: Option<Paint>,
}

/// A color as text (`"red"`, `"#ff0000"`) or as a palette number (`196`).
struct Paint(Color);

impl<'de> Deserialize<'de> for Paint {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = Paint;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a color name, \"#rrggbb\" or 0-255")
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Paint, E> {
                Color::from_str(text)
                    .map(Paint)
                    .map_err(|_| E::custom(format!("unknown color \"{text}\"")))
            }
            fn visit_i64<E: de::Error>(self, number: i64) -> Result<Paint, E> {
                u8::try_from(number)
                    .map(|index| Paint(Color::Indexed(index)))
                    .map_err(|_| E::custom(format!("unknown color {number} (use 0-255)")))
            }
        }
        source.deserialize_any(Visitor)
    }
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        let raw = Raw::deserialize(source)?;
        let Some(&(mut name, preset)) = PRESETS.iter().find(|(name, _)| *name == raw.preset) else {
            let names: Vec<&str> = PRESETS.iter().map(|(name, _)| *name).collect();
            return Err(de::Error::custom(format!(
                "unknown preset \"{}\" (use {})",
                raw.preset,
                names.join(", ")
            )));
        };
        let mut colors = preset;
        for (color, own) in [
            (&mut colors.accent, raw.accent),
            (&mut colors.ok, raw.ok),
            (&mut colors.warning, raw.warning),
            (&mut colors.critical, raw.critical),
            (&mut colors.dim, raw.dim),
        ] {
            if let Some(Paint(own)) = own {
                *color = own;
            }
        }
        if colors != preset {
            name = "yours";
        }
        Ok(Self { name, colors, border: raw.border })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn presets_and_own_colors() {
        assert_eq!(Config::parse("").unwrap().theme.name, "codeblue");
        let text =
            "[theme]\npreset = \"nord\"\naccent = \"#ff0000\"\nok = 46\ndim = \"light-blue\"";
        let theme = Config::parse(text).unwrap().theme;
        assert_eq!(theme.name, "yours");
        assert_eq!(theme.colors.accent, Color::Rgb(255, 0, 0));
        assert_eq!(theme.colors.ok, Color::Indexed(46));
        assert_eq!(theme.colors.dim, Color::LightBlue);
        assert_eq!(theme.colors.critical, Color::from_u32(0xbf616a));
        assert!(Config::parse("[theme]\nok = 300").is_err());
    }
}
