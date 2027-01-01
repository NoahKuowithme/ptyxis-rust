// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

//! Window dressing: derive titlebar/tab/popover/bell/scarf colors from a
//! palette face and generate the per-window CSS that paints the window
//! itself (background alpha, header/tab bar, selected tab, popovers,
//! banner, visual bell, accent) instead of stacking a translucent VTE
//! background over an opaque Adwaita window.
//!
//! The derivation formulas and CSS values align with upstream Ptyxis
//! (GPL-3.0-or-later) window dressing behavior, reimplemented for this
//! app's widget tree. No upstream palette files are bundled; colors come
//! from whichever palette the focused pane's profile resolves to.

use crate::palette::{Palette, PaletteVariant};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

impl Rgba {
    pub const BLACK: Self = Self {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
        alpha: 1.0,
    };
    pub const WHITE: Self = Self {
        red: 1.0,
        green: 1.0,
        blue: 1.0,
        alpha: 1.0,
    };

    fn clamped(self) -> Self {
        Self {
            red: self.red.clamp(0.0, 1.0),
            green: self.green.clamp(0.0, 1.0),
            blue: self.blue.clamp(0.0, 1.0),
            alpha: self.alpha.clamp(0.0, 1.0),
        }
    }

    /// CSS color string. Opaque colors use rgb() with 0-255 channels so
    /// generated CSS is stable and easy to assert in tests.
    pub fn to_css(self) -> String {
        let color = self.clamped();
        let red = (color.red * 255.0).round() as i64;
        let green = (color.green * 255.0).round() as i64;
        let blue = (color.blue * 255.0).round() as i64;
        if color.alpha >= 0.999 {
            format!("rgb({red},{green},{blue})")
        } else {
            format!("rgba({red},{green},{blue},{:.3})", color.alpha)
        }
    }

    pub fn with_alpha(self, alpha: f64) -> Self {
        Self {
            alpha: alpha.clamp(0.0, 1.0),
            ..self
        }
    }

    /// HSP perceived brightness, matching the dark-face test upstream
    /// applies to a palette background.
    pub fn is_dark(self) -> bool {
        let red = self.red * 255.0;
        let green = self.green * 255.0;
        let blue = self.blue * 255.0;
        (0.299 * red * red + 0.587 * green * green + 0.114 * blue * blue).sqrt() <= 127.5
    }
}

fn parse_component(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        return percent.trim().parse::<f64>().ok().map(|v| v / 100.0);
    }
    value.parse::<f64>().ok()
}

fn parse_channel(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Some(percent) = value.strip_suffix('%') {
        return percent.trim().parse::<f64>().ok().map(|v| v / 100.0);
    }
    value.parse::<f64>().ok().map(|v| v / 255.0)
}

fn hsl_to_rgba(hue: f64, saturation: f64, lightness: f64, alpha: f64) -> Rgba {
    let hue = hue.rem_euclid(360.0);
    let saturation = saturation.clamp(0.0, 1.0);
    let lightness = lightness.clamp(0.0, 1.0);
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let segment = hue / 60.0;
    let x = chroma * (1.0 - (segment % 2.0 - 1.0).abs());
    let (red, green, blue) = match segment {
        s if s < 1.0 => (chroma, x, 0.0),
        s if s < 2.0 => (x, chroma, 0.0),
        s if s < 3.0 => (0.0, chroma, x),
        s if s < 4.0 => (0.0, x, chroma),
        s if s < 5.0 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let offset = lightness - chroma / 2.0;
    Rgba {
        red: red + offset,
        green: green + offset,
        blue: blue + offset,
        alpha,
    }
    .clamped()
}

fn rgba_to_hsl(color: Rgba) -> (f64, f64, f64) {
    let max = color.red.max(color.green).max(color.blue);
    let min = color.red.min(color.green).min(color.blue);
    let lightness = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, lightness);
    }
    let delta = max - min;
    let saturation = if lightness <= 0.5 {
        delta / (max + min)
    } else {
        delta / (2.0 - max - min)
    };
    let hue = if max == color.red {
        60.0 * (((color.green - color.blue) / delta) % 6.0)
    } else if max == color.green {
        60.0 * ((color.blue - color.red) / delta + 2.0)
    } else {
        60.0 * ((color.red - color.green) / delta + 4.0)
    };
    (hue.rem_euclid(360.0), saturation, lightness)
}

