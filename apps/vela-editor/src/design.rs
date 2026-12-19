//! Small, reusable visual language for the CUBES editor.
//!
//! Panels should use these tokens and components instead of repeating colours,
//! margins, and button styles. This keeps the editor looking like one product
//! without introducing a new UI framework.

use egui::{
    Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, TextStyle, Theme, Ui, vec2,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

pub const SPACING_XS: f32 = 4.0;
pub const SPACING_SM: f32 = 8.0;
pub const SPACING_MD: f32 = 12.0;
pub const SPACING_LG: f32 = 18.0;

/// The radii of the shape language (tokens.json): pill-soft for controls,
/// smaller for window glass, inset for thumbnails and reduced-effects
/// controls. Reduced-effects mode flattens the control radius to inset.
pub const CONTROL_RADIUS: u8 = 8;
pub const SURFACE_RADIUS: u8 = 6;
pub const RADIUS_INSET: u8 = 4;

/// Stroke width of a hairline (tokens.json): borders, separators and tab
/// underlines are one point everywhere.
pub const HAIRLINE_PT: f32 = 1.0;

/// Selected-row fill alpha over the accent (tokens.json): 120 normally,
/// 70 in reduced-effects mode so selected rows stay readable.
pub const SELECTION_ALPHA: u8 = 120;
pub const SELECTION_ALPHA_REDUCED: u8 = 70;

/// Floating-window glass fill alpha over the panel colour (tokens.json
/// tier 2): fully opaque in reduced-effects mode.
pub const WINDOW_FILL_ALPHA_DARK: u8 = 242;
pub const WINDOW_FILL_ALPHA_LIGHT: u8 = 245;

/// Aero edge-light alpha: one 1px white line on the top edge of raised
/// surfaces, stronger on the pale light theme (tokens.json glass).
const EDGE_LIGHT_ALPHA_DARK: u8 = 90;
const EDGE_LIGHT_ALPHA_LIGHT: u8 = 170;

/// Type sizes outside the TextStyle roles, named once instead of literals
/// (tokens.json type scale: caption 11 / small 12 / body 14 / button 14 /
/// section 13 / panel title 15 / dialog title 19 / wordmark 16). Sizes are
/// points: UI scale is applied by `pixels_per_point` (app.rs), never here.
pub const FONT_CAPTION: f32 = 11.0;
pub const FONT_SMALL: f32 = 12.0;
pub const FONT_BODY: f32 = 14.0;
pub const FONT_BUTTON: f32 = 14.0;
pub const FONT_PANEL_TITLE: f32 = 15.0;
pub const FONT_SECTION: f32 = 13.0;
/// Documented exception to the Button role (tokens.json §1.4): compact
/// toolbar buttons use Small instead of the 14pt Button role.
pub const FONT_BUTTON_SMALL: f32 = 12.0;
pub const FONT_DIALOG_TITLE: f32 = 19.0;
pub const FONT_APP_TITLE: f32 = 16.0;
/// The CUBES wordmark role (tokens.json `wordmark`); same size as the
/// historic app-title constant kept for existing call sites.
pub const FONT_WORDMARK: f32 = FONT_APP_TITLE;

/// Static Fira faces embedded from `assets/fonts/` (ART_DIRECTION §3).
/// The SIL Open Font License 1.1 texts ship beside the TTFs in that
/// directory and the About window credits both families.
const FIRA_SANS_REGULAR: &[u8] = include_bytes!("../assets/fonts/FiraSans-Regular.ttf");
const FIRA_SANS_BOLD: &[u8] = include_bytes!("../assets/fonts/FiraSans-Bold.ttf");
const FIRA_SANS_ITALIC: &[u8] = include_bytes!("../assets/fonts/FiraSans-Italic.ttf");
const FIRA_SANS_BOLD_ITALIC: &[u8] = include_bytes!("../assets/fonts/FiraSans-BoldItalic.ttf");
const FIRA_MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/FiraMono-Regular.ttf");
const FIRA_MONO_BOLD: &[u8] = include_bytes!("../assets/fonts/FiraMono-Bold.ttf");

/// Named egui families for the non-Regular Fira faces. egui selects a
/// face only by family: `RichText::strong()` changes text colour only
/// and `italics()` shears glyphs, so neither picks Bold/Italic faces.
pub const FIRA_BOLD_FAMILY: &str = "FiraSans-Bold";
pub const FIRA_ITALIC_FAMILY: &str = "FiraSans-Italic";
pub const FIRA_BOLD_ITALIC_FAMILY: &str = "FiraSans-BoldItalic";
pub const FIRA_MONO_BOLD_FAMILY: &str = "FiraMono-Bold";

/// The editor font set (ART_DIRECTION §3): Fira Sans leads the
/// proportional family and Fira Mono the monospace family, with egui's
/// built-in fonts kept appended as fallback so glyphs Fira lacks
/// (emoji, symbols, CJK) still degrade gracefully. Bold/Italic faces
/// are registered as named families selected via the `fira_*` helpers.
pub fn font_definitions() -> FontDefinitions {
    fn insert(fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]) {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    fn named_family(primary: &str, regular: &str, fallback: &[String]) -> Vec<String> {
        let mut chain = vec![primary.to_owned(), regular.to_owned()];
        chain.extend(fallback.iter().cloned());
        chain
    }

    let mut fonts = FontDefinitions::default();
    let proportional_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace_fallback = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    insert(&mut fonts, "FiraSans-Regular", FIRA_SANS_REGULAR);
    insert(&mut fonts, FIRA_BOLD_FAMILY, FIRA_SANS_BOLD);
    insert(&mut fonts, FIRA_ITALIC_FAMILY, FIRA_SANS_ITALIC);
    insert(&mut fonts, FIRA_BOLD_ITALIC_FAMILY, FIRA_SANS_BOLD_ITALIC);
    insert(&mut fonts, "FiraMono-Regular", FIRA_MONO_REGULAR);
    insert(&mut fonts, FIRA_MONO_BOLD_FAMILY, FIRA_MONO_BOLD);

    let mut proportional = vec!["FiraSans-Regular".to_owned()];
    proportional.extend(proportional_fallback.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);

    let mut monospace = vec!["FiraMono-Regular".to_owned()];
    monospace.extend(monospace_fallback.iter().cloned());
    fonts.families.insert(FontFamily::Monospace, monospace);

    fonts.families.insert(
        FontFamily::Name(FIRA_BOLD_FAMILY.into()),
        named_family(FIRA_BOLD_FAMILY, "FiraSans-Regular", &proportional_fallback),
    );
    fonts.families.insert(
        FontFamily::Name(FIRA_ITALIC_FAMILY.into()),
        named_family(
            FIRA_ITALIC_FAMILY,
            "FiraSans-Regular",
            &proportional_fallback,
        ),
    );
    fonts.families.insert(
        FontFamily::Name(FIRA_BOLD_ITALIC_FAMILY.into()),
        named_family(
            FIRA_BOLD_ITALIC_FAMILY,
            "FiraSans-Regular",
            &proportional_fallback,
        ),
    );
    fonts.families.insert(
        FontFamily::Name(FIRA_MONO_BOLD_FAMILY.into()),
        named_family(
            FIRA_MONO_BOLD_FAMILY,
            "FiraMono-Regular",
            &monospace_fallback,
        ),
    );
    fonts
}

/// Bold Fira Sans at `size` points (headings, the wordmark).
pub fn fira_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FIRA_BOLD_FAMILY.into()))
}

/// Italic Fira Sans at `size` points. Registered for later slices
/// (e.g. hidden-entity rows); no call site selects it yet.
#[allow(dead_code)]
pub fn fira_italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FIRA_ITALIC_FAMILY.into()))
}

/// Bold-italic Fira Sans at `size` points. Registered for later
/// slices; no call site selects it yet.
#[allow(dead_code)]
pub fn fira_bold_italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FIRA_BOLD_ITALIC_FAMILY.into()))
}

/// Fira Mono (Regular) at `size` points, via the Monospace family
/// whose first entry is FiraMono-Regular.
pub fn fira_monospace(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Bold Fira Mono at `size` points. Registered for later slices
/// (e.g. emphasized numeric readouts); no call site selects it yet.
#[allow(dead_code)]
pub fn fira_monospace_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FIRA_MONO_BOLD_FAMILY.into()))
}

/// Settings pilot geometry (UI_SPEC §4, tokens.json spacing): the one
/// window every other floating window copies.
pub const SETTINGS_DEFAULT_SIZE: [f32; 2] = [880.0, 600.0];
pub const SETTINGS_MIN_SIZE: [f32; 2] = [640.0, 420.0];
pub const SETTINGS_SIDEBAR_WIDTH: f32 = 200.0;
pub const SETTINGS_SEARCH_WIDTH: f32 = 220.0;

/// Floating windows are sized to content but capped at 92% of screen
/// width and 86% of screen height (UI_SPEC §1.2 rule 4).
pub const DIALOG_MAX_WIDTH_FRACTION: f32 = 0.92;
pub const DIALOG_MAX_HEIGHT_FRACTION: f32 = 0.86;

/// Modal backdrop dim (tokens.json `backdrop` [3, 18, 26, 120]): drawn
/// behind true modals only (new/open project, generic confirm — UI_SPEC
/// §1.2 rule 7). Settings, the palette and the simple windows never dim.
/// A function, not a const: `from_rgba_unmultiplied` is not const fn.
pub fn modal_backdrop_color() -> Color32 {
    Color32::from_rgba_unmultiplied(3, 18, 26, 120)
}

/// The viewport toolbar chip: deep translucent ocean glass in both themes.
pub fn chip_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(14, 64, 80, 205)
}
pub const CHIP_TEXT: Color32 = Color32::from_rgb(240, 252, 254);
pub const CHIP_ACCENT: Color32 = Color32::from_rgb(140, 224, 238);
pub const CHIP_MUTED: Color32 = Color32::from_rgb(160, 200, 210);

/// The Aero gloss band: one translucent white line along the top edge of a
/// raised surface. Painted last in a panel so it sits over the fill. The
/// light theme needs a stronger line over its pale fill (tokens.json).
pub fn gloss_top_line(ui: &Ui) {
    let rect = ui.clip_rect();
    let alpha = if ui.visuals().dark_mode {
        EDGE_LIGHT_ALPHA_DARK
    } else {
        EDGE_LIGHT_ALPHA_LIGHT
    };
    ui.painter().hline(
        rect.x_range(),
        rect.top() + 1.0,
        Stroke::new(
            HAIRLINE_PT,
            Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
        ),
    );
}

