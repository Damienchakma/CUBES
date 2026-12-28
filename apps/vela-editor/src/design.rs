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

/// Design tokens of the 2026-12 "Aero Glass" editor chrome.
///
/// One place for the colours, radii, spacing steps, glass fills/strokes and
/// type sizes the chrome uses. `design::apply` consumes the same palette, so
/// the egui widgets, the dock cards, the top bar and the asset browser always
/// agree. The direction is a restrained Frutiger Aero: deep teal glass
/// surfaces on a cool backdrop, soft top highlights, rounded corners and a
/// single aqua accent — never a rainbow of gradients.
pub mod tokens {
    use egui::Color32;

    // 4pt spacing grid (the steps the chrome uses).
    pub const SPACE_3: f32 = 6.0;
    pub const SPACE_4: f32 = 8.0;

    // Corner radii (points).
    pub const RADIUS_XS: u8 = 4;
    pub const RADIUS_SM: u8 = 6;
    pub const RADIUS_MD: u8 = 8;
    pub const RADIUS_LG: u8 = 11;
    pub const RADIUS_PILL: u8 = 10;

    // Hairlines.
    pub const STROKE_HAIRLINE: f32 = 1.0;
    pub const STROKE_ACCENT: f32 = 1.5;

    // Chrome metrics.
    pub const TOP_BAR_HEIGHT: f32 = 46.0;
    pub const STATUS_BAR_HEIGHT: f32 = 24.0;
    pub const DOCK_TAB_HEIGHT: f32 = 30.0;
    pub const PANEL_OUTER_MARGIN: i8 = 4;
    pub const PANEL_INNER_MARGIN: i8 = 10;

    /// Asset browser card metrics.
    pub const ASSET_CELL_WIDTH: f32 = 104.0;
    pub const ASSET_CELL_HEIGHT: f32 = 98.0;
    pub const ASSET_GAP: f32 = 8.0;
    pub const ASSET_LIST_ROW_HEIGHT: f32 = 24.0;

