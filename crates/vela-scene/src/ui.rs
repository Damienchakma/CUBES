//! Screen-space UI elements.
//!
//! A game UI here is retained data: an entity carries one
//! [`UiElementComponent`] and the runtime draws it over the 3D frame with the
//! HUD pass (egui). Scripts read and write the component like any other
//! (`vela.get("uiElement")` / `vela.set("uiElement", {...})`), so a health
//! bar is a `Bar` whose `value` a script lowers.
//!
//! Layout is anchored: an element names a corner (or edge or the centre) of
//! the screen and an offset in points from it, which survives every window
//! size. The pure [`anchor_position`] keeps that rule testable without a
//! window.

use serde::{Deserialize, Serialize};

/// What an element draws as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiElementKind {
    /// A filled rectangle (optionally with text on top).
    Panel,
    /// A text line.
    #[default]
    Text,
    /// A clickable button with text.
    Button,
    /// A horizontal progress bar: background plus a `value`-fraction fill.
    Bar,
    /// A texture drawn at its size (`texture` is the project-relative path).
    Image,
    /// A labelled checkbox; `value` is 0 (off) or 1 (on).
    Checkbox,
    /// A horizontal slider of `value` in 0..1, labelled with `text`.
    Slider,
    /// A single-line text field; `text` is edited.
    TextInput,
}

/// The screen point an element is placed from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    #[default]
    Center,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl UiAnchor {
    /// The anchor's fraction of the screen: `(0,0)` top-left, `(1,1)`
    /// bottom-right, `(0.5,0.5)` centre.
    pub fn fractions(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (0.0, 0.0),
            Self::TopCenter => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::Center => (0.5, 0.5),
            Self::BottomLeft => (0.0, 1.0),
            Self::BottomCenter => (0.5, 1.0),
            Self::BottomRight => (1.0, 1.0),
        }
    }
}

/// One screen-space UI element of the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiElementComponent {
    pub kind: UiElementKind,
    /// The text of a text, button or panel element.
    pub text: String,
    /// The project-relative texture path of an image element.
    pub texture: Option<String>,
    pub anchor: UiAnchor,
    /// Offset from the anchor's point, in points (positive right/down).
    pub offset: [f32; 2],
    /// Width and height in points; a zero height means "as tall as the
    /// content" (text lines).
    pub size: [f32; 2],
    /// Text and bar fill colour, RGBA 0..1.
    pub color: [f32; 4],
    /// Panel/button/bar background, RGBA 0..1.
    pub background: [f32; 4],
    /// Bar fill, 0..1.
    pub value: f32,
    pub visible: bool,
    /// Draw order among the elements: higher is on top.
    pub layer: i32,
    /// Set by the runtime for one frame when a button was clicked; a script
    /// polls it and resets it. Not part of the layout.
    pub pressed: bool,
}

impl Default for UiElementComponent {
    fn default() -> Self {
        Self {
            kind: UiElementKind::Text,
            text: String::new(),
            texture: None,
            anchor: UiAnchor::Center,
            offset: [0.0, 0.0],
            size: [0.0, 0.0],
            color: [1.0, 1.0, 1.0, 1.0],
            background: [0.05, 0.07, 0.09, 0.85],
            value: 1.0,
            visible: true,
            layer: 0,
            pressed: false,
        }
    }
}

impl UiElementComponent {
    /// The element's top-left corner in points for a screen of `screen`
    /// points: the anchor's point of the screen aligned with the same point
    /// of the element (its top-left on a TopLeft anchor, its centre on a
    /// centred one, its bottom-right on a BottomRight one), shifted by the
    /// offset.
    pub fn position(&self, screen: [f32; 2]) -> [f32; 2] {
        let (fx, fy) = self.anchor.fractions();
        let width = self.size[0].max(0.0);
        let height = self.size[1].max(0.0);
        [
            fx * (screen[0] - width) + self.offset[0],
            fy * (screen[1] - height) + self.offset[1],
        ]
    }