/// GTK shade(): convert to HSL, multiply saturation and lightness by the
/// factor (clamped), convert back. This is what upstream's derived
/// titlebar/scarf colors use, so it must not be approximated by mixing
/// with black/white.
pub fn shade(color: Rgba, factor: f64) -> Rgba {
    let (hue, saturation, lightness) = rgba_to_hsl(color);
    hsl_to_rgba(
        hue,
        (saturation * factor).clamp(0.0, 1.0),
        (lightness * factor).clamp(0.0, 1.0),
        color.alpha,
    )
}

/// Upstream C helper mix(fg, bg, alpha): alpha of the foreground over
/// the background, always opaque. Bell/superuser/remote use this.
pub fn mix(foreground: Rgba, background: Rgba, alpha: f64) -> Rgba {
    let alpha = alpha.clamp(0.0, 1.0);
    Rgba {
        red: (1.0 - alpha) * background.red + alpha * foreground.red,
        green: (1.0 - alpha) * background.green + alpha * foreground.green,
        blue: (1.0 - alpha) * background.blue + alpha * foreground.blue,
        alpha: 1.0,
    }
    .clamped()
}

/// GTK CSS mix(c1, c2, factor): (1-factor) of c1 plus factor of c2.
/// Opposite argument weighting to the C helper above; upstream window
/// dressing CSS (backdrop, accent) uses this semantics. Confusing the
/// two turned the backdrop header white (99% foreground).
pub fn css_mix(first: Rgba, second: Rgba, factor: f64) -> Rgba {
    mix(second, first, factor)
}

/// Parse the color forms palette files use: #rgb/#rgba/#rrggbb/#rrggbbaa,
/// rgb()/rgba(), hsl()/hsla(), and a small set of CSS color names.
/// Anything else returns None and callers fall back to fg/bg.
pub fn parse_color(value: &str) -> Option<Rgba> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let digit = |index: usize| {
            hex[index..index + 1]
                .chars()
                .next()?
                .to_digit(16)
                .map(|v| v as f64 / 15.0)
        };
        let byte = |index: usize| {
            u8::from_str_radix(&hex[index..index + 2], 16)
                .ok()
                .map(|v| v as f64 / 255.0)
        };
        return match hex.len() {
            3 => Some(Rgba {
                red: digit(0)?,
                green: digit(1)?,
                blue: digit(2)?,
                alpha: 1.0,
            }),
            4 => Some(Rgba {
                red: digit(0)?,
                green: digit(1)?,
                blue: digit(2)?,
                alpha: digit(3)?,
            }),
            6 => Some(Rgba {
                red: byte(0)?,
                green: byte(2)?,
                blue: byte(4)?,
                alpha: 1.0,
            }),
            8 => Some(Rgba {
                red: byte(0)?,
                green: byte(2)?,
                blue: byte(4)?,
                alpha: byte(6)?,
            }),
            _ => None,
        };
    }
    let lower = value.to_ascii_lowercase();
    for (name, channels) in [("rgb(", 3usize), ("rgba(", 4), ("hsl(", 3), ("hsla(", 4)] {
        if let Some(rest) = lower.strip_prefix(name).and_then(|r| r.strip_suffix(')')) {
            let parts: Vec<&str> = rest
                .split(|c| c == ',' || c == '/')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect();
            if parts.len() != channels {
                return None;
            }
            let alpha = if channels == 4 {
                parse_component(parts[3])?
            } else {
                1.0
            };
            if name.starts_with("rgb") {
                return Some(
                    Rgba {
                        red: parse_channel(parts[0])?,
                        green: parse_channel(parts[1])?,
                        blue: parse_channel(parts[2])?,
                        alpha,
                    }
                    .clamped(),
                );
            }
            let hue = parts[0]
                .strip_suffix("deg")
                .unwrap_or(parts[0])
                .trim()
                .parse::<f64>()
                .ok()?;
            return Some(hsl_to_rgba(
                hue,
                parse_component(parts[1])?,
                parse_component(parts[2])?,
                alpha,
            ));
        }
    }
    let named = match lower.as_str() {
        "black" => Rgba::BLACK,
        "white" => Rgba::WHITE,
        "red" => Rgba {
            red: 1.0,
            ..Rgba::BLACK
        },
        "green" => Rgba {
            green: 0.502,
            ..Rgba::BLACK
        },
        "lime" => Rgba {
            green: 1.0,
            ..Rgba::BLACK
        },
        "blue" => Rgba {
            blue: 1.0,
            ..Rgba::BLACK
        },
        "yellow" => Rgba {
            red: 1.0,
            green: 1.0,
            ..Rgba::BLACK
        },
        "cyan" | "aqua" => Rgba {
            green: 1.0,
            blue: 1.0,
            ..Rgba::BLACK
        },
        "magenta" | "fuchsia" => Rgba {
            red: 1.0,
            blue: 1.0,
            ..Rgba::BLACK
        },
        "gray" | "grey" => Rgba {
            red: 0.502,
            green: 0.502,
            blue: 0.502,
            alpha: 1.0,
        },
        "silver" => Rgba {
            red: 0.753,
            green: 0.753,
            blue: 0.753,
            alpha: 1.0,
        },
        "maroon" => Rgba {
            red: 0.502,
            ..Rgba::BLACK
        },
        "olive" => Rgba {
            red: 0.502,
            green: 0.502,
            ..Rgba::BLACK
        },
        "purple" => Rgba {
            red: 0.502,
            blue: 0.502,
            ..Rgba::BLACK
        },
        "teal" => Rgba {
            green: 0.502,
            blue: 0.502,
            ..Rgba::BLACK
        },
        "navy" => Rgba {
            blue: 0.502,
            ..Rgba::BLACK
        },
        "orange" => Rgba {
            red: 1.0,
            green: 0.647,
            ..Rgba::BLACK
        },
        "transparent" => Rgba {
            alpha: 0.0,
            ..Rgba::BLACK
        },
        _ => return None,
    };
    Some(named)
}

