//! Small, reusable visual language for the CUBES editor.
//!
//! Panels should use these tokens and components instead of repeating colours,
//! margins, and button styles. This keeps the editor looking like one product
//! without introducing a new UI framework.

use egui::{
    Button, Color32, Context, CornerRadius, FontId, Frame, Painter, Pos2, Rect, RichText, Sense,
    Shape, Stroke, TextStyle, Theme, Ui, vec2,
};

pub const SPACING_XS: f32 = 4.0;
pub const SPACING_SM: f32 = 8.0;
pub const SPACING_MD: f32 = 12.0;
pub const SPACING_LG: f32 = 18.0;

/// The two radii of the shape language: pill-soft for controls, smaller
/// for window glass. Reduced-effects mode flattens the control radius.
pub const CONTROL_RADIUS: u8 = 8;
pub const SURFACE_RADIUS: u8 = 6;

/// Type sizes outside the TextStyle roles, named once instead of literals.
pub const FONT_PANEL_TITLE: f32 = 15.0;
pub const FONT_SECTION: f32 = 13.0;
pub const FONT_BUTTON_SMALL: f32 = 12.0;
pub const FONT_APP_TITLE: f32 = 16.0;

/// The viewport toolbar chip: deep translucent ocean glass in both themes.
pub fn chip_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(14, 64, 80, 205)
}
pub const CHIP_TEXT: Color32 = Color32::from_rgb(240, 252, 254);
pub const CHIP_ACCENT: Color32 = Color32::from_rgb(140, 224, 238);
pub const CHIP_MUTED: Color32 = Color32::from_rgb(160, 200, 210);

/// The Aero gloss band: one translucent white line along the top edge of a
/// raised surface. Painted last in a panel so it sits over the fill.
pub fn gloss_top_line(ui: &Ui) {
    let rect = ui.clip_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.top() + 1.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 90)),
    );
}

/// The accent colour of the editor: the aqua of the Frutiger Aero era —
/// optimistic, glossy cyan rather than a developer tool's steel blue.
pub const ACCENT: Color32 = Color32::from_rgb(18, 158, 190);
/// The accent colour used for selected rows and active tabs.
pub const ACCENT_MUTED: Color32 = Color32::from_rgb(10, 110, 140);
pub const WARNING: Color32 = Color32::from_rgb(232, 168, 64);
pub const ERROR: Color32 = Color32::from_rgb(226, 96, 110);
pub const SUCCESS: Color32 = Color32::from_rgb(72, 182, 118);

/// The background of the panels and docks: deep ocean glass in the dark theme.
const DARK_PANEL: Color32 = Color32::from_rgb(18, 44, 54);
/// The background of the buttons and the raised surfaces.
const DARK_RAISED: Color32 = Color32::from_rgb(28, 66, 80);
/// The background of a hovered button.
const DARK_HOVER: Color32 = Color32::from_rgb(38, 88, 104);
/// The border between the panels.
const DARK_BORDER: Color32 = Color32::from_rgb(58, 122, 140);
/// The background of the text fields and the tree.
const DARK_INPUT: Color32 = Color32::from_rgb(14, 38, 48);
const DARK_TEXT: Color32 = Color32::from_rgb(232, 248, 250);
const DARK_MUTED: Color32 = Color32::from_rgb(148, 192, 202);

const LIGHT_PANEL: Color32 = Color32::from_rgb(230, 245, 248);
const LIGHT_RAISED: Color32 = Color32::from_rgb(252, 254, 255);
const LIGHT_HOVER: Color32 = Color32::from_rgb(200, 236, 242);
const LIGHT_BORDER: Color32 = Color32::from_rgb(156, 208, 218);
const LIGHT_INPUT: Color32 = Color32::from_rgb(255, 255, 255);
const LIGHT_TEXT: Color32 = Color32::from_rgb(16, 50, 60);
const LIGHT_MUTED: Color32 = Color32::from_rgb(82, 122, 132);