/// Paints the glossy vertical gradient of the application chrome: a lighter
/// aqua at the top falling into the deep ocean base, with a soft white gloss
/// over the upper part and a hairline highlight - the Frutiger Aero glass
/// band the reference shows, instead of a flat strip.
pub fn paint_aero_gradient(painter: &Painter, rect: Rect, dark: bool) {
    let (top, bottom, gloss) = if dark {
        (
            Color32::from_rgb(22, 112, 140),
            Color32::from_rgb(9, 58, 76),
            26,
        )
    } else {
        (
            Color32::from_rgb(220, 246, 252),
            Color32::from_rgb(146, 206, 222),
            70,
        )
    };
    let mut mesh = egui::Mesh::default();
    let vertex = |pos: Pos2, color: Color32| egui::epaint::Vertex {
        pos,
        uv: egui::epaint::WHITE_UV,
        color,
    };
    mesh.vertices.push(vertex(rect.left_top(), top));
    mesh.vertices.push(vertex(rect.right_top(), top));
    mesh.vertices.push(vertex(rect.right_bottom(), bottom));
    mesh.vertices.push(vertex(rect.left_bottom(), bottom));
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
    // The gloss: a translucent white band over the upper part, fading out.
    let gloss_rect = Rect::from_min_max(
        rect.left_top(),
        egui::pos2(rect.right(), rect.top() + rect.height() * 0.46),
    );
    painter.rect_filled(
        gloss_rect,
        0.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, gloss),
    );
    painter.hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(HAIRLINE_PT, Color32::from_white_alpha(90)),
    );
}

/// The accent colour of the editor: the aqua of the Frutiger Aero era —
/// optimistic, glossy cyan rather than a developer tool's steel blue.
pub const ACCENT: Color32 = Color32::from_rgb(18, 158, 190);
/// The accent colour used for selected rows and active tabs.
pub const ACCENT_MUTED: Color32 = Color32::from_rgb(10, 110, 140);
/// Small accent text/links on dark panels (tokens.json): `#129EBE` itself
/// is reserved for ≥14pt semibold text, icons and strokes on dark.
pub const ACCENT_TEXT_ON_DARK: Color32 = Color32::from_rgb(87, 200, 232);
pub const WARNING: Color32 = Color32::from_rgb(232, 168, 64);
pub const ERROR: Color32 = Color32::from_rgb(226, 96, 110);
pub const SUCCESS: Color32 = Color32::from_rgb(72, 182, 118);

/// The background of the panels and docks: deep ocean glass in the dark theme.
const DARK_PANEL: Color32 = Color32::from_rgb(19, 56, 74);
/// The background of the buttons and the raised surfaces.
const DARK_RAISED: Color32 = Color32::from_rgb(32, 82, 100);
/// The background of a hovered button.
const DARK_HOVER: Color32 = Color32::from_rgb(44, 104, 122);
/// The border between the panels.
const DARK_BORDER: Color32 = Color32::from_rgb(70, 146, 168);
/// Hovered/focused field stroke companion (tokens.json, proposed).
const DARK_BORDER_STRONG: Color32 = Color32::from_rgb(94, 163, 184);
/// The background of the text fields and the tree.
const DARK_INPUT: Color32 = Color32::from_rgb(13, 42, 56);
const DARK_TEXT: Color32 = Color32::from_rgb(232, 248, 250);
const DARK_MUTED: Color32 = Color32::from_rgb(148, 192, 202);
/// Disabled control fill and labels, dark (tokens.json, proposed).
const DARK_DISABLED_FILL: Color32 = Color32::from_rgb(22, 51, 63);
const DARK_DISABLED_TEXT: Color32 = Color32::from_rgb(127, 168, 180);
/// Application-bar fill, dark.
const DARK_APP_BAR: Color32 = Color32::from_rgb(16, 96, 122);

const LIGHT_PANEL: Color32 = Color32::from_rgb(230, 245, 248);
const LIGHT_RAISED: Color32 = Color32::from_rgb(252, 254, 255);
const LIGHT_HOVER: Color32 = Color32::from_rgb(200, 236, 242);
const LIGHT_BORDER: Color32 = Color32::from_rgb(156, 208, 218);
/// Hovered/focused field stroke companion, light (tokens.json, proposed).
const LIGHT_BORDER_STRONG: Color32 = Color32::from_rgb(127, 190, 205);
const LIGHT_INPUT: Color32 = Color32::from_rgb(255, 255, 255);
const LIGHT_TEXT: Color32 = Color32::from_rgb(16, 50, 60);
const LIGHT_MUTED: Color32 = Color32::from_rgb(82, 122, 132);
/// Disabled control fill and labels, light (tokens.json, proposed).
const LIGHT_DISABLED_FILL: Color32 = Color32::from_rgb(221, 238, 242);
const LIGHT_DISABLED_TEXT: Color32 = Color32::from_rgb(138, 163, 171);
/// Application-bar fill, light.
const LIGHT_APP_BAR: Color32 = Color32::from_rgb(176, 224, 234);

pub fn apply(context: &Context, dark: bool, reduced_effects: bool) {
    let theme = if dark { Theme::Dark } else { Theme::Light };
    let mut style = (*context.style_of(theme)).clone();

    let (panel, raised, hover, border, border_strong, input, text, muted, accent_fill) = if dark {
        (
            DARK_PANEL,
            DARK_RAISED,
            DARK_HOVER,
            DARK_BORDER,
            DARK_BORDER_STRONG,
            DARK_INPUT,
            DARK_TEXT,
            DARK_MUTED,
            ACCENT_MUTED,
        )
    } else {
        (
            LIGHT_PANEL,
            LIGHT_RAISED,
            LIGHT_HOVER,
            LIGHT_BORDER,
            LIGHT_BORDER_STRONG,
            LIGHT_INPUT,
            LIGHT_TEXT,
            LIGHT_MUTED,
            ACCENT,
        )
    };

    style.visuals.panel_fill = panel;
    // Tier-2 glass: floating windows get the panel colour at token alpha
    // (fully opaque in reduced-effects mode, tokens.json).
    let window_alpha = if reduced_effects {
        255
    } else if dark {
        WINDOW_FILL_ALPHA_DARK
    } else {
        WINDOW_FILL_ALPHA_LIGHT
    };
    style.visuals.window_fill =
        Color32::from_rgba_unmultiplied(panel.r(), panel.g(), panel.b(), window_alpha);
    style.visuals.extreme_bg_color = input;
    style.visuals.faint_bg_color = raised;
    style.visuals.override_text_color = Some(text);
    style.visuals.weak_text_color = Some(muted);
    style.visuals.hyperlink_color = if dark { ACCENT_TEXT_ON_DARK } else { ACCENT };
    style.visuals.error_fg_color = ERROR;
    style.visuals.warn_fg_color = WARNING;

    style.visuals.widgets.noninteractive.bg_fill = raised;
    style.visuals.widgets.noninteractive.fg_stroke.color = muted;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(HAIRLINE_PT, border);
    style.visuals.widgets.inactive.bg_fill = raised;
    style.visuals.widgets.inactive.fg_stroke.color = text;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(HAIRLINE_PT, border);
    style.visuals.widgets.hovered.bg_fill = hover;
    style.visuals.widgets.hovered.fg_stroke.color = text;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(HAIRLINE_PT, border_strong);
    style.visuals.widgets.active.bg_fill = accent_fill;
    style.visuals.widgets.active.fg_stroke.color = text;
    style.visuals.widgets.active.bg_stroke = Stroke::new(HAIRLINE_PT, ACCENT);
    style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(
        ACCENT.r(),
        ACCENT.g(),
        ACCENT.b(),
        if reduced_effects {
            SELECTION_ALPHA_REDUCED
        } else {
            SELECTION_ALPHA
        },
    );
    style.visuals.selection.stroke = Stroke::new(HAIRLINE_PT, ACCENT);

    // Frutiger Aero controls are glossy and round-cornered, not sharp
    // developer-tool rectangles. Reduced-effects mode keeps the identity
    // colours but flattens the corners and tightens spacing for weak GPUs.
    let corner = if reduced_effects {
        RADIUS_INSET
    } else {
        CONTROL_RADIUS
    };
    for widgets in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
    ] {
        widgets.corner_radius = CornerRadius::same(corner);
    }

    style.spacing.item_spacing = if reduced_effects {
        vec2(6.0, 5.0)
    } else {
        vec2(7.0, 7.0)
    };
    style.spacing.button_padding = vec2(10.0, 6.0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.window_margin = egui::Margin::same(10);
    style.spacing.interact_size.y = 24.0;

    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(FONT_SMALL));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(FONT_BODY));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(FONT_BUTTON));
    style
        .text_styles
        .insert(TextStyle::Monospace, fira_monospace(FONT_BODY));
    // Dialog titles are SemiBold per the type scale; Bold is the closest
    // shipped static face (no SemiBold TTF is bundled).
    style
        .text_styles
        .insert(TextStyle::Heading, fira_bold(FONT_DIALOG_TITLE));

    context.set_style_of(theme, style);
    context.set_theme(theme);
}

/// The floating glass card of a dock: inset from the panel's edges by a small
/// gap (so the docks read as cards over the window, like the reference),
/// rounded, with an aqua hairline.
pub fn panel_frame(dark: bool) -> Frame {
    let (fill, stroke) = if dark {
        (
            Color32::from_rgba_unmultiplied(16, 52, 68, 235),
            Color32::from_rgba_unmultiplied(120, 210, 228, 90),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(238, 249, 252, 240),
            Color32::from_rgba_unmultiplied(18, 158, 190, 90),
        )
    };
    Frame::new()
        .inner_margin(egui::Margin::same(SPACING_MD as i8))
        .corner_radius((SURFACE_RADIUS + 4) as f32)
        .fill(fill)
        .stroke(Stroke::new(HAIRLINE_PT, stroke))
}

/// The glossy application bar across the top: a deep aqua strip in the dark
/// theme and a pale glass strip in the light theme, so the identity colour
/// survives the reduced-effects look as well.
pub fn menu_frame(dark: bool) -> Frame {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(10, 4))
        .fill(if dark { DARK_APP_BAR } else { LIGHT_APP_BAR })
        .stroke(Stroke::new(HAIRLINE_PT, ACCENT))
}