fn color_or(value: Option<&str>, fallback: Rgba) -> Rgba {
    value.and_then(parse_color).unwrap_or(fallback)
}

/// All colors needed to dress one window, derived from one palette face.
#[derive(Debug, Clone, PartialEq)]
pub struct DressingColors {
    pub foreground: Rgba,
    pub background: Rgba,
    pub titlebar_foreground: Rgba,
    pub titlebar_background: Rgba,
    pub selected_tab_background: Option<Rgba>,
    pub selected_tab_hover_background: Option<Rgba>,
    pub selected_tab_active_background: Option<Rgba>,
    pub bell_foreground: Rgba,
    pub bell_background: Rgba,
    pub superuser_foreground: Rgba,
    pub superuser_background: Rgba,
    pub remote_foreground: Rgba,
    pub remote_background: Rgba,
    /// Accent background when the palette does not use the system accent:
    /// mix(Color4, background, 0.15). None leaves libadwaita's accent.
    pub accent_background: Option<Rgba>,
    pub accent_foreground: Option<Rgba>,
    pub dark_face: bool,
}

impl DressingColors {
    pub fn from_variant(variant: &PaletteVariant, use_system_accent: bool) -> Self {
        let foreground = parse_color(&variant.foreground).unwrap_or(Rgba::WHITE);
        let background = parse_color(&variant.background).unwrap_or(Rgba::BLACK);
        let dark = background.is_dark();
        let indexed = |index: usize| {
            variant
                .colors
                .get(index)
                .and_then(|color| parse_color(color))
                .unwrap_or(foreground)
        };

        let titlebar_foreground = color_or(
            variant.titlebar_foreground.as_deref(),
            shade(foreground, if dark { 1.25 } else { 0.95 }),
        );
        let titlebar_background = color_or(
            variant.titlebar_background.as_deref(),
            if dark {
                shade(background, 1.25)
            } else {
                background
            },
        );
        let bell_foreground = color_or(variant.bell_foreground.as_deref(), titlebar_foreground);
        let bell_background = color_or(
            variant.bell_background.as_deref(),
            mix(indexed(11), titlebar_background, 0.25),
        );
        let scarf_foreground = shade(titlebar_foreground, if dark { 1.0 } else { 0.8 });
        let superuser_foreground =
            color_or(variant.superuser_foreground.as_deref(), scarf_foreground);
        let superuser_background = color_or(
            variant.superuser_background.as_deref(),
            mix(indexed(1), background, if dark { 0.33 } else { 0.5 }),
        );
        let remote_foreground = color_or(variant.remote_foreground.as_deref(), scarf_foreground);
        let remote_background = color_or(
            variant.remote_background.as_deref(),
            mix(indexed(12), background, if dark { 0.33 } else { 0.5 }),
        );

        let (accent_background, accent_foreground) = if use_system_accent {
            (None, None)
        } else {
            (
                Some(css_mix(indexed(4), background, 0.15)),
                Some(if dark {
                    titlebar_foreground
                } else {
                    titlebar_background
                }),
            )
        };

        Self {
            foreground,
            background,
            titlebar_foreground,
            titlebar_background,
            selected_tab_background: variant
                .selected_tab_background
                .as_deref()
                .and_then(parse_color),
            selected_tab_hover_background: variant
                .selected_tab_hover_background
                .as_deref()
                .and_then(parse_color),
            selected_tab_active_background: variant
                .selected_tab_active_background
                .as_deref()
                .and_then(parse_color),
            bell_foreground,
            bell_background,
            superuser_foreground,
            superuser_background,
            remote_foreground,
            remote_background,
            accent_background,
            accent_foreground,
            dark_face: dark,
        }
    }

