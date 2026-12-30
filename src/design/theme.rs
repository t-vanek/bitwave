//! Device-local desktop appearance. No palette or font data enters the room protocol.
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Scheme {
    #[default]
    Fluent,
    Emerald,
    Ocean,
    Midnight,
    Graphite,
    Oled,
}
impl Scheme {
    pub const ALL: [Self; 6] = [
        Self::Fluent,
        Self::Emerald,
        Self::Ocean,
        Self::Midnight,
        Self::Graphite,
        Self::Oled,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Fluent => "Fluent Dark",
            Self::Emerald => "Emerald",
            Self::Ocean => "Ocean",
            Self::Midnight => "Midnight",
            Self::Graphite => "Graphite",
            Self::Oled => "OLED",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Typeface {
    #[default]
    Windows,
    BuiltIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ChatStyle {
    #[default]
    Fluent,
    Minimal,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub scheme: Scheme,
    pub accent: Option<[u8; 3]>,
    pub typeface: Typeface,
    pub message_size: u8,
    pub chat_style: ChatStyle,
    pub line_spacing: u8,
    pub avatar_size: u8,
    pub density: u8,
    pub rooms_width: u16,
    pub members_width: u16,
    pub acrylic: u8,
    pub animate_aurora: bool,
    pub voice_wave: bool,
    pub rail: bool,
    pub custom_title: bool,
    pub always_on_top: bool,
    pub presenter_stats: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            scheme: Scheme::default(),
            accent: None,
            typeface: Typeface::Windows,
            message_size: 16,
            chat_style: ChatStyle::Fluent,
            line_spacing: 145,
            avatar_size: 40,
            density: 100,
            rooms_width: 0,
            members_width: 0,
            acrylic: 80,
            animate_aurora: true,
            voice_wave: false,
            rail: true,
            custom_title: true,
            always_on_top: false,
            presenter_stats: false,
        }
    }
}
impl Appearance {
    pub fn normalized(mut self) -> Self {
        self.message_size = self.message_size.clamp(12, 24);
        self.line_spacing = self.line_spacing.clamp(120, 180);
        self.density = self.density.clamp(60, 140);
        self.avatar_size = self.avatar_size.clamp(28, 48);
        self.acrylic = self.acrylic.min(100);
        self
    }
    pub fn paint(self) -> Paint {
        use super::fluent_colors as fc;
        let [bg, input, panel, card, field, action, border, sub, accent] = match self.scheme {
            Scheme::Fluent => [
                fc::BG,
                rgb(0x11151c),
                fc::PANEL,
                rgb(0x202935),
                fc::FIELD,
                rgb(0x2d3946),
                fc::BORDER,
                fc::SUB,
                fc::ACCENT,
            ],
            Scheme::Emerald => [
                0x0e131c, 0x111823, 0x161e2b, 0x1b2533, 0x202c3c, 0x29384a, 0x324154, 0xacbbce,
                0x60e6c1,
            ]
            .map(rgb),
            Scheme::Ocean => [
                0x09131f, 0x0c1a2a, 0x102338, 0x132b43, 0x19354e, 0x214260, 0x2d506b, 0xa9c5de,
                0x70caff,
            ]
            .map(rgb),
            Scheme::Midnight => [
                0x100f20, 0x171629, 0x1b1a31, 0x23213a, 0x2b2843, 0x39345a, 0x494268, 0xbbb5da,
                0xbba4ff,
            ]
            .map(rgb),
            Scheme::Graphite => [
                0x151617, 0x1a1b1e, 0x202124, 0x27282b, 0x2e3034, 0x3e4045, 0x494c50, 0xbdbfc6,
                0xffc47a,
            ]
            .map(rgb),
            Scheme::Oled => [
                0x000000, 0x050506, 0x0a0a0c, 0x111215, 0x181a1d, 0x24262b, 0x363a40, 0xbabdc9,
                0x63efd0,
            ]
            .map(rgb),
        };
        let accent = self.accent.map_or(accent, readable);
        let selected = input.lerp_to_gamma(accent, 0.15);
        // The layout is a property of the desktop, independent of the palette.
        // Tint the same light mask for all schemes. Keep the original blue-green
        // glass for Fluent Dark, and avoid raising the OLED black level.
        let (glass, glow) = match (self.scheme, self.accent) {
            (Scheme::Fluent, None) => (rgb(0x051920), rgb(0x00b7a5).gamma_multiply(0.65)),
            (Scheme::Oled, _) => (bg, accent.gamma_multiply(0.25)),
            _ => (panel, accent.gamma_multiply(0.40)),
        };
        Paint {
            fluent: true,
            rail_bg: bg.lerp_to_gamma(Color32::BLACK, 0.58),
            glass,
            glow,
            bg,
            input,
            panel,
            card,
            field,
            action,
            border,
            sub,
            accent,
            selected,
            ink: fc::INK,
            text: if self.scheme == Scheme::Fluent {
                fc::TEXT
            } else {
                rgb(0xf4f7fd)
            },
            danger: if self.scheme == Scheme::Fluent {
                rgb(0xff626d)
            } else {
                super::ROSE
            },
            acrylic: self.normalized().acrylic,
            message_size: self.normalized().message_size as f32,
            line_spacing: f32::from(self.normalized().line_spacing) / 100.,
            density: f32::from(self.normalized().density) / 100.,
            avatar_size: f32::from(self.normalized().avatar_size),
            chat_style: self.chat_style,
        }
    }
}
fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Paint {
    pub fn control_border(&self) -> Color32 {
        self.border.lerp_to_gamma(self.sub, 0.50)
    }
}
fn luminance(c: Color32) -> f32 {
    let [r, g, b, _] = Rgba::from(c).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
// Lighten just the display color. Keep the exact choice in settings so a user
// can continue editing it without progressively washing it out.
fn readable([r, g, b]: [u8; 3]) -> Color32 {
    let c = Color32::from_rgb(r, g, b);
    if luminance(c) >= 0.50 {
        return c;
    }
    let (mut low, mut high) = (0., 1.);
    for _ in 0..9 {
        let t = (low + high) * 0.5;
        if luminance(c.lerp_to_gamma(Color32::WHITE, t)) < 0.50 {
            low = t;
        } else {
            high = t;
        }
    }
    c.lerp_to_gamma(Color32::WHITE, high)
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Paint {
    pub fluent: bool,
    pub rail_bg: Color32,
    pub glass: Color32,
    pub glow: Color32,
    pub danger: Color32,
    pub acrylic: u8,
    pub bg: Color32,
    pub input: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub field: Color32,
    pub action: Color32,
    pub border: Color32,
    pub text: Color32,
    pub sub: Color32,
    pub selected: Color32,
    pub accent: Color32,
    pub ink: Color32,
    pub message_size: f32,
    pub line_spacing: f32,
    pub avatar_size: f32,
    pub density: f32,
    pub chat_style: ChatStyle,
}

// egui paints the desktop, detached player and PiP on the event-loop thread.
// Resolve once per change, with no locks or color conversion in the paint path.
thread_local! {
    static CURRENT: Cell<(Option<Appearance>, Paint)> = {
        // Embedded controls have the original geometry until the desktop installs
        // its selected appearance, before the first window layout.
        let base = Appearance { scheme: Scheme::Emerald, ..Default::default() };
        Cell::new((None, Paint { fluent: false, ..base.paint() }))
    };
}
pub fn activate(appearance: Appearance) {
    CURRENT.with(|state| {
        if state.get().0 != Some(appearance) {
            state.set((Some(appearance), appearance.paint()));
        }
    });
}
/// Limit a draft palette to the preview painter, even during unwinding.
pub fn preview_palette(value: Appearance, draw: impl FnOnce()) {
    struct Restore((Option<Appearance>, Paint));
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|state| state.set(self.0));
        }
    }
    let _guard = Restore(CURRENT.with(Cell::get));
    activate(value);
    draw();
}
#[inline]
pub fn swatch() -> Paint {
    CURRENT.with(|state| state.get().1)
}