    /// The complete chrome palette for one theme.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Tokens {
        pub dark: bool,
        /// Root canvas behind the floating glass panels.
        pub backdrop: Color32,
        /// Top application bar gradient ends.
        pub chrome_top: Color32,
        pub chrome_bottom: Color32,
        /// Soft 1px light line along the top edge of the chrome / panels.
        pub highlight: Color32,
        /// Glass fill of a dock panel (slightly translucent over the backdrop).
        pub panel: Color32,
        /// Solidity of the glass fill when painted over content (0..=255).
        pub panel_alpha: u8,
        /// Raised control fill, hover fill, pressed fill.
        pub raised: Color32,
        pub hover: Color32,
        pub pressed: Color32,
        /// Inner card fill (asset cells, summary cards) and its hover tint.
        pub card: Color32,
        pub card_hover: Color32,
        /// Recessed input / well fill.
        pub input: Color32,
        pub border: Color32,
        pub border_strong: Color32,
        pub text: Color32,
        pub text_muted: Color32,
        pub text_faint: Color32,
        pub on_accent: Color32,
        pub accent: Color32,
        pub accent_hover: Color32,
        pub accent_muted: Color32,
        pub accent_text: Color32,
        pub accent_soft: Color32,
        pub disabled_fill: Color32,
        pub disabled_text: Color32,
        pub shadow: Color32,
    }

    impl Tokens {
        /// A translucent drop shadow (painted under floating cards).
        pub fn shadow_color(&self, alpha: u8) -> Color32 {
            Color32::from_rgba_unmultiplied(0, 0, 0, alpha)
        }

        /// A pill chip fill of the accent at `alpha`.
        pub fn accent_alpha(&self, alpha: u8) -> Color32 {
            Color32::from_rgba_unmultiplied(
                self.accent.r(),
                self.accent.g(),
                self.accent.b(),
                alpha,
            )
        }
    }

    /// Deep-sea glass: blue-black backdrop, slate-teal translucent panels,
    /// soft aqua hairlines, one bright aqua accent.
    pub fn dark() -> Tokens {
        Tokens {
            dark: true,
            backdrop: Color32::from_rgb(8, 15, 20),
            chrome_top: Color32::from_rgb(26, 46, 59),
            chrome_bottom: Color32::from_rgb(15, 28, 38),
            highlight: Color32::from_rgba_unmultiplied(170, 226, 246, 34),
            panel: Color32::from_rgb(19, 32, 41),
            panel_alpha: 244,
            raised: Color32::from_rgb(30, 48, 60),
            hover: Color32::from_rgb(42, 66, 82),
            pressed: Color32::from_rgb(28, 86, 112),
            card: Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            card_hover: Color32::from_rgba_unmultiplied(140, 214, 240, 30),
            input: Color32::from_rgb(10, 20, 27),
            border: Color32::from_rgba_unmultiplied(150, 214, 236, 30),
            border_strong: Color32::from_rgba_unmultiplied(150, 214, 236, 72),
            text: Color32::from_rgb(232, 242, 246),
            text_muted: Color32::from_rgb(150, 172, 184),
            text_faint: Color32::from_rgb(104, 128, 142),
            on_accent: Color32::from_rgb(6, 22, 30),
            accent: Color32::from_rgb(56, 168, 216),
            accent_hover: Color32::from_rgb(92, 196, 238),
            accent_muted: Color32::from_rgb(30, 104, 142),
            accent_text: Color32::from_rgb(128, 208, 242),
            accent_soft: Color32::from_rgba_unmultiplied(56, 168, 216, 44),
            disabled_fill: Color32::from_rgb(24, 38, 48),
            disabled_text: Color32::from_rgb(96, 116, 128),
            shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 96),
        }
    }

    /// Pale sky glass: misty blue backdrop, frosted white panels, deep-teal
    /// text and the same aqua accent.
    pub fn light() -> Tokens {
        Tokens {
            dark: false,
            backdrop: Color32::from_rgb(190, 208, 219),
            chrome_top: Color32::from_rgb(246, 251, 253),
            chrome_bottom: Color32::from_rgb(213, 230, 239),
            highlight: Color32::from_rgba_unmultiplied(255, 255, 255, 200),
            panel: Color32::from_rgb(240, 246, 249),
            panel_alpha: 248,
            raised: Color32::from_rgb(250, 253, 255),
            hover: Color32::from_rgb(220, 236, 244),
            pressed: Color32::from_rgb(196, 226, 240),
            card: Color32::from_rgba_unmultiplied(255, 255, 255, 150),
            card_hover: Color32::from_rgba_unmultiplied(186, 226, 244, 150),
            input: Color32::from_rgb(255, 255, 255),
            border: Color32::from_rgba_unmultiplied(40, 92, 116, 42),
            border_strong: Color32::from_rgba_unmultiplied(30, 104, 140, 110),
            text: Color32::from_rgb(18, 36, 47),
            text_muted: Color32::from_rgb(82, 106, 120),
            text_faint: Color32::from_rgb(120, 140, 152),
            on_accent: Color32::from_rgb(255, 255, 255),
            accent: Color32::from_rgb(16, 128, 178),
            accent_hover: Color32::from_rgb(30, 148, 200),
            accent_muted: Color32::from_rgb(20, 104, 142),
            accent_text: Color32::from_rgb(12, 108, 152),
            accent_soft: Color32::from_rgba_unmultiplied(16, 128, 178, 36),
            disabled_fill: Color32::from_rgb(226, 234, 239),
            disabled_text: Color32::from_rgb(142, 156, 166),
            shadow: Color32::from_rgba_unmultiplied(20, 48, 64, 44),
        }
    }

    /// The palette for the current theme.
    pub fn of(is_dark: bool) -> Tokens {
        if is_dark { dark() } else { light() }
    }
}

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

/// The viewport toolbar chip: deep translucent glass in both themes so the
/// controls stay readable over any render.
pub fn chip_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(12, 24, 32, 224)
}

/// The Aero gloss band: one translucent light line along the top edge of a
/// raised surface. Painted last in a panel so it sits over the fill.
pub fn gloss_top_line(ui: &Ui) {
    let theme = tokens::of(ui.visuals().dark_mode);
    let rect = ui.clip_rect();
    ui.painter().hline(
        rect.x_range().shrink(6.0),
        rect.top() + 0.5,
        Stroke::new(HAIRLINE_PT, theme.highlight),
    );
}

/// Paints the application chrome: a soft vertical glass gradient with a light
/// top edge, an aqua-tinted hairline and a faint accent glow under it.
pub fn paint_chrome(painter: &Painter, rect: Rect, dark: bool) {
    let theme = tokens::of(dark);
    let mut mesh = egui::Mesh::default();
    let top = theme.chrome_top;
    let bottom = theme.chrome_bottom;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
    // Light gloss line over the gradient, then the hairline that separates
    // the bar from the workspace, with a soft accent wash just below it.
    painter.hline(
        rect.x_range().shrink(1.0),
        rect.top() + 0.5,
        Stroke::new(HAIRLINE_PT, theme.highlight),
    );
    let glow = Color32::from_rgba_unmultiplied(
        theme.accent.r(),
        theme.accent.g(),
        theme.accent.b(),
        if dark { 46 } else { 34 },
    );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(HAIRLINE_PT, glow),
    );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 1.5,
        Stroke::new(HAIRLINE_PT, theme.border),
    );
}
/// The accent colour of the editor: one restrained aqua-blue, the single
/// colour that marks selection, focus and primary actions.
pub const ACCENT: Color32 = Color32::from_rgb(56, 168, 216);
pub const WARNING: Color32 = Color32::from_rgb(232, 176, 78);
pub const ERROR: Color32 = Color32::from_rgb(236, 106, 118);
pub const SUCCESS: Color32 = Color32::from_rgb(80, 190, 132);