// NOTE: the old boxed `surface_frame` helper was removed with the Settings
// pilot (UI_SPEC §4: flat content, no nested boxes). A summary-card slice
// that needs a tier-1 card frame should reintroduce it from git history.

pub fn panel_heading(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    panel_heading_with_icon(ui, None, title, subtitle);
}

/// [`panel_heading`] with an SVG glyph before the title.
pub fn panel_heading_with_icon(
    ui: &mut Ui,
    icon: Option<&'static str>,
    title: &str,
    subtitle: Option<&str>,
) {
    // A glossy header band: a bright top hairline over a faint lift, the
    // icon, the bold title and the weak subtitle, then a separator.
    let height = FONT_PANEL_TITLE + SPACING_SM;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::same(RADIUS_INSET),
        Color32::from_rgba_unmultiplied(255, 255, 255, 14),
    );
    painter.hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(HAIRLINE_PT, Color32::from_white_alpha(60)),
    );
    let mut left = rect.left_center();
    if let Some(icon) = icon {
        let icon_rect = Rect::from_center_size(left + vec2(8.0, 0.0), vec2(16.0, 16.0));
        draw_svg_icon_at(ui, icon_rect, icon, ACCENT_TEXT_ON_DARK);
        left += vec2(22.0, 0.0);
    }
    let title_font = fira_bold(FONT_PANEL_TITLE);
    let title_color = ui.visuals().strong_text_color();
    let galley = painter.layout_no_wrap(title.to_owned(), title_font, title_color);
    let title_width = galley.size().x;
    painter.galley(left - vec2(0.0, galley.size().y * 0.5), galley, title_color);
    if let Some(subtitle) = subtitle {
        painter.text(
            left + vec2(title_width + SPACING_SM, 0.0),
            egui::Align2::LEFT_CENTER,
            subtitle,
            FontId::proportional(FONT_SMALL),
            ui.visuals().weak_text_color(),
        );
    }
    ui.add_space(SPACING_XS);
    separator(ui);
    ui.add_space(SPACING_SM);
}

pub fn section(ui: &mut Ui, id: &str, title: &str, content: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt(id)
        .default_open(true)
        .show(ui, |ui| {
            ui.add_space(SPACING_XS);
            content(ui);
            ui.add_space(SPACING_SM);
        });
}

/// A category heading of the inspector, in the style of the Godot editor: a bold
/// title with a thin line that reaches the edge of the panel.
pub fn category_header(ui: &mut Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().font(fira_bold(FONT_SECTION)));
        let color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().add(Shape::line_segment(
            [rect.left_center(), rect.right_center()],
            Stroke::new(HAIRLINE_PT, color),
        ));
    });
}

pub fn labelled_field(ui: &mut Ui, label: &str, widget: impl FnOnce(&mut Ui) -> egui::Response) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).weak());
        widget(ui);
    });
}

pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    )
}

pub fn toolbar_button(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    enabled: bool,
    tooltip: &str,
) -> bool {
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(label).size(FONT_BUTTON_SMALL))
            .min_size(vec2(44.0, 24.0))
            .selected(selected),
    )
    .on_hover_text(tooltip)
    .clicked()
}

/// The one primary action of a surface (UI_SPEC §1.2 rule 6): accent-filled,
/// white semibold text, disabled with the token disabled fill/text instead
/// of a fake-enabled button. Flat fill for now; the two-stop gradient
/// painter in ART_DIRECTION §2.3 is a later slice (egui `Button` fills are
/// flat, and the gradient needs a custom painter per button).
pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let (fill, text_color) = if enabled {
        (ACCENT, Color32::WHITE)
    } else if dark {
        (DARK_DISABLED_FILL, DARK_DISABLED_TEXT)
    } else {
        // tokens.json primary disabled (light): border fill, muted text.
        (LIGHT_DISABLED_FILL, LIGHT_DISABLED_TEXT)
    };
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(label).strong().color(text_color))
            .fill(fill)
            .min_size(vec2(72.0, 28.0)),
    )
    .clicked()
}

/// A tab of a dock, in the style of the reference: the active tab is a glossy
/// aqua chip, the others quiet text.
pub fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let color = if selected {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let button = Button::new(RichText::new(label).strong().color(color))
        .min_size(vec2(0.0, 24.0))
        .corner_radius(CornerRadius::same(CONTROL_RADIUS));
    let button = if selected {
        button.fill(ACCENT_MUTED).stroke(Stroke::new(
            HAIRLINE_PT,
            Color32::from_rgba_unmultiplied(150, 230, 244, 120),
        ))
    } else {
        button.fill(Color32::TRANSPARENT)
    };
    ui.add(button).on_hover_text(label).clicked()
}

/// A full-width sideways-nav row (settings sidebar): filled when active,
/// never an underline.
pub fn nav_row_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text_color = if selected {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let button = Button::new(RichText::new(label).strong().color(text_color))
        .min_size(vec2(ui.available_width(), 28.0));
    let button = if selected {
        button.fill(ACCENT)
    } else {
        button.fill(Color32::TRANSPARENT)
    };
    ui.add(button).on_hover_text(label).clicked()
}

pub fn status_pill(ui: &mut Ui, label: &str, color: Color32) {
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 46);
    let response = ui.add(
        Button::new(RichText::new(label).small().strong().color(color))
            .fill(fill)
            .stroke(Stroke::new(HAIRLINE_PT, color))
            .min_size(vec2(0.0, 20.0)),
    );
    response.on_hover_text(label);
}

/// A workspace tab: a filled pill when active, quiet text when not. Used
/// only for the top-level workspace selector; dock tabs keep `tab_button`.
pub fn pill_tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    pill_tab_button_tooltipped(ui, label, selected, label)
}

/// [`pill_tab_button`] with an explicit hover tooltip (the `Custom`
/// workspace pill explains why it shows instead of repeating its label).
pub fn pill_tab_button_tooltipped(ui: &mut Ui, label: &str, selected: bool, tooltip: &str) -> bool {
    let text_color = if selected {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let button =
        Button::new(RichText::new(label).strong().color(text_color)).min_size(vec2(76.0, 26.0));
    let button = if selected {
        // The active pill is the glossy accent chip of the reference: a
        // bright aqua fill with a pale highlight edge.
        button
            .fill(ACCENT)
            .stroke(Stroke::new(HAIRLINE_PT, Color32::from_rgb(150, 230, 244)))
    } else if ui.visuals().dark_mode {
        button
            .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 18))
            .stroke(Stroke::new(
                HAIRLINE_PT,
                Color32::from_rgba_unmultiplied(150, 226, 240, 70),
            ))
    } else {
        button
            .fill(Color32::from_rgba_unmultiplied(18, 158, 190, 26))
            .stroke(Stroke::new(
                HAIRLINE_PT,
                Color32::from_rgba_unmultiplied(18, 158, 190, 90),
            ))
    };
    ui.add(button).on_hover_text(tooltip).clicked()
}

pub fn empty_state(ui: &mut Ui, title: &str, help: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(SPACING_LG);
        ui.label(RichText::new(title).strong().font(fira_bold(FONT_BODY)));
        ui.label(RichText::new(help).weak().small());
        ui.add_space(SPACING_LG);
    });
}

pub fn separator(ui: &mut Ui) {
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(2.0);
}

/// Collapsible property group with a stable id, so egui remembers its open state.
pub fn property_section(ui: &mut Ui, id: &str, title: &str, content: impl FnOnce(&mut Ui)) {
    property_section_with_default(ui, id, title, true, None, content);
}

/// [`property_section`] with an explicit default state and optional
/// per-frame force (UI_SPEC §10.1 Beginner density): Beginner mode
/// starts Physics/Particles collapsed, but a property-filter search
/// that matches the section forces it open that frame so the searched
/// control is never hidden behind the Beginner default. Pro callers
/// pass `(true, None)` and render byte-for-byte as `property_section`.
pub fn property_section_with_default(
    ui: &mut Ui,
    id: &str,
    title: &str,
    default_open: bool,
    force_open: Option<bool>,
    content: impl FnOnce(&mut Ui),
) {
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt(id)
        .default_open(default_open)
        .open(force_open)
        .show(ui, content);
}

/// A labelled inspector row with an optional revert action when the value is non-default.
/// Returns `(widget_changed, revert_clicked)`.
pub fn property_row<R>(
    ui: &mut Ui,
    label: &str,
    revert_tooltip: &str,
    modified: bool,
    widget: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let mut value = None;
    let mut revert = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).weak());
        value = Some(widget(ui));
        if modified && icon_button(ui, Icon::Undo, revert_tooltip, false, true) {
            revert = true;
        }
    });
    (value.expect("property row widget always runs"), revert)
}

/// Outcome of one [`slider_numeric_row`] gesture (UI_SPEC §6.4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderNumericResponse {
    pub changed: bool,
    pub drag_started: bool,
    pub drag_stopped: bool,
    pub revert: bool,
}

/// The house-standard slider + numeric row (UI_SPEC §6.4): weak label
/// (112pt) → slider (flex remainder, ≥120pt at normal inspector widths,
/// shrinking when the panel is narrow) → numeric `DragValue` (72pt,
/// mono, unit suffix) → revert icon iff `modified` — the exact
/// [`property_row`] revert contract, so callers handle `revert` with
/// their existing `state.revert_property(key)` call. `speed`/`decimals`
/// tune the numeric entry only (the slider pointer drag is range-bound
/// either way); wide-range fields whose slider would be hostile keep
/// their bare `DragValue` rows in `ui.rs` and just gain unit suffixes.
// The parameter list mirrors the UI_SPEC §6.4 signature plus the
// numeric-entry tuning (`speed`/`decimals`).
#[allow(clippy::too_many_arguments)]
pub fn slider_numeric_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f32,
    decimals: usize,
    unit: &str,
    modified: bool,
    revert_tooltip: &str,
) -> SliderNumericResponse {
    let mut response = SliderNumericResponse::default();
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(112.0, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(RichText::new(label).weak());
            },
        );
        // Reserve the numeric field (72pt) and the revert icon (26pt +
        // spacing) so the slider gets the flex remainder, never ≥120pt
        // only at the expense of pushing the number off-panel.
        let reserve = 72.0 + if modified { 34.0 } else { 0.0 } + 8.0;
        let slider_width = (ui.available_width() - reserve).max(48.0);
        ui.allocate_ui_with_layout(
            vec2(slider_width, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let slider = ui.add(
                    egui::Slider::new(value, range.clone())
                        .show_value(false)
                        .fixed_decimals(decimals),
                );
                response.changed |= slider.changed();
                response.drag_started |= slider.drag_started();
                response.drag_stopped |= slider.drag_stopped();
            },
        );
        // `DragValue` has no `desired_width` in egui 0.37, so the 72pt
        // numeric column is its containing allocation instead.
        ui.allocate_ui_with_layout(
            vec2(72.0, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let numeric = ui.add(
                    egui::DragValue::new(value)
                        .range(range.clone())
                        .speed(speed)
                        .fixed_decimals(decimals)
                        .suffix(unit),
                );
                response.changed |= numeric.changed();
                response.drag_started |= numeric.drag_started();
                response.drag_stopped |= numeric.drag_stopped();
            },
        );
        if modified && icon_button(ui, Icon::Undo, revert_tooltip, false, true) {
            response.revert = true;
        }
    });
    response
}

