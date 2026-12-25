//! The slate application theme. The accent is the profile in effect, so the
//! color on screen says how the laptop is running. These constants are the
//! single source of truth for the egui style and every custom surface.

use eframe::egui::{self, Color32};
use nogimate_core::Profile;

pub(crate) const BACKGROUND: Color32 = Color32::from_rgb(0x1e, 0x24, 0x2c);
pub(crate) const RAISED: Color32 = Color32::from_rgb(0x2b, 0x33, 0x3d);
pub(crate) const SUNKEN: Color32 = Color32::from_rgb(0x17, 0x1c, 0x22);
pub(crate) const BORDER: Color32 = Color32::from_rgb(0x3a, 0x44, 0x50);
pub(crate) const HOVER: Color32 = Color32::from_rgb(0x35, 0x3f, 0x4b);
pub(crate) const PRESSED: Color32 = Color32::from_rgb(0x40, 0x4b, 0x59);
pub(crate) const TEXT: Color32 = Color32::from_rgb(0xe8, 0xed, 0xf2);
pub(crate) const MUTED: Color32 = Color32::from_rgb(0x9f, 0xac, 0xba);
pub(crate) const DANGER: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
pub(crate) const SUCCESS: Color32 = Color32::from_rgb(0x6f, 0xd3, 0x9b);
pub(crate) const WARNING: Color32 = Color32::from_rgb(0xec, 0xc9, 0x5f);
/// The accent while no profile is known to be in effect.
pub(crate) const NEUTRAL: Color32 = Color32::from_rgb(0x8d, 0xa2, 0xb8);

/// The profiles' colors. They stay apart for color-blind readers too, but the
/// name is always next to them.
pub(crate) const fn profile(profile: Profile) -> Color32 {
    match profile {
        Profile::Quiet => Color32::from_rgb(0x5a, 0x8f, 0xe0),
        Profile::Balanced => Color32::from_rgb(0x2b, 0xa5, 0x8c),
        Profile::Performance => Color32::from_rgb(0xde, 0x73, 0x31),
    }
}

/// The CPU and the GPU in the charts. Neither is close to a profile's color.
pub(crate) const CPU: Color32 = Color32::from_rgb(0x9a, 0x7b, 0xe8);
pub(crate) const GPU: Color32 = Color32::from_rgb(0x86, 0xa8, 0x2e);

// Spacing tokens (f32, for `add_space` and `vec2`).
pub(crate) const SPACE_XS: f32 = 4.0;
pub(crate) const SPACE_SM: f32 = 8.0;
pub(crate) const SPACE_MD: f32 = 12.0;
pub(crate) const SPACE_LG: f32 = 22.0;

// Corner radii (u8, for `CornerRadius::same` and `Frame::corner_radius`).
pub(crate) const RADIUS_SM: u8 = 6;
pub(crate) const RADIUS_MD: u8 = 10;

// Font sizes (f32).
pub(crate) const FONT_SMALL: f32 = 12.0;
pub(crate) const FONT_BODY: f32 = 14.0;
pub(crate) const FONT_HEADING: f32 = 16.0;
pub(crate) const FONT_VALUE: f32 = 19.0;
pub(crate) const FONT_TITLE: f32 = 22.0;

/// Installs the Inter fonts and the slate style on the egui context.
pub(crate) fn apply(ctx: &egui::Context) {
    install_fonts(ctx);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(style);
}

fn style(style: &mut egui::Style) {
    use egui::{FontFamily, FontId, TextStyle};

    // Font tokens drive the text styles, retiring most per-call `.size()`.
    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new(FONT_SMALL, FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(FONT_BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(FONT_BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Heading,
            FontId::new(FONT_HEADING, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ]
    .into();

    let visuals = &mut style.visuals;
    *visuals = egui::Visuals::dark();

    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = BACKGROUND;
    visuals.window_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.extreme_bg_color = SUNKEN;
    visuals.faint_bg_color = SUNKEN;
    visuals.selection.bg_fill = PRESSED;
    visuals.selection.stroke = egui::Stroke::new(1.0, TEXT);
    visuals.hyperlink_color = NEUTRAL;

    visuals.widgets.noninteractive.bg_fill = BACKGROUND;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.bg_fill = RAISED;
    visuals.widgets.inactive.weak_bg_fill = RAISED;
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.5, TEXT);
    visuals.widgets.active.bg_fill = PRESSED;
    visuals.widgets.active.weak_bg_fill = PRESSED;
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.5, TEXT);
    visuals.widgets.open.bg_fill = RAISED;
    visuals.widgets.open.weak_bg_fill = RAISED;

    // One shared radius for every standard widget; custom frames use the same
    // token scale.
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(RADIUS_SM);
    }
    visuals.window_corner_radius = egui::CornerRadius::same(RADIUS_MD);
    visuals.menu_corner_radius = egui::CornerRadius::same(RADIUS_MD);

    style.spacing.item_spacing = egui::vec2(SPACE_SM, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);

    // Labels are UI chrome, not document text.
    style.interaction.selectable_labels = false;
}

// The vendored Inter files have their Private Use Area cmap entries stripped so
// they do not shadow the Phosphor icon glyphs that live in the same range.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "inter-bold".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Bold.ttf")).into(),
    );
    fonts.font_data.insert(
        "phosphor".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/Phosphor.ttf")).into(),
    );
    let proportional = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    proportional.insert(0, "inter".to_owned());
    // Phosphor is a fallback so glyphs render inside proportional text runs.
    proportional.insert(1, "phosphor".to_owned());
    fonts.families.insert(
        egui::FontFamily::Name("bold".into()),
        vec!["inter-bold".to_owned(), "phosphor".to_owned()],
    );
    ctx.set_fonts(fonts);
}

/// The bold Inter family for headings and emphasized values.
pub(crate) fn bold() -> egui::FontFamily {
    egui::FontFamily::Name("bold".into())
}
