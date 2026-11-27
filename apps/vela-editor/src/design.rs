//! Small, reusable visual language for the CUBES editor.
//!
//! Panels should use these tokens and components instead of repeating colours,
//! margins, and button styles. This keeps the editor looking like one product
//! without introducing a new UI framework.

use egui::{
    Button, Color32, Context, CornerRadius, FontId, Frame, RichText, Stroke, TextStyle, Theme, Ui,
    vec2,
};

pub const SPACING_XS: f32 = 4.0;
pub const SPACING_SM: f32 = 8.0;
pub const SPACING_MD: f32 = 12.0;
pub const SPACING_LG: f32 = 18.0;

pub const ACCENT: Color32 = Color32::from_rgb(94, 220, 226);
pub const ACCENT_MUTED: Color32 = Color32::from_rgb(42, 105, 117);
pub const WARNING: Color32 = Color32::from_rgb(245, 177, 72);
pub const ERROR: Color32 = Color32::from_rgb(244, 91, 103);
pub const SUCCESS: Color32 = Color32::from_rgb(126, 214, 142);

const DARK_APP: Color32 = Color32::from_rgb(13, 17, 23);
const DARK_PANEL: Color32 = Color32::from_rgb(21, 27, 36);
const DARK_RAISED: Color32 = Color32::from_rgb(30, 38, 50);
const DARK_HOVER: Color32 = Color32::from_rgb(40, 50, 65);
const DARK_BORDER: Color32 = Color32::from_rgb(55, 67, 84);
const DARK_TEXT: Color32 = Color32::from_rgb(226, 233, 241);
const DARK_MUTED: Color32 = Color32::from_rgb(145, 158, 176);

const LIGHT_APP: Color32 = Color32::from_rgb(226, 231, 238);
const LIGHT_PANEL: Color32 = Color32::from_rgb(242, 245, 249);
const LIGHT_RAISED: Color32 = Color32::from_rgb(252, 253, 255);
const LIGHT_HOVER: Color32 = Color32::from_rgb(224, 238, 242);
const LIGHT_BORDER: Color32 = Color32::from_rgb(192, 202, 216);
const LIGHT_TEXT: Color32 = Color32::from_rgb(30, 39, 51);
const LIGHT_MUTED: Color32 = Color32::from_rgb(94, 106, 124);

pub fn apply(context: &Context, dark: bool) {
    let theme = if dark { Theme::Dark } else { Theme::Light };
    let mut style = (*context.style_of(theme)).clone();

    let (app, panel, raised, hover, border, text, muted, accent_fill) = if dark {
        (
            DARK_APP,
            DARK_PANEL,
            DARK_RAISED,
            DARK_HOVER,
            DARK_BORDER,
            DARK_TEXT,
            DARK_MUTED,
            ACCENT_MUTED,
        )
    } else {
        (
            LIGHT_APP,
            LIGHT_PANEL,
            LIGHT_RAISED,
            LIGHT_HOVER,
            LIGHT_BORDER,
            LIGHT_TEXT,
            LIGHT_MUTED,
            ACCENT,
        )
    };

    style.visuals.panel_fill = panel;
    style.visuals.window_fill = panel;
    style.visuals.extreme_bg_color = app;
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
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(94, 220, 226, 48);
    style.visuals.selection.stroke = Stroke::new(1.0, ACCENT);

    for widgets in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
    ] {
        widgets.corner_radius = CornerRadius::same(4);
    }

    style.spacing.item_spacing = vec2(SPACING_SM, SPACING_SM);
    style.spacing.button_padding = vec2(10.0, 5.0);

    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(18.0));

    context.set_style_of(theme, style);
    context.set_theme(theme);
}

pub fn panel_frame() -> Frame {
    Frame::new().inner_margin(SPACING_SM)
}

pub fn surface_frame(dark: bool) -> Frame {
    Frame::new()
        .inner_margin(SPACING_SM)
        .corner_radius(4.0)
        .stroke(Stroke::new(
            1.0,
            if dark { DARK_BORDER } else { LIGHT_BORDER },
        ))
}

pub fn panel_heading(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().size(15.0));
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
        Button::new(RichText::new(label).size(12.0))
            .min_size(vec2(44.0, 24.0))
            .selected(selected),
    )
    .on_hover_text(tooltip)
    .clicked()
}

pub fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    ui.selectable_label(selected, RichText::new(label).strong())
        .clicked()
}

pub fn status_pill(ui: &mut Ui, label: &str, color: Color32) {
    let response = ui.add(Button::new(RichText::new(label).small().color(color)).frame(false));
    response.on_hover_text(label);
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