pub fn property_filter(ui: &mut Ui, query: &mut String) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Filter").weak());
        search_field(ui, query, "Filter properties...");
    });
}

/// Original, font-independent icons drawn as simple shapes. Nothing here is copied from Godot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Move,
    Rotate,
    Scale,
    Sculpt,
    Undo,
    Redo,
    Play,
    Pause,
    Stop,
    Theme,
    AiPlug,
    Eye,
    EyeOff,
    Lock,
    Unlock,
    Cube,
    Camera,
    Light,
    Node,
    Folder,
    /// Outliner group glyph (ART_DIRECTION §4.2 structural glyphs: stacked
    /// squares, drawn rather than authored as SVG).
    Group,
    /// Trash-can stand-in for the `delete` SVG icon (fallback path only).
    Delete,
    /// Plus stand-in for the `plus` SVG icon (fallback path only).
    Plus,
    /// Three-dot stand-in for the `more` SVG icon (fallback path only).
    More,
    /// Pencil stand-in for the `rename` SVG icon (fallback path only).
    Rename,
    /// Prefab-instance badge (ART_DIRECTION §4.2 structural glyphs: a small
    /// stacked-squares badge, drawn rather than authored as SVG).
    PrefabBadge,
    /// Drag grip (ART_DIRECTION §4.2 structural glyphs: six dots, drawn
    /// rather than authored as SVG).
    DragGrip,
    /// Sort arrow (ART_DIRECTION §4.2 structural glyphs: a down arrow with
    /// a top bar, drawn rather than authored as SVG).
    SortArrow,
}

/// A 26×26 clickable icon with a glossy aqua ground and a tooltip.
/// Returns true when enabled and clicked.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, selected: bool, enabled: bool) -> bool {
    icon_button_inner(ui, icon, tooltip, selected, enabled, None)
}

/// [`icon_button`] with a small status dot painted at the top-right corner
/// (the app-bar AI/MCP indicator, UI_SPEC §3 item 6). The app bar now uses
/// the SVG variant; the painter form stays as the documented fallback API.
#[allow(dead_code)]
pub fn icon_button_with_status_dot(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    selected: bool,
    enabled: bool,
    dot: Option<Color32>,
) -> bool {
    icon_button_inner(ui, icon, tooltip, selected, enabled, dot)
}