pub fn apply(context: &Context, dark: bool, reduced_effects: bool) {
    let theme = if dark { Theme::Dark } else { Theme::Light };
    let mut style = (*context.style_of(theme)).clone();

    let (panel, raised, hover, border, input, text, muted, accent_fill) = if dark {
        (
            DARK_PANEL,
            DARK_RAISED,
            DARK_HOVER,
            DARK_BORDER,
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
            LIGHT_INPUT,
            LIGHT_TEXT,
            LIGHT_MUTED,
            ACCENT,
        )
    };

    style.visuals.panel_fill = panel;
    style.visuals.window_fill = panel;
    style.visuals.extreme_bg_color = input;
    style.visuals.faint_bg_color = raised;
    style.visuals.override_text_color = Some(text);
    style.visuals.weak_text_color = Some(muted);
    style.visuals.hyperlink_color = ACCENT;
    style.visuals.error_fg_color = ERROR;
    style.visuals.warn_fg_color = WARNING;

    style.visuals.widgets.noninteractive.bg_fill = raised;
    style.visuals.widgets.noninteractive.fg_stroke.color = muted;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border);
    style.visuals.widgets.inactive.bg_fill = raised;
    style.visuals.widgets.inactive.fg_stroke.color = text;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, border);
    style.visuals.widgets.hovered.bg_fill = hover;
    style.visuals.widgets.hovered.fg_stroke.color = text;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    style.visuals.widgets.active.bg_fill = accent_fill;
    style.visuals.widgets.active.fg_stroke.color = text;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    style.visuals.selection.bg_fill =
        Color32::from_rgba_unmultiplied(18, 158, 190, if reduced_effects { 70 } else { 120 });
    style.visuals.selection.stroke = Stroke::new(1.0, ACCENT);

    // Frutiger Aero controls are glossy and round-cornered, not sharp
    // developer-tool rectangles. Reduced-effects mode keeps the identity
    // colours but flattens the corners and tightens spacing for weak GPUs.
    let corner = if reduced_effects { 4 } else { CONTROL_RADIUS };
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
        .insert(TextStyle::Small, FontId::proportional(12.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(19.0));

    context.set_style_of(theme, style);
    context.set_theme(theme);
}

pub fn panel_frame() -> Frame {
    Frame::new()
        .inner_margin(egui::Margin::same(SPACING_MD as i8))
        .corner_radius(6.0)
}

/// The glossy application bar across the top: a deep aqua strip in the dark
/// theme and a pale glass strip in the light theme, so the identity colour
/// survives the reduced-effects look as well.
pub fn menu_frame(dark: bool) -> Frame {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(10, 4))
        .fill(if dark {
            Color32::from_rgb(13, 92, 116)
        } else {
            Color32::from_rgb(176, 224, 234)
        })
        .stroke(Stroke::new(1.0, ACCENT))
}

pub fn surface_frame(dark: bool) -> Frame {
    Frame::new()
        .inner_margin(SPACING_SM)
        .corner_radius(SURFACE_RADIUS as f32)
        .stroke(Stroke::new(
            1.0,
            if dark { DARK_BORDER } else { LIGHT_BORDER },
        ))
}

pub fn panel_heading(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().size(FONT_PANEL_TITLE));
        if let Some(subtitle) = subtitle {
            ui.label(RichText::new(subtitle).weak().small());
        }
    });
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
        ui.label(RichText::new(title).strong().size(FONT_SECTION));
        let color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().add(Shape::line_segment(
            [rect.left_center(), rect.right_center()],
            Stroke::new(1.0, color),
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

/// A tab of a dock, in the style of the Godot editor: the active tab carries the
/// accent colour and an underline.
pub fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let color = if selected {
        ACCENT
    } else {
        ui.visuals().text_color()
    };
    let response = ui
        .selectable_label(false, RichText::new(label).strong().color(color))
        .on_hover_text(label);
    if selected {
        let rect = response.rect;
        ui.painter_at(rect).line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(2.0, ACCENT),
        );
    }
    response.clicked()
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
            .stroke(Stroke::new(1.0, color))
            .min_size(vec2(0.0, 20.0)),
    );
    response.on_hover_text(label);
}

/// A workspace tab: a filled pill when active, quiet text when not. Used
/// only for the top-level workspace selector; dock tabs keep `tab_button`.
pub fn pill_tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text_color = if selected {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let button =
        Button::new(RichText::new(label).strong().color(text_color)).min_size(vec2(76.0, 26.0));
    let button = if selected {
        button.fill(ACCENT)
    } else if ui.visuals().dark_mode {
        button.fill(Color32::from_rgba_unmultiplied(255, 255, 255, 18))
    } else {
        button.fill(Color32::from_rgba_unmultiplied(18, 158, 190, 26))
    };
    ui.add(button).on_hover_text(label).clicked()
}

pub fn empty_state(ui: &mut Ui, title: &str, help: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(SPACING_LG);
        ui.label(RichText::new(title).strong().size(14.0));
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
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt(id)
        .default_open(true)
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
    Eye,
    EyeOff,
    Lock,
    Unlock,
    Cube,
    Camera,
    Light,
    Node,
    Folder,
}

/// A 26×26 clickable icon with a glossy aqua ground and a tooltip.
/// Returns true when enabled and clicked.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, selected: bool, enabled: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let strong = if selected {
        ACCENT
    } else if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let painter = ui.painter_at(rect);
    if selected {
        painter.rect_filled(
            rect.shrink(1.0),
            CornerRadius::same(CONTROL_RADIUS),
            Color32::from_rgba_unmultiplied(18, 158, 190, 90),
        );
    } else if response.hovered() && enabled {
        painter.rect_filled(
            rect.shrink(1.0),
            CornerRadius::same(CONTROL_RADIUS),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    paint_icon_shape(&painter, rect, icon, strong);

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
    }
}

/// Paints a small, non-interactive icon used by list rows.
pub fn draw_icon(ui: &mut Ui, icon: Icon, color: Color32) {
    let (rect, _response) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    paint_icon_shape(&ui.painter_at(rect), rect, icon, color);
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
}