pub fn display_font(p: &Painter, size: f32) -> FontId {
    if size == 28. && swatch().fluent {
        let light = FontFamily::Name("BitWave Title".into());
        if p.ctx()
            .fonts(|f| f.definitions().families.contains_key(&light))
        {
            return FontId::new(size, light);
        }
    }
    if (swatch().fluent && (16.0..20.0).contains(&size)) || (!swatch().fluent && size >= 17.) {
        let family = p.ctx().style().text_styles[&TextStyle::Heading]
            .family
            .clone();
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    }
}

pub fn install_fonts(ctx: &Context, face: Typeface) {
    let mut fonts = FontDefinitions::default();
    let mut heading = FontFamily::Proportional;
    if let Some(dir) = std::env::var_os("SystemRoot") {
        let dir = std::path::PathBuf::from(dir).join("Fonts");
        let mut add = |file: &str, name: &str| {
            let Ok(bytes) = std::fs::read(dir.join(file)) else {
                return false;
            };
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes).into());
            true
        };
        let emoji = add("seguiemj.ttf", "windows-emoji");
        let system = face == Typeface::Windows
            && (add("SegUIVar.ttf", "segoe") || add("segoeui.ttf", "segoe"));
        let bold = system && add("seguisb.ttf", "segoe-semibold");
        let family = fonts.families.entry(FontFamily::Proportional).or_default();
        if emoji {
            family.insert(1.min(family.len()), "windows-emoji".into());
        }
        if system {
            family.insert(0, "segoe".into());
        }
        let fallback = family.clone();
        if system
            && (add("CascadiaMono.ttf", "cascadia")
                || add("CascadiaMonoPL.ttf", "cascadia")
                || add("consola.ttf", "cascadia"))
        {
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "cascadia".into());
        }
        if system && add("segoeuib.ttf", "segoe-bold") {
            let mut bold = fallback.clone();
            bold.insert(0, "segoe-bold".into());
            fonts
                .families
                .insert(FontFamily::Name("BitWave Bold".into()), bold);
        }
        if system && add("segoeuisl.ttf", "segoe-semilight") {
            let mut titles = fallback.clone();
            titles.insert(0, "segoe-semilight".into());
            fonts
                .families
                .insert(FontFamily::Name("BitWave Title".into()), titles);
        }
        if bold {
            let mut labels = fallback;
            labels.insert(0, "segoe-semibold".into());
            heading = FontFamily::Name("BitWave Heading".into());
            fonts.families.insert(heading.clone(), labels);
        }
    }
    ctx.set_fonts(fonts);
    // set_fonts takes effect on the next pass. Do not select a named family
    // while drawing the previous atlas.
    ctx.data_mut(|d| d.insert_temp(Id::new("next-heading"), heading));
    ctx.request_repaint();
}