/// The shared ground of a 26pt icon button: accent tint when selected,
/// raised fill on hover. Used by both the painter icons and the SVG icons
/// so the two paths can never drift visually.
fn paint_icon_button_ground(
    painter: &Painter,
    rect: Rect,
    hovered: bool,
    selected: bool,
    enabled: bool,
    ui: &Ui,
) {
    if selected {
        painter.rect_filled(
            rect.shrink(1.0),
            CornerRadius::same(CONTROL_RADIUS),
            Color32::from_rgba_unmultiplied(18, 158, 190, 90),
        );
    } else if hovered && enabled {
        painter.rect_filled(
            rect.shrink(1.0),
            CornerRadius::same(CONTROL_RADIUS),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
}

fn icon_button_inner(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    selected: bool,
    enabled: bool,
    status_dot: Option<Color32>,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let strong = if selected {
        ACCENT
    } else if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let painter = ui.painter_at(rect);
    paint_icon_button_ground(&painter, rect, response.hovered(), selected, enabled, ui);
    paint_icon_shape(&painter, rect, icon, strong);
    if let Some(dot) = status_dot {
        painter.circle_filled(Pos2::new(rect.max.x - 4.5, rect.min.y + 4.5), 3.0, dot);
    }

    let response = response.on_hover_text(tooltip);
    enabled && response.clicked()
}

/// Paints an icon shape centred in `rect`.
fn paint_icon_shape(painter: &Painter, rect: Rect, icon: Icon, strong: Color32) {
    let stroke = Stroke::new(1.4, strong);
    let center = rect.center();
    let point = |x: f32, y: f32| Pos2::new(center.x + x, center.y + y);
    let line = |a: Pos2, b: Pos2| Shape::line_segment([a, b], stroke);

    match icon {
        Icon::Move => {
            painter.add(line(point(-7.0, 0.0), point(7.0, 0.0)));
            painter.add(line(point(0.0, -7.0), point(0.0, 7.0)));
            painter.add(line(point(7.0, 0.0), point(4.0, -3.0)));
            painter.add(line(point(7.0, 0.0), point(4.0, 3.0)));
            painter.add(line(point(0.0, -7.0), point(-3.0, -4.0)));
            painter.add(line(point(0.0, -7.0), point(3.0, -4.0)));
        }
        Icon::Rotate => {
            painter.add(line(point(-6.0, 2.0), point(-4.0, -3.0)));
            painter.add(line(point(-4.0, -3.0), point(1.0, -5.0)));
            painter.add(line(point(1.0, -5.0), point(5.0, -1.0)));
            painter.add(line(point(5.0, -1.0), point(3.0, 5.0)));
            painter.add(line(point(5.0, -1.0), point(7.0, -2.0)));
            painter.add(line(point(5.0, -1.0), point(4.0, -4.0)));
        }
        Icon::Scale => {
            painter.add(line(point(-6.0, 6.0), point(6.0, -6.0)));
            painter.add(line(point(6.0, -6.0), point(2.0, -6.0)));
            painter.add(line(point(6.0, -6.0), point(6.0, -2.0)));
            painter.add(line(point(-6.0, 6.0), point(-2.0, 6.0)));
            painter.add(line(point(-6.0, 6.0), point(-6.0, 2.0)));
        }
        Icon::Sculpt => {
            // A brush over a rising mound: circle brush, filled tip, handle.
            painter.add(Shape::circle_stroke(point(-2.0, 2.0), 5.0, stroke));
            painter.add(Shape::circle_filled(point(-2.0, 2.0), 1.8, strong));
            painter.add(line(point(1.5, -1.5), point(6.5, -6.5)));
            painter.add(line(point(-7.0, 7.0), point(4.0, 7.0)));
            painter.add(line(point(-7.0, 7.0), point(-7.0, 4.5)));
        }
        Icon::Undo | Icon::Redo => {
            let direction = if icon == Icon::Undo { -1.0 } else { 1.0 };
            painter.add(line(
                point(direction * 5.0, -4.0),
                point(-direction * 4.0, -4.0),
            ));
            painter.add(line(
                point(-direction * 4.0, -4.0),
                point(-direction * 6.0, 0.0),
            ));
            painter.add(line(
                point(-direction * 6.0, 0.0),
                point(-direction * 4.0, 5.0),
            ));
            painter.add(line(
                point(direction * 5.0, -4.0),
                point(direction * 6.0, -1.0),
            ));
            painter.add(line(
                point(direction * 5.0, -4.0),
                point(direction * 2.0, -6.0),
            ));
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![point(-4.0, -6.0), point(-4.0, 6.0), point(6.0, 0.0)],
                strong,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            painter.add(Shape::rect_filled(
                egui::Rect::from_min_max(point(-5.0, -6.0), point(-2.0, 6.0)),
                0.0,
                strong,
            ));
            painter.add(Shape::rect_filled(
                egui::Rect::from_min_max(point(2.0, -6.0), point(5.0, 6.0)),
                0.0,
                strong,
            ));
        }
        Icon::Stop => {
            painter.add(Shape::rect_filled(
                egui::Rect::from_min_max(point(-5.0, -5.0), point(5.0, 5.0)),
                0.0,
                strong,
            ));
        }
        Icon::Theme => {
            painter.add(Shape::circle_stroke(center, 5.0, stroke));
            for (dx, dy) in [(-7.0, 0.0), (7.0, 0.0), (0.0, -7.0), (0.0, 7.0)] {
                painter.add(line(point(dx * 0.7, dy * 0.7), point(dx, dy)));
            }
        }
        Icon::Eye | Icon::EyeOff => {
            painter.add(Shape::circle_stroke(center, 6.0, stroke));
            painter.add(Shape::circle_filled(center, 2.0, strong));
            if icon == Icon::EyeOff {
                painter.add(line(point(-8.0, 8.0), point(8.0, -8.0)));
            }
        }
        Icon::Lock | Icon::Unlock => {
            painter.add(Shape::rect_stroke(
                egui::Rect::from_min_max(point(-5.0, -1.0), point(5.0, 7.0)),
                1.0,
                stroke,
                egui::StrokeKind::Inside,
            ));
            if icon == Icon::Lock {
                painter.add(line(point(-3.0, -1.0), point(-3.0, -5.0)));
                painter.add(line(point(-3.0, -5.0), point(3.0, -5.0)));
                painter.add(line(point(3.0, -5.0), point(3.0, -1.0)));
            } else {
                painter.add(line(point(-3.0, -1.0), point(-3.0, -4.0)));
                painter.add(line(point(-3.0, -4.0), point(2.0, -4.0)));
            }
        }
        Icon::Cube => {
            // Two-tone filled faces under the outline, in the Aero manner.
            let shade = |alpha: u8| {
                Color32::from_rgba_unmultiplied(strong.r(), strong.g(), strong.b(), alpha)
            };
            painter.add(Shape::convex_polygon(
                vec![
                    point(-6.0, -2.0),
                    point(0.0, -6.0),
                    point(0.0, 0.0),
                    point(-6.0, 4.0),
                ],
                shade(54),
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![
                    point(6.0, -2.0),
                    point(0.0, -6.0),
                    point(0.0, 0.0),
                    point(6.0, 4.0),
                ],
                shade(96),
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![
                    point(-6.0, 4.0),
                    point(0.0, 0.0),
                    point(6.0, 4.0),
                    point(0.0, 7.5),
                ],
                shade(150),
                Stroke::NONE,
            ));
            painter.add(line(point(-6.0, -2.0), point(0.0, -6.0)));
            painter.add(line(point(0.0, -6.0), point(6.0, -2.0)));
            painter.add(line(point(6.0, -2.0), point(6.0, 4.0)));
            painter.add(line(point(6.0, 4.0), point(0.0, 7.0)));
            painter.add(line(point(0.0, 7.0), point(-6.0, 4.0)));
            painter.add(line(point(-6.0, 4.0), point(-6.0, -2.0)));
            painter.add(line(point(0.0, -6.0), point(0.0, 7.0)));
        }
        Icon::Camera => {
            painter.add(Shape::circle_stroke(center, 6.0, stroke));
            painter.add(Shape::circle_filled(center, 2.0, strong));
        }
        Icon::Light => {
            painter.add(Shape::circle_stroke(center, 3.0, stroke));
            use std::f32::consts::PI;
            for angle in [0.0_f32, PI / 2.0, PI, 3.0 * PI / 2.0] {
                let (sin, cos) = angle.sin_cos();
                painter.add(line(
                    point(cos * 5.0, sin * 5.0),
                    point(cos * 8.0, sin * 8.0),
                ));
            }
        }
        Icon::Node => {
            painter.add(Shape::rect_stroke(
                egui::Rect::from_min_max(point(-5.0, -5.0), point(5.0, 5.0)),
                1.0,
                stroke,
                egui::StrokeKind::Inside,
            ));
        }
        Icon::Folder => {
            painter.add(Shape::rect_filled(
                Rect::from_min_max(point(-7.0, -5.0), point(7.0, 6.0)),
                1.5,
                Color32::from_rgba_unmultiplied(strong.r(), strong.g(), strong.b(), 70),
            ));
            painter.add(line(point(-7.0, -5.0), point(-1.0, -5.0)));
            painter.add(line(point(-1.0, -5.0), point(1.0, -2.0)));
            painter.add(line(point(1.0, -2.0), point(7.0, -2.0)));
            painter.add(line(point(7.0, -2.0), point(7.0, 6.0)));
            painter.add(line(point(7.0, 6.0), point(-7.0, 6.0)));
            painter.add(line(point(-7.0, 6.0), point(-7.0, -5.0)));
        }
        Icon::Group => {
            // Stacked squares: a back square offset up-left, a filled front
            // square down-right (ART_DIRECTION §4.2 structural group glyph).
            painter.add(Shape::rect_stroke(
                Rect::from_min_max(point(-7.0, -7.0), point(3.0, 3.0)),
                1.5,
                stroke,
                egui::StrokeKind::Inside,
            ));
            painter.add(Shape::rect_filled(
                Rect::from_min_max(point(-3.0, -3.0), point(7.0, 7.0)),
                1.5,
                Color32::from_rgba_unmultiplied(strong.r(), strong.g(), strong.b(), 110),
            ));
            painter.add(Shape::rect_stroke(
                Rect::from_min_max(point(-3.0, -3.0), point(7.0, 7.0)),
                1.5,
                stroke,
                egui::StrokeKind::Inside,
            ));
        }
        Icon::Delete => {
            // Trash can: handle, lid and body with two inner slots.
            painter.add(line(point(-2.0, -4.0), point(-2.0, -6.0)));
            painter.add(line(point(-2.0, -6.0), point(2.0, -6.0)));
            painter.add(line(point(2.0, -6.0), point(2.0, -4.0)));
            painter.add(line(point(-6.0, -4.0), point(6.0, -4.0)));
            painter.add(Shape::rect_stroke(
                Rect::from_min_max(point(-5.0, -3.0), point(5.0, 7.0)),
                1.5,
                stroke,
                egui::StrokeKind::Inside,
            ));
            painter.add(line(point(-2.0, 0.0), point(-2.0, 4.5)));
            painter.add(line(point(2.0, 0.0), point(2.0, 4.5)));
        }
        Icon::Plus => {
            painter.add(line(point(-6.0, 0.0), point(6.0, 0.0)));
            painter.add(line(point(0.0, -6.0), point(0.0, 6.0)));
        }
        Icon::More => {
            // Three horizontal dots (overflow affordance).
            for dx in [-5.0, 0.0, 5.0] {
                painter.add(Shape::circle_filled(point(dx, 0.0), 1.3, strong));
            }
        }
        Icon::Rename => {
            // Diagonal pencil: two shaft edges, tip and eraser-end strokes.
            painter.add(line(point(-6.0, 4.0), point(3.0, -5.0)));
            painter.add(line(point(-3.9, 6.1), point(5.1, -2.9)));
            painter.add(line(point(-6.0, 4.0), point(-3.9, 6.1)));
            painter.add(line(point(3.0, -5.0), point(5.1, -2.9)));
        }
        Icon::PrefabBadge => {
            // Instance badge: a faint back square, a front square and a
            // centre dot marking "this is an instance" (structural glyph).
            painter.add(Shape::rect_filled(
                Rect::from_min_max(point(-6.0, -6.0), point(2.0, 2.0)),
                1.5,
                Color32::from_rgba_unmultiplied(strong.r(), strong.g(), strong.b(), 60),
            ));
            painter.add(Shape::rect_stroke(
                Rect::from_min_max(point(-6.0, -6.0), point(2.0, 2.0)),
                1.5,
                stroke,
                egui::StrokeKind::Inside,
            ));
            painter.add(Shape::rect_stroke(
                Rect::from_min_max(point(-2.0, -2.0), point(6.0, 6.0)),
                1.5,
                stroke,
                egui::StrokeKind::Inside,
            ));
            painter.add(Shape::circle_filled(point(2.0, 2.0), 1.2, strong));
        }
        Icon::DragGrip => {
            // Six dots in two columns of three (structural glyph).
            for dx in [-2.2, 2.2] {
                for dy in [-4.5, 0.0, 4.5] {
                    painter.add(Shape::circle_filled(point(dx, dy), 1.1, strong));
                }
            }
        }
        Icon::SortArrow => {
            // Down arrow under a top bar (structural glyph).
            painter.add(line(point(-3.5, -6.0), point(3.5, -6.0)));
            painter.add(line(point(0.0, -6.0), point(0.0, 5.0)));
            painter.add(line(point(-3.5, 2.0), point(0.0, 5.5)));
            painter.add(line(point(3.5, 2.0), point(0.0, 5.5)));
        }
        Icon::AiPlug => {
            // A two-prong plug: prongs, body and a short cord stub.
            painter.add(line(point(-3.0, -7.0), point(-3.0, -3.0)));
            painter.add(line(point(3.0, -7.0), point(3.0, -3.0)));
            painter.add(Shape::rect_stroke(
                Rect::from_min_max(point(-5.0, -3.0), point(5.0, 3.0)),
                1.5,
                stroke,
                egui::StrokeKind::Inside,
            ));
            painter.add(line(point(0.0, 3.0), point(0.0, 6.0)));
            painter.add(line(point(0.0, 6.0), point(4.0, 6.0)));
        }
    }
}

/// Paints a small, non-interactive painter icon used by list rows. The SVG
/// rows now use `draw_svg_icon`; this stays as the painter-fallback row API.
#[allow(dead_code)]
pub fn draw_icon(ui: &mut Ui, icon: Icon, color: Color32) {
    let (rect, _response) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    paint_icon_shape(&ui.painter_at(rect), rect, icon, color);
}

// ---------------------------------------------------------------------------
// SVG icon pipeline (ART_DIRECTION 4.3 path B).
//
// Source of truth: `assets/icons/<stable-id>.svg` (24x24 viewBox, white
// alpha-mask art). `build.rs` rasterises each SVG at the ladder sizes below
// into `$OUT_DIR/icons/` and generates the byte table included here.
// Textures upload lazily on first use (per icon, per raster size) and are
// cached in `ICON_REGISTRY` for the life of the process; the masks are
// colourless, so no cache invalidation is needed on theme change. Tinting
// is per-state via `egui::Image::tint` (verified present on egui 0.37.0,
// ART_DIRECTION Appendix B) — no colour-keyed fallback cache is required.
//
// The hand-painter `Icon` glyphs above remain the fallback for icons whose
// texture cannot be produced; the full §4.2 set is authored, and icon+text
// buttons additionally fall back to their text label.
// ---------------------------------------------------------------------------

include!(concat!(env!("OUT_DIR"), "/icons_generated.rs"));

/// Raster ladder in pixels (tokens.json `icons.renderLadderPx`; build.rs
/// renders exactly these sizes).
pub const ICON_LADDER_PX: [u32; 3] = [24, 48, 96];

/// The PNG bytes for `id` at raster size `px`, or `None` when the ID is
/// unknown or `px` is not on the ladder. Pure table lookup (no decoding).
pub fn icon_bytes(id: &str, raster_px: u32) -> Option<&'static [u8]> {
    let index = ICON_LADDER_PX.iter().position(|&px| px == raster_px)?;
    GENERATED_ICONS
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, ladder)| ladder[index])
}

/// Every stable icon ID in the generated table (build.rs sorts them, so
/// this is deterministic and matches the `assets/icons/` file stems).
/// Exercised by the registry tests; the palette slice consumes it later.
#[allow(dead_code)]
pub fn icon_ids() -> impl Iterator<Item = &'static str> {
    GENERATED_ICONS.iter().map(|(id, _)| *id)
}

/// Whether `id` names a generated icon.
#[allow(dead_code)]
pub fn known_icon_id(id: &str) -> bool {
    GENERATED_ICONS.iter().any(|(known, _)| *known == id)
}

/// Picks the raster size for a request of `requested_pt` points at the
/// given `pixels_per_point`: the smallest ladder size covering
/// `requested_pt * pixels_per_point` device pixels, clamped to the largest
/// rung. Pure arithmetic so the ladder choice is unit-testable without a
/// `Context`.
///
/// Ladder in practice (20pt button glyph): 24px at 100% scale, 48px at any
/// scale up to 200% (requested <= 24pt needs 48px at ppp <= 2), 96px above
/// that. A 16pt row glyph likewise lands on 48px at 200%.
pub fn icon_raster_size(requested_pt: f32, pixels_per_point: f32) -> u32 {
    let needed = (requested_pt.max(0.0) * pixels_per_point.max(0.01)).ceil() as u32;
    ICON_LADDER_PX
        .iter()
        .copied()
        .find(|&px| px >= needed)
        .unwrap_or(*ICON_LADDER_PX.last().expect("ladder is non-empty"))
}