pub fn apply(context: &Context, dark: bool, reduced_effects: bool) {
    let theme = if dark { Theme::Dark } else { Theme::Light };
    let mut style = (*context.style_of(theme)).clone();
    let t = tokens::of(dark);

    // The root canvas is the cool backdrop; dock panels float on it as
    // slightly translucent glass cards (design::panel_frame).
    style.visuals.panel_fill = t.backdrop;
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
        Color32::from_rgba_unmultiplied(t.panel.r(), t.panel.g(), t.panel.b(), window_alpha);
    style.visuals.window_stroke = Stroke::new(HAIRLINE_PT, t.border_strong);
    style.visuals.window_corner_radius = CornerRadius::same(if reduced_effects {
        RADIUS_INSET
    } else {
        tokens::RADIUS_LG
    });
    style.visuals.menu_corner_radius = CornerRadius::same(if reduced_effects {
        RADIUS_INSET
    } else {
        tokens::RADIUS_MD
    });
    style.visuals.popup_shadow.color = t.shadow;
    style.visuals.window_shadow.color = t.shadow;
    style.visuals.extreme_bg_color = t.input;
    style.visuals.faint_bg_color = t.card;
    style.visuals.code_bg_color = t.input;
    style.visuals.override_text_color = Some(t.text);
    style.visuals.weak_text_color = Some(t.text_muted);
    style.visuals.hyperlink_color = t.accent_text;
    style.visuals.error_fg_color = ERROR;
    style.visuals.warn_fg_color = WARNING;

    style.visuals.widgets.noninteractive.bg_fill = t.raised;
    style.visuals.widgets.noninteractive.weak_bg_fill = t.card;
    style.visuals.widgets.noninteractive.fg_stroke.color = t.text_muted;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(HAIRLINE_PT, t.border);
    style.visuals.widgets.inactive.bg_fill = t.raised;
    style.visuals.widgets.inactive.weak_bg_fill = t.raised;
    style.visuals.widgets.inactive.fg_stroke.color = t.text;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(HAIRLINE_PT, t.border);
    style.visuals.widgets.hovered.bg_fill = t.hover;
    style.visuals.widgets.hovered.weak_bg_fill = t.hover;
    style.visuals.widgets.hovered.fg_stroke.color = t.text;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(HAIRLINE_PT, t.border_strong);
    style.visuals.widgets.active.bg_fill = t.pressed;
    style.visuals.widgets.active.weak_bg_fill = t.pressed;
    style.visuals.widgets.active.fg_stroke.color = t.text;
    style.visuals.widgets.active.bg_stroke = Stroke::new(HAIRLINE_PT, t.accent);
    style.visuals.widgets.open.bg_fill = t.hover;
    style.visuals.widgets.open.weak_bg_fill = t.hover;
    style.visuals.widgets.open.fg_stroke.color = t.text;
    style.visuals.widgets.open.bg_stroke = Stroke::new(HAIRLINE_PT, t.border_strong);
    style.visuals.selection.bg_fill = t.accent_alpha(if reduced_effects {
        SELECTION_ALPHA_REDUCED
    } else {
        SELECTION_ALPHA
    });
    style.visuals.selection.stroke = Stroke::new(HAIRLINE_PT, t.accent);
    // Input fields read as recessed glass wells, not raised buttons.
    style.visuals.extreme_bg_color = t.input;

    // Frutiger Aero controls are round-cornered, not sharp developer-tool
    // rectangles. Reduced-effects mode keeps the identity colours but
    // flattens the corners and tightens spacing for weak GPUs.
    let corner = if reduced_effects {
        RADIUS_INSET
    } else {
        tokens::RADIUS_MD
    };
    for widgets in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widgets.corner_radius = CornerRadius::same(corner);
    }

    style.spacing.item_spacing = if reduced_effects {
        vec2(6.0, 5.0)
    } else {
        vec2(7.0, 6.0)
    };
    style.spacing.button_padding = vec2(9.0, 4.0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.window_margin = egui::Margin::same(12);
    style.spacing.interact_size.y = 22.0;
    style.spacing.combo_height = 300.0;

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

/// The glass dock panel: a translucent deep-teal card with a rounded corner,
/// a soft aqua hairline and a small outer gap that lets the backdrop show
/// between panels. `reduced_effects` flattens the corner and fills it solid.
pub fn panel_frame(dark: bool) -> Frame {
    let t = tokens::of(dark);
    Frame::new()
        .outer_margin(egui::Margin::same(tokens::PANEL_OUTER_MARGIN))
        .inner_margin(egui::Margin::same(tokens::PANEL_INNER_MARGIN))
        .corner_radius(tokens::RADIUS_LG as f32)
        .fill(t.panel)
        .stroke(Stroke::new(HAIRLINE_PT, t.border))
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: t.shadow_color(if dark { 70 } else { 28 }),
        })
}