    /// The bar fill as a clamped fraction.
    pub fn fill(&self) -> f32 {
        if self.value.is_finite() {
            self.value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Whether the element takes keyboard/gamepad focus: an interactive
    /// widget (a bar, panel, text or image does not).
    pub fn is_focusable(&self) -> bool {
        matches!(
            self.kind,
            UiElementKind::Button
                | UiElementKind::Checkbox
                | UiElementKind::Slider
                | UiElementKind::TextInput
        )
    }

    /// What the accept button does to this element: returns whether it
    /// changed. A button reports a press (scripts poll it), a checkbox
    /// toggles; a slider or text field is changed by their own input.
    pub fn activate(&mut self) -> bool {
        match self.kind {
            UiElementKind::Button => {
                self.pressed = true;
                true
            }
            UiElementKind::Checkbox => {
                self.value = if self.value > 0.5 { 0.0 } else { 1.0 };
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_place_elements_on_their_screen_point() {
        assert_eq!(UiAnchor::TopLeft.fractions(), (0.0, 0.0));
        assert_eq!(UiAnchor::Center.fractions(), (0.5, 0.5));
        assert_eq!(UiAnchor::BottomRight.fractions(), (1.0, 1.0));

        let screen = [1280.0, 720.0];
        let element = UiElementComponent {
            anchor: UiAnchor::Center,
            size: [200.0, 40.0],
            ..UiElementComponent::default()
        };
        // Centred: the top-left is half an element above/left of the centre.
        assert_eq!(element.position(screen), [540.0, 340.0]);

        let corner = UiElementComponent {
            anchor: UiAnchor::TopLeft,
            offset: [16.0, 12.0],
            ..UiElementComponent::default()
        };
        assert_eq!(corner.position(screen), [16.0, 12.0]);

        // Bottom-right with a margin: the element ends inside the screen.
        let margin = UiElementComponent {
            anchor: UiAnchor::BottomRight,
            offset: [-16.0, -12.0],
            size: [100.0, 20.0],
            ..UiElementComponent::default()
        };
        assert_eq!(margin.position(screen), [1164.0, 688.0]);
        // A corner anchor aligns the element's own corner, not its centre.
        let health = UiElementComponent {
            anchor: UiAnchor::BottomLeft,
            offset: [16.0, -16.0],
            size: [240.0, 18.0],
            ..UiElementComponent::default()
        };
        assert_eq!(health.position(screen), [16.0, 686.0]);
    }

    #[test]
    fn only_interactive_widgets_focus_and_activate() {
        let mut button = UiElementComponent {
            kind: UiElementKind::Button,
            ..UiElementComponent::default()
        };
        assert!(button.is_focusable());
        assert!(button.activate());
        assert!(button.pressed);
        let mut checkbox = UiElementComponent {
            kind: UiElementKind::Checkbox,
            value: 0.0,
            ..UiElementComponent::default()
        };
        assert!(checkbox.activate());
        assert_eq!(checkbox.value, 1.0);
        assert!(checkbox.activate());
        assert_eq!(checkbox.value, 0.0);
        let mut bar = UiElementComponent {
            kind: UiElementKind::Bar,
            ..UiElementComponent::default()
        };
        assert!(!bar.is_focusable());
        assert!(!bar.activate());
        assert!(
            UiElementComponent {
                kind: UiElementKind::Slider,
                ..UiElementComponent::default()
            }
            .is_focusable()
        );
    }

    #[test]
    fn the_component_round_trips_and_clamps() {
        let element = UiElementComponent {
            kind: UiElementKind::Bar,
            text: "Health".to_owned(),
            anchor: UiAnchor::BottomLeft,
            value: 0.25,
            layer: 3,
            ..UiElementComponent::default()
        };
        let json = serde_json::to_value(&element).unwrap();
        assert_eq!(json["kind"], "bar");
        assert_eq!(json["anchor"], "bottomLeft");
        let restored: UiElementComponent = serde_json::from_value(json).unwrap();
        assert_eq!(restored, element);
        assert_eq!(restored.fill(), 0.25);
        // An image keeps its texture path.
        let image = UiElementComponent {
            kind: UiElementKind::Image,
            texture: Some("assets/textures/icon.png".to_owned()),
            ..UiElementComponent::default()
        };
        let restored: UiElementComponent =
            serde_json::from_value(serde_json::to_value(&image).unwrap()).unwrap();
        assert_eq!(
            restored.texture.as_deref(),
            Some("assets/textures/icon.png")
        );
        // A legacy file without the optional fields gets the defaults.
        let legacy: UiElementComponent =
            serde_json::from_str(r#"{"kind":"text","text":"Hi"}"#).unwrap();
        assert!(legacy.visible);
        assert_eq!(legacy.anchor, UiAnchor::Center);
        assert_eq!(legacy.fill(), 1.0);
        assert_eq!(
            UiElementComponent {
                value: 7.0,
                ..UiElementComponent::default()
            }
            .fill(),
            1.0
        );
        assert_eq!(
            UiElementComponent {
                value: f32::NAN,
                ..UiElementComponent::default()
            }
            .fill(),
            0.0
        );
    }
}