/// Lazy egui texture cache for SVG icons: one decoded+uploaded texture per
/// (icon ID, raster size), created on first use and kept thereafter.
pub struct IconRegistry {
    textures: Mutex<HashMap<(&'static str, u32), egui::TextureHandle>>,
}

impl IconRegistry {
    pub fn new() -> Self {
        Self {
            textures: Mutex::new(HashMap::new()),
        }
    }

    /// Returns the cached texture for `id` at `raster_px`, decoding and
    /// uploading it on first use. `None` for an unknown ID/size or a PNG
    /// that fails to decode (callers fall back to the painter glyphs).
    pub fn texture(
        &self,
        ctx: &Context,
        id: &'static str,
        raster_px: u32,
    ) -> Option<egui::TextureHandle> {
        if let Some(handle) = self
            .textures
            .lock()
            .expect("icon registry lock poisoned")
            .get(&(id, raster_px))
        {
            return Some(handle.clone());
        }
        let bytes = icon_bytes(id, raster_px)?;
        let decoded = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?;
        let rgba = decoded.as_rgba8()?;
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [decoded.width() as usize, decoded.height() as usize],
            rgba.as_raw(),
        );
        let handle = ctx.load_texture(
            format!("icon/{id}@{raster_px}"),
            color,
            egui::TextureOptions::default(),
        );
        self.textures
            .lock()
            .expect("icon registry lock poisoned")
            .insert((id, raster_px), handle.clone());
        Some(handle)
    }

    /// Number of textures uploaded so far (tests/diagnostics).
    #[allow(dead_code)]
    pub fn cached_len(&self) -> usize {
        self.textures
            .lock()
            .expect("icon registry lock poisoned")
            .len()
    }
}

impl Default for IconRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// The process-wide icon texture cache.
pub static ICON_REGISTRY: LazyLock<IconRegistry> = LazyLock::new(IconRegistry::new);

/// An `egui::Image` for the SVG icon `id` at `size_pt` points, tinted with
/// `tint`. Chooses the raster size via [`icon_raster_size`] using the
/// context's current `pixels_per_point`, uploading lazily through
/// [`ICON_REGISTRY`]. Returns `None` when the icon is unknown (or fails to
/// decode); callers keep their painter-glyph fallback for that case.
pub fn icon_image(
    ctx: &Context,
    id: &'static str,
    size_pt: f32,
    tint: Color32,
) -> Option<egui::Image<'static>> {
    let raster_px = icon_raster_size(size_pt, ctx.pixels_per_point());
    let handle = ICON_REGISTRY.texture(ctx, id, raster_px)?;
    Some(egui::Image::new((handle.id(), vec2(size_pt, size_pt))).tint(tint))
}

/// The painter glyph that stands in for an SVG icon when its texture is
/// unavailable. `None` for icons with no painter equivalent (they paint
/// nothing in the fallback path rather than a wrong glyph).
fn fallback_icon(id: &str) -> Option<Icon> {
    Some(match id {
        "tool-move" => Icon::Move,
        "tool-rotate" => Icon::Rotate,
        "tool-scale" => Icon::Scale,
        "tool-sculpt" => Icon::Sculpt,
        "camera-focus" => Icon::Camera,
        "undo" => Icon::Undo,
        "redo" => Icon::Redo,
        "transport-play" => Icon::Play,
        "transport-pause" => Icon::Pause,
        "transport-stop" => Icon::Stop,
        "sky-sun" | "settings-display" => Icon::Theme,
        "ai-plug" => Icon::AiPlug,
        "entity-cube" => Icon::Cube,
        "entity-camera" => Icon::Camera,
        "entity-light" => Icon::Light,
        "entity-empty" => Icon::Node,
        // Structural group glyph (ART_DIRECTION §4.2): painter-only, no SVG.
        "entity-group" => Icon::Group,
        "eye" => Icon::Eye,
        "eye-off" => Icon::EyeOff,
        "lock" => Icon::Lock,
        "unlock" => Icon::Unlock,
        "folder" | "folder-open" | "file-open" => Icon::Folder,
        "prefab-box" => Icon::Cube,
        "asset-rescan" => Icon::Redo,
        "delete" => Icon::Delete,
        "plus" => Icon::Plus,
        "more" => Icon::More,
        "rename" => Icon::Rename,
        // Stacked squares read as "another copy" for the duplicate glyph.
        "duplicate" => Icon::Group,
        // Structural glyphs (ART_DIRECTION §4.2): painter-only, no SVG of
        // their own (`prefab-instance` also has an authored SVG; the badge
        // painter is its broken-texture stand-in).
        "prefab-instance" => Icon::PrefabBadge,
        "drag-grip" => Icon::DragGrip,
        "sort-arrow" => Icon::SortArrow,
        _ => return None,
    })
}

/// Draws the SVG icon `id` at `size_pt` points (non-interactive), tinted
/// `color`. Falls back to the painter glyph when the texture is
/// unavailable. Returns the response so callers can attach tooltips.
pub fn draw_svg_icon(
    ui: &mut Ui,
    id: &'static str,
    size_pt: f32,
    color: Color32,
) -> egui::Response {
    if let Some(image) = icon_image(ui.ctx(), id, size_pt, color) {
        return ui.add(image);
    }
    let (rect, response) = ui.allocate_exact_size(vec2(size_pt, size_pt), Sense::hover());
    if let Some(fallback) = fallback_icon(id) {
        paint_icon_shape(&ui.painter_at(rect), rect, fallback, color);
    }
    response
}

/// Paints the SVG icon `id` centred inside an already-allocated `rect`
/// (outliner rows allocate their chevron/icon/mini-button rects themselves
/// so hover state can decide what paints). Falls back to the painter glyph
/// for the same ID when the texture is unavailable.
pub fn draw_svg_icon_at(ui: &mut Ui, rect: Rect, id: &'static str, color: Color32) {
    let glyph = rect.width().min(rect.height());
    if let Some(image) = icon_image(ui.ctx(), id, glyph, color) {
        let glyph_rect = Rect::from_center_size(rect.center(), vec2(glyph, glyph));
        ui.put(glyph_rect, image);
    } else if let Some(fallback) = fallback_icon(id) {
        paint_icon_shape(&ui.painter_at(rect), rect, fallback, color);
    }
}

/// The 26pt glyph size inside an icon button (ART_DIRECTION 4.1: 26pt box,
/// 20pt glyph).
const ICON_BUTTON_GLYPH_PT: f32 = 20.0;

/// A 26x26 clickable SVG icon button with the same ground, tooltip and
/// enabled semantics as [`icon_button`]: selected = accent-tinted ground,
/// hover = raised ground, disabled = weak tint and no click. Falls back to
/// the painter glyph for the same ID when the texture is unavailable, so a
/// broken raster can never make a command unreachable.
pub fn svg_icon_button(
    ui: &mut Ui,
    id: &'static str,
    tooltip: &str,
    selected: bool,
    enabled: bool,
) -> bool {
    svg_icon_button_inner(ui, id, tooltip, selected, enabled, None)
}

/// [`svg_icon_button`] with a status dot painted at the top-right corner
/// (the app-bar AI/MCP indicator, UI_SPEC §3 item 6).
pub fn svg_icon_button_with_status_dot(
    ui: &mut Ui,
    id: &'static str,
    tooltip: &str,
    selected: bool,
    enabled: bool,
    dot: Option<Color32>,
) -> bool {
    svg_icon_button_inner(ui, id, tooltip, selected, enabled, dot)
}

fn svg_icon_button_inner(
    ui: &mut Ui,
    id: &'static str,
    tooltip: &str,
    selected: bool,
    enabled: bool,
    status_dot: Option<Color32>,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let strong = if selected {
        ACCENT
    } else if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let painter = ui.painter_at(rect);
    paint_icon_button_ground(&painter, rect, response.hovered(), selected, enabled, ui);
    if let Some(image) = icon_image(ui.ctx(), id, ICON_BUTTON_GLYPH_PT, strong) {
        let glyph_rect = Rect::from_center_size(
            rect.center(),
            vec2(ICON_BUTTON_GLYPH_PT, ICON_BUTTON_GLYPH_PT),
        );
        ui.put(glyph_rect, image);
    } else if let Some(fallback) = fallback_icon(id) {
        paint_icon_shape(&painter, rect, fallback, strong);
    }
    if let Some(dot) = status_dot {
        painter.circle_filled(Pos2::new(rect.max.x - 4.5, rect.min.y + 4.5), 3.0, dot);
    }
    let response = response.on_hover_text(tooltip);
    enabled && response.clicked()
}

/// The editor's one primary action ([`primary_button`]) with a leading SVG
/// icon (the Beginner-mode Play button: icon + label, UI_SPEC §3 item 7).
/// Falls back to the text-only primary button when the icon texture is
/// unavailable; enabled semantics and fills match `primary_button` exactly.
pub fn primary_icon_button(ui: &mut Ui, id: &'static str, label: &str, enabled: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let (fill, text_color) = if enabled {
        (ACCENT, Color32::WHITE)
    } else if dark {
        (DARK_DISABLED_FILL, DARK_DISABLED_TEXT)
    } else {
        (LIGHT_DISABLED_FILL, LIGHT_DISABLED_TEXT)
    };
    let Some(image) = icon_image(ui.ctx(), id, 16.0, text_color) else {
        return primary_button(ui, label, enabled);
    };
    ui.add_enabled(
        enabled,
        Button::image_and_text(image, RichText::new(label).strong().color(text_color))
            .fill(fill)
            .min_size(vec2(72.0, 28.0)),
    )
    .clicked()
}

/// A normal (non-primary) button with a leading SVG icon and its text
/// label kept intact — menus and row actions (icon + label, never icon-only
/// mystery meat). Falls back to the text-only button when the icon texture
/// is unavailable, so the label always carries the action. An empty
/// `tooltip` attaches no hover text.
pub fn svg_icon_text_button(
    ui: &mut Ui,
    id: &'static str,
    label: &str,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let tint = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let Some(image) = icon_image(ui.ctx(), id, 16.0, tint) else {
        return ui.add_enabled(enabled, Button::new(label)).clicked();
    };
    let response = ui.add_enabled(enabled, Button::image_and_text(image, label));
    let response = if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    };
    response.clicked()
}