/// Host frame of the bottom dock: zero margins and the bare backdrop fill.
///
/// egui 0.37 places a bottom panel's content at the edge of the available
/// rect and then wraps it in the frame, so a frame with margins would push
/// the panel's bottom below the status bar and hide its last row. The glass
/// card is therefore painted inside the panel by `paint_bottom_glass_card`.
pub fn dock_host_frame(dark: bool) -> Frame {
    Frame::new().fill(tokens::of(dark).backdrop)
}

/// Paints the bottom dock's glass card (rounded top corners, flush bottom)
/// inside `panel` and returns the content rect inside the card's padding.
pub fn paint_bottom_glass_card(panel: Rect, painter: &Painter, dark: bool) -> Rect {
    let t = tokens::of(dark);
    let card = Rect::from_min_max(
        egui::pos2(panel.left() + 4.0, panel.top() + 4.0),
        egui::pos2(panel.right() - 4.0, panel.bottom()),
    );
    let corners = CornerRadius {
        nw: tokens::RADIUS_LG,
        ne: tokens::RADIUS_LG,
        sw: 0,
        se: 0,
    };
    painter.rect_filled(card, corners, t.panel);
    painter.rect_stroke(
        card,
        corners,
        Stroke::new(HAIRLINE_PT, t.border),
        egui::StrokeKind::Inside,
    );
    painter.hline(
        (card.left() + 12.0)..=(card.right() - 12.0),
        card.top() + 1.0,
        Stroke::new(HAIRLINE_PT, t.highlight),
    );
    // Soft accent wash under the top edge, echoing the top bar.
    painter.hline(
        (card.left() + 16.0)..=(card.right() - 16.0),
        card.top() + 2.0,
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(t.accent.r(), t.accent.g(), t.accent.b(), 26),
        ),
    );
    card.shrink2(vec2(10.0, 6.0))
}

/// The application bar frame: the gradient itself is painted over this fill
/// by `paint_chrome`, so the frame only carries the compact padding.
pub fn menu_frame(_dark: bool) -> Frame {
    Frame::new().inner_margin(egui::Margin::symmetric(10, 0))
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
    // The unified panel header: glyph in a soft aqua tile, bold title, quiet
    // descriptor, and a hairline that carries through to the panel edge.
    let t = tokens::of(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        if let Some(icon) = icon {
            let (tile, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            ui.painter()
                .rect_filled(tile, CornerRadius::same(tokens::RADIUS_SM), t.accent_soft);
            let glyph = Rect::from_center_size(tile.center(), vec2(14.0, 14.0));
            paint_svg_icon_at(ui, glyph, icon, t.accent_text);
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new(title)
                .font(fira_bold(FONT_PANEL_TITLE))
                .color(t.text),
        );
        if let Some(subtitle) = subtitle {
            ui.label(RichText::new(subtitle).small().color(t.text_faint));
        }
    });
    ui.add_space(tokens::SPACE_3);
    let color = t.border;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().add(Shape::line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(HAIRLINE_PT, color),
    ));
    ui.add_space(tokens::SPACE_4);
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
    let t = tokens::of(ui.visuals().dark_mode);
    let (fill, text_color) = if enabled {
        (t.accent, t.on_accent)
    } else {
        (t.disabled_fill, t.disabled_text)
    };
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(label).strong().color(text_color))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(tokens::RADIUS_MD))
            .min_size(vec2(76.0, 26.0)),
    )
    .clicked()
}

/// Horizontal padding of a full-size dock tab chip.
const DOCK_TAB_PADDING: f32 = 6.0;
/// Horizontal padding of a compact (text-only) dock tab chip.
const DOCK_TAB_SMALL_PADDING: f32 = 4.5;
/// Width reserved for the glyph + gap of a dock tab.
const DOCK_TAB_ICON_ADVANCE: f32 = 15.0;
/// Glyph box of a dock tab.
const DOCK_TAB_ICON_SIZE: f32 = 12.0;
/// Type size of a compact dock tab chip.
const DOCK_TAB_SMALL_FONT: f32 = 10.5;