pub fn apply_heading(ctx: &Context) {
    let Some(family) = ctx.data_mut(|d| d.remove_temp::<FontFamily>(Id::new("next-heading")))
    else {
        return;
    };
    if ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        ctx.style_mut(|s| {
            s.text_styles
                .insert(TextStyle::Heading, FontId::new(21., family));
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intensity_round_trips_and_old_profiles_receive_the_default() {
        let old: Appearance =
            serde_json::from_str(r#"{"scheme":"Fluent","message_size":18}"#).unwrap();
        assert_eq!((old.message_size, old.acrylic), (18, 80));
        assert!(old.animate_aurora);
        assert!(!old.voice_wave);
        for n in [0, 42, 100, 255] {
            let encoded = serde_json::to_string(&Appearance {
                acrylic: n,
                animate_aurora: false,
                ..old
            })
            .unwrap();
            let restored: Appearance = serde_json::from_str(&encoded).unwrap();
            assert!(!restored.normalized().animate_aurora);
            assert_eq!(restored.normalized().acrylic, n.min(100));
            assert_eq!(restored.paint().acrylic, n.min(100));
        }
    }
    #[test]
    fn fluent_palettes_keep_their_original_colors_and_honor_custom_accents() {
        for (scheme, bg, accent) in [
            (Scheme::Fluent, 0x14171e, 0x72f4c9),
            (Scheme::Emerald, 0x0e131c, 0x60e6c1),
            (Scheme::Ocean, 0x09131f, 0x70caff),
            (Scheme::Midnight, 0x100f20, 0xbba4ff),
            (Scheme::Graphite, 0x151617, 0xffc47a),
            (Scheme::Oled, 0x000000, 0x63efd0),
        ] {
            let config = Appearance {
                scheme,
                ..Default::default()
            };
            let native = config.paint();
            assert!(native.fluent);
            assert_eq!((native.bg, native.accent), (rgb(bg), rgb(accent)));
            let custom = Appearance {
                accent: Some([255, 180, 200]),
                ..config
            }
            .paint();
            assert_eq!(
                (custom.bg, custom.panel, custom.text),
                (native.bg, native.panel, native.text)
            );
            assert_ne!(custom.glow, native.glow);
            assert!(custom.glow.r() > custom.glow.b() && custom.glow.b() > custom.glow.g());
            if scheme == Scheme::Oled {
                assert_eq!(native.rail_bg, Color32::BLACK);
                assert_eq!(native.glass, Color32::BLACK);
            }
        }
    }

    #[test]
    fn contrast_and_defaults() {
        let empty: Appearance = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, Appearance::default());
        let contrast = |a, b| (luminance(a) + 0.05) / (luminance(b) + 0.05);
        for scheme in Scheme::ALL {
            for accent in [
                None,
                Some([0, 0, 0]),
                Some([241, 4, 0]),
                Some([0, 0, 255]),
                Some([255, 255, 255]),
            ] {
                let p = Appearance {
                    scheme,
                    accent,
                    ..empty
                }
                .paint();
                assert!(contrast(p.accent, p.panel) > 4.5);
                assert!(contrast(p.accent, p.selected) > 4.5);
                assert!(contrast(p.sub, p.card) > 4.5);
                for bg in [p.input, p.panel, p.card] {
                    assert!(contrast(p.control_border(), bg) >= 3., "{scheme:?} {bg:?}");
                }
                assert!(contrast(p.accent, p.ink) > 4.5);
                assert!(contrast(p.text, p.bg) > 7.);
                assert_eq!(p.bg == Color32::BLACK, scheme == Scheme::Oled);
            }
        }
    }
}