/// [`toolbar_button`] with a leading SVG icon (same min size, selected
/// ground and tooltip semantics). Falls back to the text-only toolbar
/// button when the icon texture is unavailable.
pub fn toolbar_icon_button(
    ui: &mut Ui,
    id: &'static str,
    label: &str,
    selected: bool,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let tint = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let Some(image) = icon_image(ui.ctx(), id, 16.0, tint) else {
        return toolbar_button(ui, label, selected, enabled, tooltip);
    };
    ui.add_enabled(
        enabled,
        Button::image_and_text(image, RichText::new(label).size(FONT_BUTTON_SMALL))
            .min_size(vec2(44.0, 24.0))
            .selected(selected),
    )
    .on_hover_text(tooltip)
    .clicked()
}

/// Gallery thumbnail bounds (UI_SPEC §9: 160×90 cards for the 16:9 proof
/// renders). The pure cache below decides eviction; uploading decoded
/// thumbnails as egui textures stays on the caller side.
pub const THUMBNAIL_MAX_WIDTH: u32 = 160;
pub const THUMBNAIL_MAX_HEIGHT: u32 = 90;
/// Default thumbnail-cache entry bound (the pre-existing gallery bound).
pub const THUMBNAIL_CACHE_MAX_ENTRIES: usize = 64;
/// Default decoded-thumbnail byte bound: a full cache of 160×90 RGBA8.
pub const THUMBNAIL_CACHE_MAX_BYTES: usize =
    THUMBNAIL_CACHE_MAX_ENTRIES * THUMBNAIL_MAX_WIDTH as usize * THUMBNAIL_MAX_HEIGHT as usize * 4;

/// The downscaled size for a `source_width`×`source_height` image inside a
/// `max_width`×`max_height` box: aspect preserved, never upscaled, at least
/// 1×1 for a non-empty source and box. Any zero input yields `(0, 0)` so a
/// caller can skip decoding instead of uploading an empty texture.
pub fn thumbnail_dimensions(
    source_width: u32,
    source_height: u32,
    max_width: u32,
    max_height: u32,
) -> (u32, u32) {
    if source_width == 0 || source_height == 0 || max_width == 0 || max_height == 0 {
        return (0, 0);
    }
    let scale = (max_width as f32 / source_width as f32)
        .min(max_height as f32 / source_height as f32)
        .min(1.0);
    let width = ((source_width as f32 * scale).round() as u32)
        .clamp(1, max_width)
        .min(source_width);
    let height = ((source_height as f32 * scale).round() as u32)
        .clamp(1, max_height)
        .min(source_height);
    (width, height)
}

/// Pure LRU bookkeeping for decoded gallery thumbnails: entry count plus
/// decoded byte size, least-recently-used first. It stores no pixels and no
/// egui textures — [`ThumbnailCache::insert`] returns the evicted keys so
/// the caller can drop the matching texture handles. Re-inserting a key
/// replaces its size and makes it most-recently-used; `touch` promotes a
/// hit the same way. An entry larger than the whole byte budget evicts
/// itself (and everything older first).
#[derive(Clone, Debug)]
pub struct ThumbnailCache {
    max_entries: usize,
    max_bytes: usize,
    order: VecDeque<PathBuf>,
    sizes: HashMap<PathBuf, usize>,
    total_bytes: usize,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        Self::new(THUMBNAIL_CACHE_MAX_ENTRIES, THUMBNAIL_CACHE_MAX_BYTES)
    }
}