fn dock_tab_font(selected: bool, small: bool) -> FontId {
    match (selected, small) {
        (true, false) => fira_bold(FONT_SMALL),
        (false, false) => FontId::proportional(FONT_SMALL),
        (true, true) => fira_bold(DOCK_TAB_SMALL_FONT),
        (false, true) => FontId::proportional(DOCK_TAB_SMALL_FONT),
    }
}

fn dock_tab_width_impl(ui: &Ui, icon: Option<&'static str>, label: &str, small: bool) -> f32 {
    let t = tokens::of(ui.visuals().dark_mode);
    let font = dock_tab_font(true, small);
    let text_width = ui
        .ctx()
        .fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(label.to_owned(), font, t.text)
                .rect
                .width()
        })
        .ceil();
    let padding = if small {
        DOCK_TAB_SMALL_PADDING
    } else {
        DOCK_TAB_PADDING
    };
    let icon_width = if icon.is_some() {
        DOCK_TAB_ICON_ADVANCE
    } else {
        0.0
    };
    (2.0 * padding + icon_width + text_width).ceil()
}

/// Measured width of a full-size dock tab chip (icon optional), matching
/// exactly the width `dock_tab_button` allocates so a tab strip can decide
/// in advance whether all tabs fit on one row.
pub fn dock_tab_width(ui: &Ui, icon: Option<&'static str>, label: &str) -> f32 {
    dock_tab_width_impl(ui, icon, label, false)
}

/// Measured width of a compact 11pt dock tab chip.
pub fn dock_tab_width_small(ui: &Ui, icon: Option<&'static str>, label: &str) -> f32 {
    dock_tab_width_impl(ui, icon, label, true)
}

fn dock_tab_button_impl(
    ui: &mut Ui,
    icon: Option<&'static str>,
    label: &str,
    selected: bool,
    small: bool,
) -> bool {
    let t = tokens::of(ui.visuals().dark_mode);
    let font = dock_tab_font(selected, small);
    let padding = if small {
        DOCK_TAB_SMALL_PADDING
    } else {
        DOCK_TAB_PADDING
    };
    let width = dock_tab_width_impl(ui, icon, label, small);
    let height = if small {
        tokens::DOCK_TAB_HEIGHT - 2.0
    } else {
        tokens::DOCK_TAB_HEIGHT
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = response.hovered();
    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        let radius = CornerRadius::same(tokens::RADIUS_SM);
        if selected {
            painter.rect_filled(rect.shrink2(vec2(1.0, 2.0)), radius, t.accent_soft);
            painter.rect_stroke(
                rect.shrink2(vec2(1.0, 2.0)),
                radius,
                Stroke::new(HAIRLINE_PT, t.accent_alpha(120)),
                egui::StrokeKind::Inside,
            );
            painter.hline(
                (rect.left() + 7.0)..=(rect.right() - 7.0),
                rect.bottom() - 2.5,
                Stroke::new(2.0, t.accent_hover),
            );
        } else if hovered {
            painter.rect_filled(rect.shrink2(vec2(1.0, 2.0)), radius, t.card_hover);
        }
        let text_color = if selected || hovered {
            t.text
        } else {
            t.text_muted
        };
        let mut x = rect.left() + padding;
        if let Some(icon) = icon {
            let icon_rect = Rect::from_center_size(
                Pos2::new(x + DOCK_TAB_ICON_SIZE * 0.5, rect.center().y),
                vec2(DOCK_TAB_ICON_SIZE, DOCK_TAB_ICON_SIZE),
            );
            paint_svg_icon_at(
                ui,
                icon_rect,
                icon,
                if selected { t.accent_text } else { text_color },
            );
            x += DOCK_TAB_ICON_ADVANCE;
        }
        painter.text(
            Pos2::new(x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            text_color,
        );
    }
    response.on_hover_text(label).clicked()
}

/// A dock tab as an Aero glass chip: optional SVG glyph + label in one
/// compact pill; the active tab gets a soft accent fill and an aqua
/// underline. Used for the bottom-dock tabs and the inspector tab strip.
pub fn dock_tab_button(
    ui: &mut Ui,
    icon: Option<&'static str>,
    label: &str,
    selected: bool,
) -> bool {
    dock_tab_button_impl(ui, icon, label, selected, false)
}

/// Compact 11pt variant of [`dock_tab_button`] for narrow tab strips where
/// the full-size chips do not fit on one row.
pub fn dock_tab_button_small(
    ui: &mut Ui,
    icon: Option<&'static str>,
    label: &str,
    selected: bool,
) -> bool {
    dock_tab_button_impl(ui, icon, label, selected, true)
}

/// A tab of a dock, in the professional direction: quiet text with a single
/// accent underline for the active one (no filled chip).
pub fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let t = tokens::of(ui.visuals().dark_mode);
    let color = if selected { t.text } else { t.text_muted };
    let text = if selected {
        RichText::new(label)
            .font(fira_bold(FONT_SECTION))
            .color(color)
    } else {
        RichText::new(label).color(color)
    };
    let response = ui
        .add(
            Button::new(text)
                .fill(if selected {
                    t.accent_soft
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(tokens::RADIUS_SM))
                .min_size(vec2(0.0, 26.0)),
        )
        .on_hover_text(label);
    if selected {
        let rect = response.rect;
        ui.painter_at(rect).line_segment(
            [
                rect.left_bottom() + vec2(6.0, -1.0),
                rect.right_bottom() + vec2(-6.0, -1.0),
            ],
            Stroke::new(2.0, t.accent_hover),
        );
    }
    response.clicked()
}

/// A full-width sideways-nav row (settings sidebar): filled when active,
/// never an underline.
pub fn nav_row_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let t = tokens::of(ui.visuals().dark_mode);
    let text_color = if selected { t.on_accent } else { t.text };
    let button = Button::new(RichText::new(label).strong().color(text_color))
        .min_size(vec2(ui.available_width(), 28.0))
        .corner_radius(CornerRadius::same(tokens::RADIUS_MD));
    let button = if selected {
        button.fill(t.accent)
    } else {
        button.fill(Color32::TRANSPARENT)
    };
    ui.add(button).on_hover_text(label).clicked()
}