    pub fn from_palette(palette: &Palette, dark: bool) -> Self {
        Self::from_variant(palette.variant(dark), palette.use_system_accent)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dressing {
    pub css_class: String,
    pub colors: DressingColors,
    pub opacity: f64,
    pub blur_background: bool,
    /// CSS custom properties (--accent-*) need GTK 4.16+; older GTK
    /// only warns about them, so they are omitted there.
    pub supports_custom_properties: bool,
    /// backdrop-filter needs GTK 4.24+ and a compositor that honors it.
    pub supports_backdrop_filter: bool,
}

impl Dressing {
    pub fn transparent(&self) -> bool {
        self.opacity.clamp(0.0, 1.0) < 1.0
    }

    /// Generate the per-window CSS. The window itself carries the palette
    /// background at the profile opacity exactly once; every container
    /// between the window and VTE is transparent and VTE paints no
    /// background, so the compositor blends palette color over the desktop
    /// a single time (the old code stacked VTE alpha over an opaque
    /// window, which is why translucent profiles rendered near-black).
    pub fn css(&self) -> String {
        let class = &self.css_class;
        let colors = &self.colors;
        let opacity = self.opacity.clamp(0.0, 1.0);
        let popover_alpha = opacity.max(0.85);
        let fg = colors.foreground.to_css();
        let bg = colors.background.to_css();
        let titlebar_fg = colors.titlebar_foreground.to_css();
        let titlebar_bg = colors.titlebar_background.to_css();
        // Header/tab strip share the titlebar color at the window opacity
        // so a translucent window stays see-through end to end instead of
        // growing an opaque black header over a translucent terminal.
        let titlebar_bg_alpha = colors
            .titlebar_background
            .with_alpha(colors.titlebar_background.alpha * opacity)
            .to_css();
        let popover_bg = colors
            .titlebar_background
            .with_alpha(colors.titlebar_background.alpha * popover_alpha)
            .to_css();
        let bell_fg = colors.bell_foreground.to_css();
        let bell_bg = colors.bell_background.to_css();
        let face = if colors.dark_face { "dark" } else { "light" };

        let mut css = String::new();
        css.push_str(&format!(
            "window.{class} {{ color: {fg}; background-color: alpha({bg}, {opacity:.3}); }}\n"
        ));
        css.push_str(&format!(
            "window.{class}.fullscreen {{ background-color: {bg}; }}\n"
        ));
        if self.supports_custom_properties {
            if let (Some(accent_bg), Some(accent_fg)) =
                (colors.accent_background, colors.accent_foreground)
            {
                css.push_str(&format!(
                    "window.{class} {{ --accent-bg-color: {}; --accent-fg-color: {}; }}\n",
                    accent_bg.to_css(),
                    accent_fg.to_css()
                ));
            }
        }
        // Blur only has an effect on a translucent window; the compositor
        // decides whether backdrop-filter is honored at all.
        if self.supports_backdrop_filter {
            css.push_str(&format!(
                "window.{class}.blur-background.transparent-background {{ backdrop-filter: blur(24px); }}\n"
            ));
        }
        // Container chain between window and terminal: no opaque layers.
        css.push_str(&format!(
            "window.{class} toolbarview, window.{class} toolbarview > revealer, \
             window.{class} toast-overlay, window.{class} tabview, \
             window.{class} box, window.{class} paned, \
             window.{class} scrolledwindow, window.{class} scrolledwindow > viewport \
             {{ background-color: transparent; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} vte-terminal {{ background: none; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} vte-terminal.padded {{ margin: 0 0 1px 0; padding: 7px 6px 3px 6px; }}\n"
        ));
        // Header and tab bar: titlebar colors, flat buttons.
        css.push_str(&format!(
            "window.{class} headerbar, window.{class} tabbar, \
             window.{class} toolbarview > revealer.top-bar > windowhandle \
             {{ color: {titlebar_fg}; background-color: {titlebar_bg_alpha}; box-shadow: none; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} headerbar button, window.{class} tabbar button \
             {{ color: {titlebar_fg}; background-color: transparent; box-shadow: none; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} headerbar button:hover, window.{class} tabbar button:hover \
             {{ background-color: alpha({titlebar_fg}, 0.10); }}\n"
        ));
        css.push_str(&format!(
            "window.{class} headerbar button:active, window.{class} tabbar button:active, \
             window.{class} headerbar button:checked, window.{class} tabbar button:checked \
             {{ background-color: alpha({titlebar_fg}, 0.16); }}\n"
        ));
        // Backdrop (unfocused) header/tab strip fades toward the palette
        // background, matching upstream's mix() treatment.
        let backdrop_fg = css_mix(colors.foreground, colors.background, 0.025).to_css();
        let backdrop_bg = css_mix(colors.foreground, colors.background, 0.99)
            .with_alpha(opacity)
            .to_css();
        css.push_str(&format!(
            "window.{class}:backdrop headerbar, window.{class}:backdrop tabbar \
             {{ color: {backdrop_fg}; background-color: {backdrop_bg}; }}\n"
        ));
        // Tabs. Explicit SelectedTab* colors win; otherwise a translucent
        // titlebar-foreground wash keeps the selected pill coordinated
        // with the strip instead of libadwaita's neutral gray/black.
        let selected = colors
            .selected_tab_background
            .map(|color| color.to_css())
            .unwrap_or_else(|| format!("alpha({titlebar_fg}, 0.14)"));
        let selected_hover = colors
            .selected_tab_hover_background
            .map(|color| color.to_css())
            .unwrap_or_else(|| format!("alpha({titlebar_fg}, 0.20)"));
        let selected_active = colors
            .selected_tab_active_background
            .map(|color| color.to_css())
            .unwrap_or_else(|| format!("alpha({titlebar_fg}, 0.26)"));
        css.push_str(&format!(
            "window.{class} tabbar tab {{ color: {titlebar_fg}; background-color: transparent; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} tabbar tab:hover {{ background-color: alpha({titlebar_fg}, 0.08); }}\n"
        ));
        css.push_str(&format!(
            "window.{class} tabbar tab:selected {{ color: {titlebar_fg}; background-color: {selected}; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} tabbar tab:selected:hover {{ background-color: {selected_hover}; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} tabbar tab:selected:active {{ background-color: {selected_active}; }}\n"
        ));
        // Popovers (menus, profile menu) sit at least 85% opaque.
        css.push_str(&format!(
            "window.{class} popover > contents {{ color: {titlebar_fg}; background-color: {popover_bg}; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} popover > arrow {{ background-color: {popover_bg}; }}\n"
        ));
        // Banner and visual bell use the bell scarf colors.
        css.push_str(&format!(
            "window.{class} banner > revealer > widget {{ background-color: {bell_bg}; color: {bell_fg}; }}\n"
        ));
        css.push_str(&format!(
            "window.{class} .visual-bell-flash {{ animation: visual-bell-{class}-{face} 0.3s ease-out; }}\n\
             @keyframes visual-bell-{class}-{face} {{ 50% {{ background-color: {bell_bg}; color: {bell_fg}; }} }}\n"
        ));
        // Superuser/remote scarves, applied by foreground-process
        // tracking (see process.rs). These rules come after the plain
        // header/tab/backdrop rules so the scarf wins while focused and
        // stays visible (dimmed only by the backdrop foreground) when
        // the window loses focus mid-sudo.
        let su_fg = colors.superuser_foreground.to_css();
        let su_bg = colors.superuser_background.to_css();
        let rm_fg = colors.remote_foreground.to_css();
        let rm_bg = colors.remote_background.to_css();
        for (scarf, fg, bg) in [("superuser", &su_fg, &su_bg), ("remote", &rm_fg, &rm_bg)] {
            css.push_str(&format!(
                "window.{class}.{scarf} headerbar, window.{class}.{scarf} tabbar, \
                 window.{class}.{scarf}:backdrop headerbar, window.{class}.{scarf}:backdrop tabbar \
                 {{ background-color: {bg}; color: {fg}; }}\n"
            ));
            css.push_str(&format!(
                "window.{class}.{scarf} headerbar button, window.{class}.{scarf} tabbar button, \
                 window.{class}.{scarf} tabbar tab, window.{class}.{scarf} tabbar tab:selected \
                 {{ color: {fg}; }}\n"
            ));
            css.push_str(&format!(
                "window.{class}.{scarf} headerbar button:hover, window.{class}.{scarf} tabbar button:hover, \
                 window.{class}.{scarf} tabbar tab:selected \
                 {{ background-color: alpha({fg}, 0.14); }}\n"
            ));
        }
        let _ = titlebar_bg;
        css
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::parse_palette;

    fn approx(left: f64, right: f64) -> bool {
        (left - right).abs() < 0.01
    }

    fn assert_color(color: Rgba, red: f64, green: f64, blue: f64) {
        assert!(
            approx(color.red, red) && approx(color.green, green) && approx(color.blue, blue),
            "expected ({red},{green},{blue}), got {color:?}"
        );
    }

    #[test]
    fn parses_hex_rgb_and_hsl_colors() {
        assert_color(parse_color("#ff8000").unwrap(), 1.0, 0.502, 0.0);
        assert_color(parse_color("#f80").unwrap(), 1.0, 0.533, 0.0);
        assert_color(parse_color("rgb(255, 128, 0)").unwrap(), 1.0, 0.502, 0.0);
        assert_color(parse_color("rgb(100%, 50%, 0%)").unwrap(), 1.0, 0.5, 0.0);
        assert_color(parse_color("hsl(120, 100%, 50%)").unwrap(), 0.0, 1.0, 0.0);
        let alpha = parse_color("rgba(255, 0, 0, 0.5)").unwrap();
        assert!(approx(alpha.alpha, 0.5));
        let hex_alpha = parse_color("#ff000080").unwrap();
        assert!(approx(hex_alpha.alpha, 0.502));
        assert!(parse_color("not-a-color").is_none());
        assert!(parse_color("#12345").is_none());
    }

    #[test]
    fn shade_multiplies_hsl_saturation_and_lightness() {
        // Gray has no saturation: shade is pure lightness scaling.
        assert_color(
            shade(parse_color("#808080").unwrap(), 1.25),
            0.627,
            0.627,
            0.627,
        );
        assert_color(
            shade(parse_color("#808080").unwrap(), 0.5),
            0.251,
            0.251,
            0.251,
        );
        // Pure red: HSL(0, 100%, 50%); shade 0.8 -> HSL(0, 80%, 40%).
        assert_color(
            shade(parse_color("#ff0000").unwrap(), 0.8),
            0.72,
            0.08,
            0.08,
        );
        // Shade clamps instead of wrapping past white.
        assert_color(shade(parse_color("#ffffff").unwrap(), 1.25), 1.0, 1.0, 1.0);
        // Factor 1 is identity, alpha is preserved.
        let color = parse_color("rgba(51, 102, 153, 0.5)").unwrap();
        let shaded = shade(color, 1.0);
        assert_color(shaded, color.red, color.green, color.blue);
        assert!(approx(shaded.alpha, 0.5));
    }

    #[test]
    fn mix_blends_foreground_over_background() {
        let red = parse_color("#ff0000").unwrap();
        let blue = parse_color("#0000ff").unwrap();
        assert_color(mix(red, blue, 0.25), 0.25, 0.0, 0.75);
        assert_color(mix(red, blue, 0.0), 0.0, 0.0, 1.0);
        assert_color(mix(red, blue, 1.0), 1.0, 0.0, 0.0);
        assert!(approx(mix(red, blue, 0.5).alpha, 1.0));
    }

    #[test]
    fn css_mix_weights_second_color_by_factor() {
        let white = parse_color("#ffffff").unwrap();
        let dark = parse_color("#102030").unwrap();
        // Backdrop regression: CSS mix(fg,bg,.99) is 99% bg, not white.
        let backdrop = css_mix(white, dark, 0.99);
        assert!(
            backdrop.red < 0.1 && backdrop.green < 0.15 && backdrop.blue < 0.25,
            "backdrop bg must stay near palette bg: {backdrop:?}"
        );
        assert_color(css_mix(white, dark, 0.0), 1.0, 1.0, 1.0);
    }

    const DARK_PALETTE: &str = "\
[Palette]\n\
Name=Dressing Test\n\
Foreground=#d0d0d0\n\
Background=#102030\n\
Color0=#000000\nColor1=#ff0000\nColor2=#00ff00\nColor3=#ffff00\n\
Color4=#0000ff\nColor5=#ff00ff\nColor6=#00ffff\nColor7=#ffffff\n\
Color8=#808080\nColor9=#ff8080\nColor10=#80ff80\nColor11=#ffff80\n\
Color12=#8080ff\nColor13=#ff80ff\nColor14=#80ffff\nColor15=#ffffff\n";

    #[test]
    fn derives_titlebar_bell_and_scarf_colors_for_dark_face() {
        let palette = parse_palette("dressing-test", DARK_PALETTE).unwrap();
        let colors = DressingColors::from_palette(&palette, true);
        assert!(colors.dark_face);
        // Titlebar bg = shade(bg, 1.25), fg = shade(fg, 1.25).
        assert_eq!(colors.titlebar_background, shade(colors.background, 1.25));
        assert_eq!(colors.titlebar_foreground, shade(colors.foreground, 1.25));
        // Bell fg falls back to titlebar fg; bg mixes Color11 at 25%.
        assert_eq!(colors.bell_foreground, colors.titlebar_foreground);
        assert_eq!(
            colors.bell_background,
            mix(
                parse_color("#ffff80").unwrap(),
                colors.titlebar_background,
                0.25
            )
        );
        // Scarves mix Color1/Color12 over bg at 33% on dark faces.
        assert_eq!(
            colors.superuser_background,
            mix(parse_color("#ff0000").unwrap(), colors.background, 0.33)
        );
        assert_eq!(
            colors.remote_background,
            mix(parse_color("#8080ff").unwrap(), colors.background, 0.33)
        );
        // Accent is GTK CSS mix(Color4, bg, .15): 85% Color4, 15% bg.
        assert_eq!(
            colors.accent_background,
            Some(css_mix(
                parse_color("#0000ff").unwrap(),
                colors.background,
                0.15
            ))
        );
        let accent = colors.accent_background.unwrap();
        assert!(
            accent.blue > 0.85,
            "accent must stay near Color4: {accent:?}"
        );
    }

    #[test]
    fn light_face_and_system_accent_rules() {
        let light = DARK_PALETTE
            .replace("Foreground=#d0d0d0", "Foreground=#202020")
            .replace("Background=#102030", "Background=#f0f0f0")
            .replace(
                "Name=Dressing Test",
                "Name=Light Test\nUseSystemAccent=true",
            );
        let palette = parse_palette("light-test", &light).unwrap();
        let colors = DressingColors::from_palette(&palette, false);
        assert!(!colors.dark_face);
        // Light titlebar bg is the background itself; fg shades by 0.95.
        assert_eq!(colors.titlebar_background, colors.background);
        assert_eq!(colors.titlebar_foreground, shade(colors.foreground, 0.95));
        // Light scarves mix at 50%.
        assert_eq!(
            colors.superuser_background,
            mix(parse_color("#ff0000").unwrap(), colors.background, 0.5)
        );
        // UseSystemAccent leaves the accent alone.
        assert_eq!(colors.accent_background, None);
        assert_eq!(colors.accent_foreground, None);
    }

    #[test]
    fn explicit_dressing_colors_win_over_derived() {
        let explicit = DARK_PALETTE.replace(
            "Color0=",
            "TitlebarBackground=#123456\nSelectedTabBackground=#654321\nBellBackground=#abcdef\nColor0=",
        );
        let palette = parse_palette("explicit", &explicit).unwrap();
        let colors = DressingColors::from_palette(&palette, true);
        assert_eq!(colors.titlebar_background, parse_color("#123456").unwrap());
        assert_eq!(
            colors.selected_tab_background,
            Some(parse_color("#654321").unwrap())
        );
        assert_eq!(colors.bell_background, parse_color("#abcdef").unwrap());
    }

    fn dressing(opacity: f64, blur: bool) -> Dressing {
        let palette = parse_palette("dressing-test", DARK_PALETTE).unwrap();
        Dressing {
            css_class: "window-dressing-1".to_string(),
            colors: DressingColors::from_palette(&palette, true),
            opacity,
            blur_background: blur,
            supports_custom_properties: true,
            supports_backdrop_filter: true,
        }
    }

    #[test]
    fn css_paints_window_alpha_once_and_clears_containers() {
        let css = dressing(0.85, true).css();
        // Palette background #102030 at profile opacity on the window.
        assert!(
            css.contains("background-color: alpha(rgb(16,32,48), 0.850)"),
            "{css}"
        );
        assert!(css.contains("window.window-dressing-1.fullscreen"), "{css}");
        assert!(css.contains("vte-terminal { background: none; }"), "{css}");
        assert!(css.contains("toolbarview"), "{css}");
        assert!(css.contains("background-color: transparent"), "{css}");
        assert!(css.contains("backdrop-filter: blur(24px)"), "{css}");
        assert!(css.contains("tabbar tab:selected"), "{css}");
        assert!(css.contains("popover > contents"), "{css}");
        assert!(css.contains("--accent-bg-color"), "{css}");
        assert!(
            css.contains("@keyframes visual-bell-window-dressing-1-dark"),
            "{css}"
        );
        assert!(css.contains("padding: 7px 6px 3px 6px"), "{css}");
        assert!(
            css.contains("window.window-dressing-1.superuser headerbar"),
            "{css}"
        );
        assert!(
            css.contains("window.window-dressing-1.remote tabbar"),
            "{css}"
        );
        assert!(dressing(0.85, true).transparent());
    }

    #[test]
    fn css_opacity_boundaries() {
        let opaque = dressing(1.0, true).css();
        assert!(opaque.contains("alpha(rgb(16,32,48), 1.000)"), "{opaque}");
        assert!(!dressing(1.0, true).transparent());
        // Blur CSS is scoped to transparent windows, so an opaque window
        // never blurs even with the setting on.
        assert!(
            opaque.contains(".blur-background.transparent-background"),
            "{opaque}"
        );

        let clear = dressing(0.0, false).css();
        assert!(clear.contains("alpha(rgb(16,32,48), 0.000)"), "{clear}");
        assert!(dressing(0.0, false).transparent());
        // Popovers stay at least 85% opaque even at window opacity 0.
        assert!(clear.contains("rgba("), "{clear}");
        // Out-of-range opacity clamps.
        assert!(dressing(2.0, false).css().contains("1.000"));
        assert!(!dressing(2.0, false).transparent());
    }

    #[test]
    fn css_omits_unsupported_features_on_old_gtk() {
        let mut old = dressing(0.85, true);
        old.supports_custom_properties = false;
        old.supports_backdrop_filter = false;
        let css = old.css();
        assert!(!css.contains("--accent-bg-color"), "{css}");
        assert!(!css.contains("backdrop-filter"), "{css}");
        // Core dressing is unaffected.
        assert!(css.contains("alpha(rgb(16,32,48), 0.850)"), "{css}");
    }
}