impl ThumbnailCache {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries,
            max_bytes,
            order: VecDeque::new(),
            sizes: HashMap::new(),
            total_bytes: 0,
        }
    }

    // Diagnostics/tests: the bounds themselves are private by design.
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    #[allow(dead_code)]
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn contains(&self, key: &Path) -> bool {
        self.sizes.contains_key(key)
    }

    /// Records `key` as most-recently-used with `bytes` decoded bytes and
    /// evicts least-recently-used entries until both bounds hold. Returns
    /// the evicted keys in eviction order (oldest first).
    pub fn insert(&mut self, key: PathBuf, bytes: usize) -> Vec<PathBuf> {
        if let Some(old) = self.sizes.insert(key.clone(), bytes) {
            self.total_bytes -= old;
            if let Some(position) = self.order.iter().position(|entry| entry == &key) {
                self.order.remove(position);
            }
        }
        self.total_bytes += bytes;
        self.order.push_back(key);
        let mut evicted = Vec::new();
        while !self.order.is_empty()
            && (self.order.len() > self.max_entries || self.total_bytes > self.max_bytes)
        {
            let Some(victim) = self.order.pop_front() else {
                break;
            };
            if let Some(size) = self.sizes.remove(&victim) {
                self.total_bytes -= size;
            }
            evicted.push(victim);
        }
        evicted
    }

    /// Marks `key` most-recently-used. Returns false when it is not cached.
    pub fn touch(&mut self, key: &Path) -> bool {
        let Some(position) = self.order.iter().position(|entry| entry == key) else {
            return false;
        };
        if let Some(entry) = self.order.remove(position) {
            self.order.push_back(entry);
        }
        true
    }

    /// Drops `key`, keeping the byte accounting honest. Returns false when
    /// it was not cached.
    pub fn remove(&mut self, key: &Path) -> bool {
        let Some(size) = self.sizes.remove(key) else {
            return false;
        };
        self.total_bytes -= size;
        if let Some(position) = self.order.iter().position(|entry| entry == key) {
            self.order.remove(position);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_colors_are_distinct() {
        assert_ne!(ACCENT, WARNING);
        assert_ne!(WARNING, ERROR);
        assert_ne!(ERROR, SUCCESS);
    }

    #[test]
    fn type_role_sizes_match_tokens_json() {
        assert_eq!(FONT_CAPTION, 11.0);
        assert_eq!(FONT_SMALL, 12.0);
        assert_eq!(FONT_BODY, 14.0);
        assert_eq!(FONT_BUTTON, 14.0);
        assert_eq!(FONT_SECTION, 13.0);
        assert_eq!(FONT_PANEL_TITLE, 15.0);
        assert_eq!(FONT_DIALOG_TITLE, 19.0);
        assert_eq!(FONT_WORDMARK, 16.0);
        assert_eq!(FONT_APP_TITLE, 16.0);
    }

    #[test]
    fn font_definitions_register_fira_faces_with_builtin_fallback() {
        let definitions = font_definitions();
        for name in [
            "FiraSans-Regular",
            FIRA_BOLD_FAMILY,
            FIRA_ITALIC_FAMILY,
            FIRA_BOLD_ITALIC_FAMILY,
            "FiraMono-Regular",
            FIRA_MONO_BOLD_FAMILY,
        ] {
            let data = definitions
                .font_data
                .get(name)
                .unwrap_or_else(|| panic!("{name} missing from font_data"));
            assert!(!data.bytes().is_empty(), "{name} has no bytes");
        }

        let proportional = &definitions.families[&FontFamily::Proportional];
        assert_eq!(
            proportional.first().map(String::as_str),
            Some("FiraSans-Regular")
        );
        // egui built-ins stay appended as fallback (default_fonts feature).
        assert!(proportional.iter().any(|name| name == "Ubuntu-Light"));

        let monospace = &definitions.families[&FontFamily::Monospace];
        assert_eq!(
            monospace.first().map(String::as_str),
            Some("FiraMono-Regular")
        );
        assert!(monospace.len() > 1);

        for (family, primary) in [
            (FIRA_BOLD_FAMILY, FIRA_BOLD_FAMILY),
            (FIRA_ITALIC_FAMILY, FIRA_ITALIC_FAMILY),
            (FIRA_BOLD_ITALIC_FAMILY, FIRA_BOLD_ITALIC_FAMILY),
            (FIRA_MONO_BOLD_FAMILY, FIRA_MONO_BOLD_FAMILY),
        ] {
            let chain = &definitions.families[&FontFamily::Name(family.into())];
            assert_eq!(chain.first().map(String::as_str), Some(primary));
            assert!(chain.len() > 1, "{family} chain has no fallback");
        }

        assert_eq!(
            fira_bold(FONT_PANEL_TITLE),
            FontId::new(FONT_PANEL_TITLE, FontFamily::Name(FIRA_BOLD_FAMILY.into()))
        );
        assert_eq!(fira_monospace(FONT_BODY), FontId::monospace(FONT_BODY));
    }

    #[test]
    fn glass_and_selection_tokens_match_tokens_json() {
        assert_eq!(ACCENT_TEXT_ON_DARK, Color32::from_rgb(87, 200, 232));
        assert_eq!(WINDOW_FILL_ALPHA_DARK, 242);
        assert_eq!(WINDOW_FILL_ALPHA_LIGHT, 245);
        assert_eq!(SELECTION_ALPHA, 120);
        assert_eq!(SELECTION_ALPHA_REDUCED, 70);
        assert_eq!(SETTINGS_DEFAULT_SIZE, [880.0, 600.0]);
        assert_eq!(SETTINGS_MIN_SIZE, [640.0, 420.0]);
    }

    /// The registered icon set: the full ART_DIRECTION §4.2 authored SVG
    /// set (120 IDs, every group). Keep it in sync with `assets/icons/`
    /// (build.rs fails the build on a malformed SVG, and this test fails
    /// on a missing one). The four structural glyphs are deliberately
    /// absent: group (`entity-group`), prefab-instance badge, drag-grip
    /// and sort-arrow are painter-drawn (see `fallback_icon` and the
    /// `Icon` enum), so the generated table must not contain
    /// `entity-group`, `drag-grip` or `sort-arrow` (the `prefab-instance`
    /// SVG in the file-ops group is a different, authored glyph).
    const REGISTERED_ICON_IDS: [&str; 120] = [
        "ai-activity",
        "ai-link",
        "ai-plug",
        "ai-power",
        "ai-server",
        "ai-trust",
        "ai-unlink",
        "asset-rescan",
        "camera-add-shot",
        "camera-bookmark",
        "camera-film",
        "camera-first-person",
        "camera-fixed",
        "camera-fly",
        "camera-focus",
        "camera-orbit",
        "camera-pan",
        "camera-view",
        "chevron-down",
        "chevron-right",
        "close",
        "delete",
        "duplicate",
        "entity-audio",
        "entity-camera",
        "entity-cube",
        "entity-cylinder",
        "entity-empty",
        "entity-light",
        "entity-particles",
        "entity-physics",
        "entity-plane",
        "entity-script",
        "entity-sphere",
        "entity-terrain",
        "eye",
        "eye-off",
        "file-close",
        "file-export",
        "file-import",
        "file-new",
        "file-open",
        "file-save",
        "file-save-as",
        "filter",
        "fog-haze",
        "folder",
        "folder-open",
        "lock",
        "material-emissive",
        "material-layers",
        "material-metal",
        "material-normal",
        "material-plaster",
        "material-roughness",
        "material-shingle",
        "material-splat",
        "material-stone",
        "material-timber",
        "more",
        "plus",
        "prefab-box",
        "prefab-instance",
        "redo",
        "rename",
        "render-cancel",
        "render-gallery",
        "render-open-external",
        "render-progress",
        "render-quality",
        "render-queue",
        "render-reveal",
        "render-snapshot",
        "render-still",
        "render-timer",
        "scatter-dots",
        "search",
        "settings-display",
        "settings-gear",
        "settings-input",
        "settings-layout",
        "settings-reset-layout",
        "sky-cloud",
        "sky-moon",
        "sky-stars",
        "sky-sun",
        "terrain-island",
        "terrain-mountain",
        "terrain-seed",
        "terrain-slope",
        "tool-box-select",
        "tool-brush-flatten",
        "tool-brush-lower",
        "tool-brush-raise",
        "tool-brush-smooth",
        "tool-brush-terrace",
        "tool-erode",
        "tool-move",
        "tool-rotate",
        "tool-scale",
        "tool-sculpt",
        "tool-select",
        "transport-fast-forward",
        "transport-loop",
        "transport-pause",
        "transport-play",
        "transport-record",
        "transport-restart",
        "transport-slow-motion",
        "transport-step-back",
        "transport-step-forward",
        "transport-stop",
        "undo",
        "unlock",
        "vegetation-grass",
        "vegetation-pine",
        "vegetation-tree",
        "water-drop",
        "water-level",
        "water-wave",
    ];

    #[test]
    fn icon_registry_knows_the_registered_set() {
        assert_eq!(icon_ids().count(), REGISTERED_ICON_IDS.len());
        for id in REGISTERED_ICON_IDS {
            assert!(known_icon_id(id), "{id} missing from the generated table");
            for px in ICON_LADDER_PX {
                let bytes =
                    icon_bytes(id, px).unwrap_or_else(|| panic!("{id} has no {px}px raster"));
                // Every ladder entry is a real PNG produced by build.rs.
                assert!(
                    bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
                    "{id}@{px}px is not a PNG"
                );
                assert!(bytes.len() > 64, "{id}@{px}px PNG is suspiciously small");
            }
            assert!(icon_bytes(id, 123).is_none(), "{id}@123px must not resolve");
        }
        assert!(!known_icon_id("no-such-icon"));
        assert!(icon_bytes("no-such-icon", 48).is_none());
        // The group glyph is painter-drawn (structural, ART_DIRECTION §4.2),
        // so it resolves through the fallback path, never the SVG table.
        assert!(!known_icon_id("entity-group"));
        assert!(!known_icon_id("drag-grip"));
        assert!(!known_icon_id("sort-arrow"));
    }

    #[test]
    fn icon_ladder_selects_smallest_raster_covering_the_request() {
        // 20pt button glyph: 24px at 100%, 48px up to 200% (and exactly at
        // 240%), 96px beyond.
        assert_eq!(icon_raster_size(20.0, 1.0), 24);
        assert_eq!(icon_raster_size(20.0, 1.2), 24);
        assert_eq!(icon_raster_size(20.0, 1.25), 48);
        assert_eq!(icon_raster_size(20.0, 2.0), 48);
        assert_eq!(icon_raster_size(20.0, 2.4), 48);
        assert_eq!(icon_raster_size(20.0, 2.5), 96);
        assert_eq!(icon_raster_size(20.0, 3.0), 96);
        // 16pt row glyph at 200% needs 32px -> 48px rung.
        assert_eq!(icon_raster_size(16.0, 2.0), 48);
        // Requests past the top rung clamp to it instead of failing.
        assert_eq!(icon_raster_size(24.0, 4.0), 96);
        assert_eq!(icon_raster_size(24.0, 5.0), 96);
        assert_eq!(icon_raster_size(0.0, 1.0), 24);
    }

    #[test]
    fn icon_registry_uploads_lazily_once_per_id_and_size() {
        // A bare Context is CPU-only egui state: load_texture registers the
        // texture in memory; nothing reaches a GPU until a frame is painted
        // through a renderer, which tests never do.
        let ctx = Context::default();
        let registry = IconRegistry::new();
        assert_eq!(registry.cached_len(), 0);

        let first = registry
            .texture(&ctx, "undo", 48)
            .expect("undo@48 rasterises from the generated table");
        let again = registry
            .texture(&ctx, "undo", 48)
            .expect("undo@48 stays cached");
        assert_eq!(first.id(), again.id(), "second use must reuse the texture");
        assert_eq!(registry.cached_len(), 1);

        let other_size = registry
            .texture(&ctx, "undo", 24)
            .expect("undo@24 rasterises from the generated table");
        assert_ne!(first.id(), other_size.id());
        assert_eq!(registry.cached_len(), 2);

        assert!(registry.texture(&ctx, "no-such-icon", 48).is_none());
        assert_eq!(registry.cached_len(), 2, "unknown IDs must not be cached");
    }

    #[test]
    fn painter_fallback_covers_the_migrated_buttons() {
        // Every migrated icon-only button (and the structural glyphs)
        // keeps a painter stand-in so a failed texture can never make a
        // command unreachable. Icon+text buttons (menus, asset actions)
        // fall back to their text label instead; their mappings here are
        // the documented stand-ins for any icon-only reuse.
        for (id, fallback) in [
            ("tool-move", Icon::Move),
            ("tool-rotate", Icon::Rotate),
            ("tool-scale", Icon::Scale),
            ("tool-sculpt", Icon::Sculpt),
            ("camera-focus", Icon::Camera),
            ("undo", Icon::Undo),
            ("redo", Icon::Redo),
            ("transport-play", Icon::Play),
            ("transport-pause", Icon::Pause),
            ("transport-stop", Icon::Stop),
            ("sky-sun", Icon::Theme),
            ("settings-display", Icon::Theme),
            ("ai-plug", Icon::AiPlug),
            ("entity-cube", Icon::Cube),
            ("entity-camera", Icon::Camera),
            ("entity-light", Icon::Light),
            ("entity-empty", Icon::Node),
            ("entity-group", Icon::Group),
            ("eye", Icon::Eye),
            ("eye-off", Icon::EyeOff),
            ("lock", Icon::Lock),
            ("unlock", Icon::Unlock),
            ("folder", Icon::Folder),
            ("folder-open", Icon::Folder),
            ("file-open", Icon::Folder),
            ("prefab-box", Icon::Cube),
            ("asset-rescan", Icon::Redo),
            ("delete", Icon::Delete),
            ("plus", Icon::Plus),
            ("more", Icon::More),
            ("rename", Icon::Rename),
            ("duplicate", Icon::Group),
            ("prefab-instance", Icon::PrefabBadge),
            ("drag-grip", Icon::DragGrip),
            ("sort-arrow", Icon::SortArrow),
        ] {
            assert_eq!(fallback_icon(id), Some(fallback), "{id} fallback");
        }
        // Pilot icons without a painter equivalent (authored for later
        // slices) correctly have none.
        assert_eq!(fallback_icon("tool-select"), None);
        assert_eq!(fallback_icon("sky-moon"), None);
        assert_eq!(fallback_icon("settings-layout"), None);
    }

    #[test]
    fn thumbnail_dimensions_downscale_inside_the_box_without_upscaling() {
        assert_eq!(thumbnail_dimensions(1920, 1080, 160, 90), (160, 90));
        assert_eq!(thumbnail_dimensions(640, 360, 160, 90), (160, 90));
        assert_eq!(thumbnail_dimensions(100, 100, 160, 90), (90, 90));
        assert_eq!(thumbnail_dimensions(80, 45, 160, 90), (80, 45));
        assert_eq!(thumbnail_dimensions(1, 1, 160, 90), (1, 1));
        assert_eq!(thumbnail_dimensions(0, 45, 160, 90), (0, 0));
        assert_eq!(thumbnail_dimensions(80, 0, 160, 90), (0, 0));
        assert_eq!(thumbnail_dimensions(80, 45, 0, 90), (0, 0));
    }

    #[test]
    fn thumbnail_cache_evicts_least_recently_used_by_count() {
        let mut cache = ThumbnailCache::new(2, usize::MAX);
        let a = PathBuf::from("a.png");
        let b = PathBuf::from("b.png");
        let c = PathBuf::from("c.png");
        assert!(cache.insert(a.clone(), 10).is_empty());
        assert!(cache.insert(b.clone(), 10).is_empty());
        assert!(cache.touch(&a), "a is cached and promotes to newest");
        assert_eq!(cache.insert(c.clone(), 10), vec![b.clone()]);
        assert!(cache.contains(&a) && cache.contains(&c) && !cache.contains(&b));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.total_bytes(), 20);
    }

    #[test]
    fn thumbnail_cache_evicts_by_bytes_and_rejects_oversized_entries() {
        let mut cache = ThumbnailCache::new(10, 100);
        let a = PathBuf::from("a.png");
        let b = PathBuf::from("b.png");
        let big = PathBuf::from("big.png");
        assert!(cache.insert(a.clone(), 60).is_empty());
        assert_eq!(cache.insert(b.clone(), 60), vec![a.clone()]);
        assert_eq!(cache.total_bytes(), 60);
        // An entry bigger than the whole budget evicts everything older,
        // then itself: caching it would break the bound it exists to keep.
        assert_eq!(cache.insert(big.clone(), 150), vec![b.clone(), big.clone()]);
        assert!(cache.is_empty());
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn thumbnail_cache_reinsert_replaces_size_and_remove_forgets() {
        let mut cache = ThumbnailCache::new(4, 1_000);
        let a = PathBuf::from("a.png");
        assert!(cache.insert(a.clone(), 10).is_empty());
        assert!(cache.insert(a.clone(), 25).is_empty());
        assert_eq!(cache.len(), 1, "re-insert must not duplicate the key");
        assert_eq!(cache.total_bytes(), 25);
        assert!(cache.remove(&a));
        assert!(!cache.remove(&a));
        assert!(cache.is_empty());
        assert_eq!(cache.total_bytes(), 0);
    }
}