pub fn status_pill(ui: &mut Ui, label: &str, color: Color32) {
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 40);
    let response = ui.add(
        Button::new(RichText::new(label).small().strong().color(color))
            .fill(fill)
            .stroke(Stroke::new(
                HAIRLINE_PT,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150),
            ))
            .corner_radius(CornerRadius::same(tokens::RADIUS_SM))
            .min_size(vec2(0.0, 18.0)),
    );
    response.on_hover_text(label);
}

/// A workspace tab: a glass pill when active, quiet text when not. Used
/// only for the top-level workspace selector; dock tabs use
/// `dock_tab_button`.
pub fn pill_tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    pill_tab_button_tooltipped(ui, label, selected, label)
}

/// [`pill_tab_button`] with an explicit hover tooltip (the `Custom`
/// workspace pill explains why it shows instead of repeating its label).
pub fn pill_tab_button_tooltipped(ui: &mut Ui, label: &str, selected: bool, tooltip: &str) -> bool {
    let t = tokens::of(ui.visuals().dark_mode);
    let text_color = if selected || ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
        t.text
    } else {
        t.text_muted
    };
    let text = if selected {
        RichText::new(label)
            .font(fira_bold(FONT_SMALL))
            .color(text_color)
    } else {
        RichText::new(label)
            .font(FontId::proportional(FONT_SMALL))
            .color(text_color)
    };
    let fill = if selected {
        t.accent_alpha(52)
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(HAIRLINE_PT, t.accent_alpha(150))
    } else {
        Stroke::NONE
    };
    let response = ui
        .add(
            Button::new(text)
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(tokens::RADIUS_MD))
                .min_size(vec2(70.0, 26.0)),
        )
        .on_hover_text(tooltip);
    response.clicked()
}

/// A framed empty / loading / error state: a quiet glass card with a glyph,
/// a bold title and one line of help. `tint` colours the glyph (muted by
/// default; WARNING or ERROR for problem states).
pub fn state_card(ui: &mut Ui, icon: &'static str, title: &str, help: &str, tint: Option<Color32>) {
    let t = tokens::of(ui.visuals().dark_mode);
    let width = ui.available_width().min(520.0);
    ui.allocate_ui_with_layout(
        vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            Frame::new()
                .fill(t.card)
                .stroke(Stroke::new(HAIRLINE_PT, t.border))
                .corner_radius(CornerRadius::same(tokens::RADIUS_LG))
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width((width - 34.0).max(80.0));
                    ui.vertical_centered(|ui| {
                        draw_svg_icon(ui, icon, 24.0, tint.unwrap_or(t.accent_text));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(title)
                                .font(fira_bold(FONT_BODY))
                                .color(t.text),
                        );
                        ui.add(
                            egui::Label::new(RichText::new(help).small().color(t.text_muted))
                                .wrap(),
                        );
                    });
                });
        },
    );
}

pub fn empty_state(ui: &mut Ui, title: &str, help: &str) {
    ui.add_space(SPACING_LG);
    state_card(ui, "entity-empty", title, help, None);
    ui.add_space(SPACING_LG);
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
    // Component glass cards: one rounded card per component, its header
    // name colour-coded with its glyph.
    let t = tokens::of(ui.visuals().dark_mode);
    Frame::new()
        .fill(t.card)
        .stroke(Stroke::new(HAIRLINE_PT, t.border))
        .corner_radius(CornerRadius::same(tokens::RADIUS_MD))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            let accent = component_accent(ui, title);
            let mut collapsing =
                egui::containers::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    ui.make_persistent_id(id),
                    default_open,
                );
            if let Some(force) = force_open {
                collapsing.set_open(force);
            }
            let header = collapsing.show_header(ui, |ui| {
                if let Some(icon) = component_icon(title) {
                    draw_svg_icon(ui, icon, 14.0, accent);
                }
                ui.label(
                    RichText::new(title)
                        .font(fira_bold(FONT_SECTION))
                        .color(accent),
                );
            });
            header.body(content);
        });
    ui.add_space(tokens::SPACE_3);
}

/// The glyph of a component card, where a matching icon exists (`None` keeps
/// the header text-only rather than borrowing a wrong glyph).
fn component_icon(title: &str) -> Option<&'static str> {
    Some(match title {
        "Transform" => "tool-move",
        "Mesh" => "entity-cube",
        "Material" => "render-snapshot",
        "Light" => "entity-light",
        "Camera" => "entity-camera",
        "Terrain" => "terrain-mountain",
        "Skeletal Animation" => "transport-loop",
        "AudioSource" => "entity-audio",
        "Script" => "entity-script",
        "UI Element" => "settings-layout",
        _ => return None,
    })
}

/// The hue of a component's header, standing in for the reference's coloured
/// component icons. Unknown components keep the theme's strong text colour.
pub fn component_accent(ui: &Ui, title: &str) -> Color32 {
    match title {
        "Transform" => Color32::from_rgb(122, 168, 235),
        "Mesh" => Color32::from_rgb(122, 198, 142),
        "Material" => Color32::from_rgb(228, 172, 96),
        "Light" => Color32::from_rgb(238, 208, 112),
        "Camera" => Color32::from_rgb(178, 150, 238),
        "Physics" => Color32::from_rgb(228, 132, 122),
        "Terrain" => Color32::from_rgb(152, 190, 122),
        "Skeletal Animation" => Color32::from_rgb(198, 142, 220),
        "UI Element" => Color32::from_rgb(120, 190, 210),
        "Script" => Color32::from_rgb(200, 190, 130),
        "AudioSource" => Color32::from_rgb(130, 200, 190),
        _ => ui.visuals().strong_text_color(),
    }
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
        // Reserve the revert icon's slot *before* running the widget. A
        // flexible widget (a text field or the vector editor) used to take
        // the whole remaining width, then the 26pt revert icon was appended
        // and pushed the row past the inspector edge - every modified row
        // widened the panel by another 33pt.
        let spacing = ui.spacing().item_spacing.x;
        let reserve = if modified { 26.0 + spacing } else { 0.0 };
        let widget_width = (ui.available_width() - reserve).max(24.0);
        let response = ui.allocate_ui_with_layout(
            egui::vec2(widget_width, 0.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| widget(ui),
        );
        value = Some(response.inner);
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
/// (112pt at normal inspector widths, 88/64pt in narrower rows) → slider (the
/// exact flex remainder) → numeric `DragValue` (72pt, mono, unit suffix) →
/// revert icon iff `modified` — the exact [`property_row`] revert contract, so
/// callers handle `revert` with their existing `state.revert_property(key)`
/// call. `speed`/`decimals` tune the numeric entry only (the slider pointer
/// drag is range-bound either way); wide-range fields whose slider would be
/// hostile keep their bare `DragValue` rows in `ui.rs` and just gain unit
/// suffixes.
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
        // Label column is 112pt at normal inspector widths and shrinks in
        // steps when the panel is narrow so the slider never pushes the
        // numeric field or revert icon past the row edge (UI_SPEC §6.4).
        let spacing = ui.spacing().item_spacing.x;
        let row_width = ui.available_width();
        let label_width = if row_width >= 260.0 {
            112.0
        } else if row_width >= 220.0 {
            88.0
        } else {
            64.0
        };
        ui.allocate_ui_with_layout(
            vec2(label_width, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(label_width);
                ui.add(egui::Label::new(RichText::new(label).weak()).truncate());
            },
        );
        // Reserve the numeric field (72pt), the gaps between the remaining
        // widgets and the revert icon (26pt) so the slider gets exactly the
        // flex remainder.
        let reserve = 72.0 + if modified { spacing + 26.0 } else { 0.0 };
        let slider_width = (ui.available_width() - spacing - reserve).max(24.0);
        ui.allocate_ui_with_layout(
            vec2(slider_width, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                // A Slider always asks for `spacing.slider_width` (100pt by
                // default) regardless of its container, so a flex remainder
                // narrower than 100pt used to overflow the row and widen the
                // inspector. Point the style's slider width at the space the
                // row actually has before adding the slider.
                ui.spacing_mut().slider_width = slider_width;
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
/// Paints the SVG icon `id` centred in an already-allocated `rect` WITHOUT
/// touching the `Ui`'s layout cursor. `draw_svg_icon_at` uses `Ui::put`,
/// which moves the cursor after the icon; inside a custom-painted chip or
/// card (whose own allocation already advanced the cursor) that would place
/// the next sibling on top of the current one. Same fallback glyphs as
/// `draw_svg_icon_at`.
pub fn paint_svg_icon_at(ui: &Ui, rect: Rect, id: &'static str, color: Color32) {
    let glyph = rect.width().min(rect.height());
    if let Some(image) = icon_image(ui.ctx(), id, glyph, color) {
        let glyph_rect = Rect::from_center_size(rect.center(), vec2(glyph, glyph));
        image.paint_at(ui, glyph_rect);
    } else if let Some(fallback) = fallback_icon(id) {
        paint_icon_shape(&ui.painter_at(rect), rect, fallback, color);
    }
}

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
    let t = tokens::of(ui.visuals().dark_mode);
    let (fill, text_color) = if enabled {
        (t.accent, t.on_accent)
    } else {
        (t.disabled_fill, t.disabled_text)
    };
    let Some(image) = icon_image(ui.ctx(), id, 16.0, text_color) else {
        return primary_button(ui, label, enabled);
    };
    ui.add_enabled(
        enabled,
        Button::image_and_text(image, RichText::new(label).strong().color(text_color))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(tokens::RADIUS_MD))
            .min_size(vec2(76.0, 26.0)),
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
        let dark = tokens::dark();
        let light = tokens::light();
        assert_eq!(dark.accent_text, Color32::from_rgb(128, 208, 242));
        assert_eq!(light.accent, Color32::from_rgb(16, 128, 178));
        assert_eq!(ACCENT, dark.accent);
        assert_eq!(WINDOW_FILL_ALPHA_DARK, 242);
        assert_eq!(WINDOW_FILL_ALPHA_LIGHT, 245);
        assert_eq!(SELECTION_ALPHA, 120);
        assert_eq!(SELECTION_ALPHA_REDUCED, 70);
        assert_eq!(SETTINGS_DEFAULT_SIZE, [880.0, 600.0]);
        assert_eq!(SETTINGS_MIN_SIZE, [640.0, 420.0]);
        // The two themes are distinct surfaces with distinct text.
        assert_ne!(dark.panel, light.panel);
        assert_ne!(dark.text, light.text);
        assert_ne!(dark.backdrop, dark.panel);
        // The backdrop is darker than the glass panel in both themes, so
        // the gaps between dock cards read as depth.
        assert!(dark.backdrop.r() < dark.panel.r());
        assert!(light.backdrop.r() < light.panel.r());
    }

    #[test]
    fn token_scales_are_ordered_and_consistent() {
        let radii = [
            tokens::RADIUS_XS,
            tokens::RADIUS_SM,
            tokens::RADIUS_MD,
            tokens::RADIUS_LG,
        ];
        assert!(radii.windows(2).all(|pair| pair[0] < pair[1]));
        let metrics = [
            tokens::ASSET_CELL_WIDTH,
            tokens::ASSET_CELL_HEIGHT,
            tokens::ASSET_GAP,
            tokens::TOP_BAR_HEIGHT,
            tokens::STATUS_BAR_HEIGHT,
            tokens::DOCK_TAB_HEIGHT,
        ];
        assert!(metrics.iter().all(|value| *value > 0.0));
        assert!((40.0..=56.0).contains(&tokens::TOP_BAR_HEIGHT));
        assert!(metrics[0] > metrics[2], "a card is wider than the gap");
        let dark = tokens::dark();
        // The accent alpha helper keeps the accent's alpha channel while
        // premultiplying its colour components.
        let soft = dark.accent_alpha(40);
        assert_eq!(soft.a(), 40);
        assert_ne!(soft, dark.accent);
        assert_eq!(dark.accent_alpha(255).a(), 255);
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
