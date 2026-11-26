//! Serializable action mappings and runtime keyboard, mouse, and gamepad state.

use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;
use thiserror::Error;

pub const INPUT_MAP_VERSION: u32 = 1;

/// A physical keyboard key identifier. Winit's physical key names are used by the desktop runtime.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeyboardKey(String);

impl KeyboardKey {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is an engine-supported canonical physical-key identifier.
    pub fn is_canonical(&self) -> bool {
        is_canonical_keyboard_name(&self.0)
    }
}

impl fmt::Display for KeyboardKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<&str> for KeyboardKey {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

/// Canonical names match the desktop runtime's physical-key identifiers exactly.
fn is_canonical_keyboard_name(name: &str) -> bool {
    if let Some(key) = name.strip_prefix("Key") {
        return key.len() == 1 && key.as_bytes()[0].is_ascii_uppercase();
    }
    if let Some(digit) = name.strip_prefix("Digit") {
        return digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit();
    }
    if let Some(function) = name.strip_prefix('F') {
        let Ok(number) = function.parse::<u32>() else {
            return false;
        };
        return (1..=35).contains(&number) && function == number.to_string();
    }
    if let Some(numpad) = name.strip_prefix("Numpad") {
        return matches!(
            numpad,
            "0" | "1"
                | "2"
                | "3"
                | "4"
                | "5"
                | "6"
                | "7"
                | "8"
                | "9"
                | "Add"
                | "Backspace"
                | "Clear"
                | "ClearEntry"
                | "Comma"
                | "Decimal"
                | "Divide"
                | "Enter"
                | "Equal"
                | "Hash"
                | "MemoryAdd"
                | "MemoryClear"
                | "MemoryRecall"
                | "MemoryStore"
                | "MemorySubtract"
                | "Multiply"
                | "ParenLeft"
                | "ParenRight"
                | "Star"
                | "Subtract"
        );
    }
    matches!(
        name,
        "Backquote"
            | "Backslash"
            | "BracketLeft"
            | "BracketRight"
            | "Comma"
            | "Equal"
            | "IntlBackslash"
            | "IntlRo"
            | "IntlYen"
            | "Minus"
            | "Period"
            | "Quote"
            | "Semicolon"
            | "Slash"
            | "AltLeft"
            | "AltRight"
            | "Backspace"
            | "CapsLock"
            | "ContextMenu"
            | "ControlLeft"
            | "ControlRight"
            | "Enter"
            | "SuperLeft"
            | "SuperRight"
            | "ShiftLeft"
            | "ShiftRight"
            | "Space"
            | "Tab"
            | "Convert"
            | "KanaMode"
            | "Lang1"
            | "Lang2"
            | "Lang3"
            | "Lang4"
            | "Lang5"
            | "NonConvert"
            | "Delete"
            | "End"
            | "Help"
            | "Home"
            | "Insert"
            | "PageDown"
            | "PageUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "ArrowUp"
            | "NumLock"
            | "Escape"
            | "Fn"
            | "FnLock"
            | "PrintScreen"
            | "ScrollLock"
            | "Pause"
            | "BrowserBack"
            | "BrowserFavorites"
            | "BrowserForward"
            | "BrowserHome"
            | "BrowserRefresh"
            | "BrowserSearch"
            | "BrowserStop"
            | "Eject"
            | "LaunchApp1"
            | "LaunchApp2"
            | "LaunchMail"
            | "MediaPlayPause"
            | "MediaSelect"
            | "MediaStop"
            | "MediaTrackNext"
            | "MediaTrackPrevious"
            | "Power"
            | "Sleep"
            | "AudioVolumeDown"
            | "AudioVolumeMute"
            | "AudioVolumeUp"
            | "WakeUp"
            | "Meta"
            | "Hyper"
            | "Turbo"
            | "Abort"
            | "Resume"
            | "Suspend"
            | "Again"
            | "Copy"
            | "Cut"
            | "Find"
            | "Open"
            | "Paste"
            | "Props"
            | "Select"
            | "Undo"
            | "Hiragana"
            | "Katakana"
    )
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GamepadButton {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Select,
    Start,
    LeftThumb,
    RightThumb,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GamepadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AxisTarget {
    X,
    Y,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AxisDirection {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
}

impl AxisDirection {
    pub fn vector(self) -> Vec2 {
        match self {
            Self::PositiveX => Vec2::X,
            Self::NegativeX => -Vec2::X,
            Self::PositiveY => Vec2::Y,
            Self::NegativeY => -Vec2::Y,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InputDevice {
    Keyboard,
    Mouse,
    Gamepad,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonBinding {
    Keyboard(KeyboardKey),
    Mouse(MouseButton),
    Gamepad(GamepadButton),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AxisBinding {
    Keyboard {
        key: KeyboardKey,
        direction: AxisDirection,
    },
    Gamepad {
        axis: GamepadAxis,
        target: AxisTarget,
        invert: bool,
        scale: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum DeltaBinding {
    Mouse {
        axis: MouseAxis,
        target: AxisTarget,
        invert: bool,
        scale: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Binding {
    Button(ButtonBinding),
    Axis(AxisBinding),
    Delta(DeltaBinding),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionKind {
    #[default]
    Button,
    Axis2D,
    Delta2D,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Action {
    pub name: String,
    pub kind: ActionKind,
    pub bindings: Vec<Binding>,
    pub deadzone: f32,
    pub sensitivity: f32,
}

impl Default for Action {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: ActionKind::Button,
            bindings: Vec::new(),
            deadzone: 0.2,
            sensitivity: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InputMap {
    pub version: u32,
    pub actions: Vec<Action>,
}

impl Default for InputMap {
    fn default() -> Self {
        Self {
            version: INPUT_MAP_VERSION,
            actions: vec![
                Action {
                    name: "move".to_owned(),
                    kind: ActionKind::Axis2D,
                    bindings: vec![
                        axis_key("KeyW", AxisDirection::PositiveY),
                        axis_key("KeyS", AxisDirection::NegativeY),
                        axis_key("KeyD", AxisDirection::PositiveX),
                        axis_key("KeyA", AxisDirection::NegativeX),
                        Binding::Axis(AxisBinding::Gamepad {
                            axis: GamepadAxis::LeftX,
                            target: AxisTarget::X,
                            invert: false,
                            scale: 1.0,
                        }),
                        Binding::Axis(AxisBinding::Gamepad {
                            axis: GamepadAxis::LeftY,
                            target: AxisTarget::Y,
                            invert: false,
                            scale: 1.0,
                        }),
                    ],
                    deadzone: 0.2,
                    sensitivity: 1.0,
                },
                Action {
                    name: "look".to_owned(),
                    kind: ActionKind::Axis2D,
                    bindings: vec![
                        axis_key("ArrowLeft", AxisDirection::NegativeX),
                        axis_key("ArrowRight", AxisDirection::PositiveX),
                        axis_key("ArrowUp", AxisDirection::PositiveY),
                        axis_key("ArrowDown", AxisDirection::NegativeY),
                        Binding::Axis(AxisBinding::Gamepad {
                            axis: GamepadAxis::RightX,
                            target: AxisTarget::X,
                            invert: false,
                            scale: 1.0,
                        }),
                        Binding::Axis(AxisBinding::Gamepad {
                            axis: GamepadAxis::RightY,
                            target: AxisTarget::Y,
                            invert: false,
                            scale: 1.0,
                        }),
                    ],
                    deadzone: 0.15,
                    sensitivity: 1.0,
                },
                Action {
                    name: "mouse_look".to_owned(),
                    kind: ActionKind::Delta2D,
                    bindings: vec![
                        Binding::Delta(DeltaBinding::Mouse {
                            axis: MouseAxis::Horizontal,
                            target: AxisTarget::X,
                            invert: false,
                            scale: 0.002,
                        }),
                        Binding::Delta(DeltaBinding::Mouse {
                            axis: MouseAxis::Vertical,
                            target: AxisTarget::Y,
                            invert: true,
                            scale: 0.002,
                        }),
                    ],
                    deadzone: 0.0,
                    sensitivity: 1.0,
                },
                button_action("jump", &["Space"], &[GamepadButton::South]),
                button_action("sprint", &["ShiftLeft"], &[GamepadButton::East]),
                button_action("interact", &["KeyE"], &[GamepadButton::West]),
                button_action("cancel", &["Escape"], &[GamepadButton::Start]),
            ],
        }
    }
}

fn axis_key(key: &str, direction: AxisDirection) -> Binding {
    Binding::Axis(AxisBinding::Keyboard {
        key: KeyboardKey::new(key),
        direction,
    })
}

fn button_action(name: &str, keyboard: &[&str], gamepad: &[GamepadButton]) -> Action {
    let mut bindings = keyboard
        .iter()
        .map(|key| Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new(*key))))
        .collect::<Vec<_>>();
    bindings.extend(
        gamepad
            .iter()
            .map(|button| Binding::Button(ButtonBinding::Gamepad(*button))),
    );
    Action {
        name: name.to_owned(),
        kind: ActionKind::Button,
        bindings,
        deadzone: 0.0,
        sensitivity: 1.0,
    }
}

#[derive(Clone, Debug, Error, PartialEq)]
pub enum InputMapError {
    #[error("input map version {0} is newer than supported version {INPUT_MAP_VERSION}")]
    UnsupportedVersion(u32),
    #[error("action name cannot be empty")]
    EmptyActionName,
    #[error("duplicate action name '{0}'")]
    DuplicateAction(String),
    #[error("action '{action}' has a {binding:?} binding but its kind is {kind:?}")]
    BindingKindMismatch {
        action: String,
        kind: ActionKind,
        binding: Binding,
    },
    #[error("action '{action}' has an invalid deadzone or sensitivity")]
    InvalidTuning { action: String },
    #[error("action '{0}' does not exist")]
    UnknownAction(String),
    #[error("action '{action}' uses unsupported keyboard key '{key}'")]
    InvalidKeyboardKey { action: String, key: String },
    #[error("binding index {index} is out of range for action '{action}'")]
    InvalidBindingIndex { action: String, index: usize },
    #[error("binding conflicts with action(s): {0}")]
    Conflict(String),
}

impl InputMap {
    pub fn action(&self, name: &str) -> Option<&Action> {
        self.actions.iter().find(|action| action.name == name)
    }

    pub fn validate(&self) -> Result<(), InputMapError> {
        if self.version > INPUT_MAP_VERSION {
            return Err(InputMapError::UnsupportedVersion(self.version));
        }
        let mut names = HashSet::new();
        for action in &self.actions {
            if action.name.trim().is_empty() {
                return Err(InputMapError::EmptyActionName);
            }
            if !names.insert(action.name.as_str()) {
                return Err(InputMapError::DuplicateAction(action.name.clone()));
            }
            if !action.deadzone.is_finite()
                || !(0.0..1.0).contains(&action.deadzone)
                || !action.sensitivity.is_finite()
                || action.sensitivity <= 0.0
            {
                return Err(InputMapError::InvalidTuning {
                    action: action.name.clone(),
                });
            }
            let mut controls = HashSet::new();
            for binding in &action.bindings {
                let matches = matches!(
                    (action.kind, binding),
                    (ActionKind::Button, Binding::Button(_))
                        | (ActionKind::Axis2D, Binding::Axis(_))
                        | (ActionKind::Delta2D, Binding::Delta(_))
                );
                if !matches {
                    return Err(InputMapError::BindingKindMismatch {
                        action: action.name.clone(),
                        kind: action.kind,
                        binding: binding.clone(),
                    });
                }
                if let Some(key) = binding_keyboard_key(binding)
                    && !key.is_canonical()
                {
                    return Err(InputMapError::InvalidKeyboardKey {
                        action: action.name.clone(),
                        key: key.as_str().to_owned(),
                    });
                }
                if !controls.insert(binding_control(binding)) {
                    return Err(InputMapError::Conflict(action.name.clone()));
                }
                let conflicts = self.conflicts(&action.name, binding);
                if !conflicts.is_empty() {
                    return Err(InputMapError::Conflict(conflicts.join(", ")));
                }
            }
        }
        Ok(())
    }

    /// Returns actions that already use the same physical control as `binding`.
    pub fn conflicts(&self, action: &str, binding: &Binding) -> Vec<String> {
        let control = binding_control(binding);
        let mut conflicts = self
            .actions
            .iter()
            .filter(|candidate| candidate.name != action)
            .filter(|candidate| {
                candidate
                    .bindings
                    .iter()
                    .any(|existing| binding_control(existing) == control)
            })
            .map(|candidate| candidate.name.clone())
            .collect::<Vec<_>>();
        conflicts.sort();
        conflicts
    }

    /// Replaces one binding and rejects a physical control already used by this or another action.
    pub fn rebind(
        &mut self,
        action: &str,
        binding_index: usize,
        binding: Binding,
    ) -> Result<(), InputMapError> {
        let target = self
            .action(action)
            .ok_or_else(|| InputMapError::UnknownAction(action.to_owned()))?;
        if binding_index >= target.bindings.len() {
            return Err(InputMapError::InvalidBindingIndex {
                action: action.to_owned(),
                index: binding_index,
            });
        }
        let kind_matches = matches!(
            (target.kind, &binding),
            (ActionKind::Button, Binding::Button(_))
                | (ActionKind::Axis2D, Binding::Axis(_))
                | (ActionKind::Delta2D, Binding::Delta(_))
        );
        if !kind_matches {
            return Err(InputMapError::BindingKindMismatch {
                action: action.to_owned(),
                kind: target.kind,
                binding,
            });
        }
        if let Some(key) = binding_keyboard_key(&binding)
            && !key.is_canonical()
        {
            return Err(InputMapError::InvalidKeyboardKey {
                action: action.to_owned(),
                key: key.as_str().to_owned(),
            });
        }
        let duplicate = target.bindings.iter().enumerate().any(|(index, existing)| {
            index != binding_index && binding_control(existing) == binding_control(&binding)
        });
        if duplicate {
            return Err(InputMapError::Conflict(action.to_owned()));
        }
        let conflicts = self.conflicts(action, &binding);
        if !conflicts.is_empty() {
            return Err(InputMapError::Conflict(conflicts.join(", ")));
        }
        self.action_mut(action).expect("action was found").bindings[binding_index] = binding;
        Ok(())
    }

    pub fn remove_binding(
        &mut self,
        action: &str,
        binding_index: usize,
    ) -> Result<Binding, InputMapError> {
        let target = self
            .action_mut(action)
            .ok_or_else(|| InputMapError::UnknownAction(action.to_owned()))?;
        if binding_index >= target.bindings.len() {
            return Err(InputMapError::InvalidBindingIndex {
                action: action.to_owned(),
                index: binding_index,
            });
        }
        Ok(target.bindings.remove(binding_index))
    }

    fn action_mut(&mut self, name: &str) -> Option<&mut Action> {
        self.actions.iter_mut().find(|action| action.name == name)
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum PhysicalControl {
    Keyboard(KeyboardKey),
    MouseButton(MouseButton),
    GamepadButton(GamepadButton),
    GamepadAxis(GamepadAxis),
    MouseAxis(MouseAxis),
}

fn binding_control(binding: &Binding) -> PhysicalControl {
    match binding {
        Binding::Button(ButtonBinding::Keyboard(key)) => PhysicalControl::Keyboard(key.clone()),
        Binding::Button(ButtonBinding::Mouse(button)) => PhysicalControl::MouseButton(*button),
        Binding::Button(ButtonBinding::Gamepad(button)) => PhysicalControl::GamepadButton(*button),
        Binding::Axis(AxisBinding::Keyboard { key, .. }) => PhysicalControl::Keyboard(key.clone()),
        Binding::Axis(AxisBinding::Gamepad { axis, .. }) => PhysicalControl::GamepadAxis(*axis),
        Binding::Delta(DeltaBinding::Mouse { axis, .. }) => PhysicalControl::MouseAxis(*axis),
    }
}

fn binding_keyboard_key(binding: &Binding) -> Option<&KeyboardKey> {
    match binding {
        Binding::Button(ButtonBinding::Keyboard(key)) => Some(key),
        Binding::Axis(AxisBinding::Keyboard { key, .. }) => Some(key),
        Binding::Button(_) | Binding::Axis(_) | Binding::Delta(_) => None,
    }
}

/// Runtime device state. Press/release transitions survive until `advance_frame` is called.
#[derive(Clone, Debug, Default)]
pub struct InputState {
    keyboard: HashSet<KeyboardKey>,
    mouse_buttons: HashSet<MouseButton>,
    gamepad_buttons: HashSet<GamepadButton>,
    previous_keyboard: HashSet<KeyboardKey>,
    previous_mouse_buttons: HashSet<MouseButton>,
    previous_gamepad_buttons: HashSet<GamepadButton>,
    gamepad_axes: HashMap<GamepadAxis, f32>,
    mouse_delta: Vec2,
    mouse_position: Vec2,
    pressed: HashSet<ButtonBinding>,
    released: HashSet<ButtonBinding>,
    last_device: Option<InputDevice>,
}

impl InputState {
    pub fn press_key(&mut self, key: KeyboardKey) {
        self.last_device = Some(InputDevice::Keyboard);
        if self.keyboard.insert(key.clone()) {
            self.pressed.insert(ButtonBinding::Keyboard(key));
        }
    }

    pub fn release_key(&mut self, key: &KeyboardKey) {
        self.last_device = Some(InputDevice::Keyboard);
        if self.keyboard.remove(key) {
            self.released.insert(ButtonBinding::Keyboard(key.clone()));
        }
    }

    pub fn set_mouse_button(&mut self, button: MouseButton, pressed: bool) {
        self.last_device = Some(InputDevice::Mouse);
        let binding = ButtonBinding::Mouse(button);
        if pressed {
            if self.mouse_buttons.insert(button) {
                self.pressed.insert(binding);
            }
        } else if self.mouse_buttons.remove(&button) {
            self.released.insert(binding);
        }
    }

    pub fn set_gamepad_button(&mut self, button: GamepadButton, pressed: bool) {
        self.last_device = Some(InputDevice::Gamepad);
        let binding = ButtonBinding::Gamepad(button);
        if pressed {
            if self.gamepad_buttons.insert(button) {
                self.pressed.insert(binding);
            }
        } else if self.gamepad_buttons.remove(&button) {
            self.released.insert(binding);
        }
    }

    pub fn set_gamepad_axis(&mut self, axis: GamepadAxis, value: f32) {
        self.last_device = Some(InputDevice::Gamepad);
        self.gamepad_axes.insert(axis, value.clamp(-1.0, 1.0));
    }

    pub fn add_mouse_delta(&mut self, delta: Vec2) {
        self.last_device = Some(InputDevice::Mouse);
        self.mouse_delta += delta;
    }

    pub fn set_mouse_position(&mut self, position: Vec2) {
        self.mouse_position = position;
    }

    pub fn advance_frame(&mut self) {
        self.previous_keyboard.clone_from(&self.keyboard);
        self.previous_mouse_buttons.clone_from(&self.mouse_buttons);
        self.previous_gamepad_buttons
            .clone_from(&self.gamepad_buttons);
        self.pressed.clear();
        self.released.clear();
        self.mouse_delta = Vec2::ZERO;
    }

    pub fn clear_held(&mut self) {
        for key in self.keyboard.drain() {
            self.released.insert(ButtonBinding::Keyboard(key));
        }
        for button in self.mouse_buttons.drain() {
            self.released.insert(ButtonBinding::Mouse(button));
        }
        self.clear_gamepad();
        self.pressed.clear();
    }

    pub fn clear_gamepad(&mut self) {
        for button in self.gamepad_buttons.drain() {
            self.released.insert(ButtonBinding::Gamepad(button));
        }
        self.pressed
            .retain(|binding| !matches!(binding, ButtonBinding::Gamepad(_)));
        self.gamepad_axes.clear();
    }

    pub fn keyboard_held(&self, key: &KeyboardKey) -> bool {
        self.keyboard.contains(key)
    }

    pub fn mouse_button_held(&self, button: MouseButton) -> bool {
        self.mouse_buttons.contains(&button)
    }

    pub fn gamepad_button_held(&self, button: GamepadButton) -> bool {
        self.gamepad_buttons.contains(&button)
    }

    pub fn gamepad_axis(&self, axis: GamepadAxis) -> f32 {
        self.gamepad_axes.get(&axis).copied().unwrap_or(0.0)
    }

    pub fn mouse_delta(&self) -> Vec2 {
        self.mouse_delta
    }

    pub fn mouse_position(&self) -> Vec2 {
        self.mouse_position
    }

    pub fn last_device(&self) -> Option<InputDevice> {
        self.last_device
    }

    pub fn action_pressed(&self, map: &InputMap, action: &str) -> bool {
        self.any_button_binding(map, action, |state, binding| {
            state.pressed.contains(binding)
        }) && !self.any_button_binding(map, action, |state, binding| {
            state.button_binding_was_held(binding)
        })
    }

    pub fn action_released(&self, map: &InputMap, action: &str) -> bool {
        self.any_button_binding(map, action, |state, binding| {
            state.released.contains(binding)
        }) && !self.any_button_binding(map, action, |state, binding| {
            state.button_binding_held(binding)
        })
    }

    pub fn action_held(&self, map: &InputMap, action: &str) -> bool {
        self.any_button_binding(map, action, |state, binding| {
            state.button_binding_held(binding)
        })
    }

    fn button_binding_held(&self, binding: &ButtonBinding) -> bool {
        match binding {
            ButtonBinding::Keyboard(key) => self.keyboard.contains(key),
            ButtonBinding::Mouse(button) => self.mouse_buttons.contains(button),
            ButtonBinding::Gamepad(button) => self.gamepad_buttons.contains(button),
        }
    }

    fn button_binding_was_held(&self, binding: &ButtonBinding) -> bool {
        match binding {
            ButtonBinding::Keyboard(key) => self.previous_keyboard.contains(key),
            ButtonBinding::Mouse(button) => self.previous_mouse_buttons.contains(button),
            ButtonBinding::Gamepad(button) => self.previous_gamepad_buttons.contains(button),
        }
    }

    fn any_button_binding(
        &self,
        map: &InputMap,
        action: &str,
        predicate: impl Fn(&Self, &ButtonBinding) -> bool,
    ) -> bool {
        map.action(action)
            .into_iter()
            .flat_map(|action| &action.bindings)
            .filter_map(|binding| match binding {
                Binding::Button(binding) => Some(binding),
                _ => None,
            })
            .any(|binding| predicate(self, binding))
    }

    pub fn action_axis(&self, map: &InputMap, action: &str) -> Vec2 {
        let Some(action) = map.action(action) else {
            return Vec2::ZERO;
        };
        if action.kind != ActionKind::Axis2D {
            return Vec2::ZERO;
        }
        let mut keyboard = Vec2::ZERO;
        let mut gamepad = Vec2::ZERO;
        for binding in &action.bindings {
            let Binding::Axis(binding) = binding else {
                continue;
            };
            match binding {
                AxisBinding::Keyboard { key, direction } => {
                    if self.keyboard.contains(key) {
                        keyboard += direction.vector();
                    }
                }
                AxisBinding::Gamepad {
                    axis,
                    target,
                    invert,
                    scale,
                } => {
                    let mut value = self.gamepad_axis(*axis) * *scale;
                    if *invert {
                        value = -value;
                    }
                    set_axis_component(&mut gamepad, *target, value);
                }
            }
        }
        let gamepad = apply_radial_deadzone(gamepad, action.deadzone);
        ((keyboard + gamepad) * action.sensitivity).clamp_length_max(1.0)
    }

    pub fn action_delta(&self, map: &InputMap, action: &str) -> Vec2 {
        let Some(action) = map.action(action) else {
            return Vec2::ZERO;
        };
        if action.kind != ActionKind::Delta2D {
            return Vec2::ZERO;
        }
        let mut delta = Vec2::ZERO;
        for binding in &action.bindings {
            let Binding::Delta(binding) = binding else {
                continue;
            };
            match binding {
                DeltaBinding::Mouse {
                    axis,
                    target,
                    invert,
                    scale,
                } => {
                    let mut value = match axis {
                        MouseAxis::Horizontal => self.mouse_delta.x,
                        MouseAxis::Vertical => self.mouse_delta.y,
                    } * *scale;
                    if *invert {
                        value = -value;
                    }
                    set_axis_component(&mut delta, *target, value);
                }
            }
        }
        delta * action.sensitivity
    }
}

fn set_axis_component(value: &mut Vec2, target: AxisTarget, component: f32) {
    match target {
        AxisTarget::X => value.x = component,
        AxisTarget::Y => value.y = component,
    }
}

/// Applies a radial deadzone and rescales the remaining range to 0..1.
pub fn apply_radial_deadzone(value: Vec2, deadzone: f32) -> Vec2 {
    let deadzone = deadzone.clamp(0.0, 0.999_999);
    let magnitude = value.length();
    if magnitude <= deadzone {
        return Vec2::ZERO;
    }
    let scaled = ((magnitude - deadzone) / (1.0 - deadzone)).min(1.0);
    value / magnitude * scaled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_map_round_trips_and_legacy_empty_data_gets_defaults() {
        let map = InputMap::default();
        map.validate().unwrap();
        let json = serde_json::to_string(&map).unwrap();
        let loaded: InputMap = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, map);

        let legacy: InputMap = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy, map);
    }

    #[test]
    fn button_actions_are_edge_triggered_and_held() {
        let map = InputMap::default();
        let mut state = InputState::default();
        let space = KeyboardKey::new("Space");
        state.press_key(space.clone());

        assert!(state.action_pressed(&map, "jump"));
        assert!(state.action_held(&map, "jump"));
        state.advance_frame();
        assert!(!state.action_pressed(&map, "jump"));
        assert!(state.action_held(&map, "jump"));

        state.release_key(&space);
        assert!(state.action_released(&map, "jump"));
        assert!(!state.action_held(&map, "jump"));
    }

    #[test]
    fn button_action_edges_are_aggregated_across_controls() {
        let map = InputMap::default();
        let mut state = InputState::default();
        let space = KeyboardKey::new("Space");
        state.press_key(space.clone());

        assert!(state.action_pressed(&map, "jump"));
        assert!(state.action_held(&map, "jump"));
        state.advance_frame();

        state.set_gamepad_button(GamepadButton::South, true);
        assert!(!state.action_pressed(&map, "jump"));
        assert!(state.action_held(&map, "jump"));
        state.advance_frame();

        state.release_key(&space);
        assert!(!state.action_released(&map, "jump"));
        assert!(state.action_held(&map, "jump"));
        state.advance_frame();

        state.set_gamepad_button(GamepadButton::South, false);
        assert!(state.action_released(&map, "jump"));
        assert!(!state.action_held(&map, "jump"));
    }

    #[test]
    fn clearing_held_state_does_not_emit_press_and_release_together() {
        let map = InputMap::default();
        let mut state = InputState::default();
        state.press_key(KeyboardKey::new("Space"));
        state.clear_held();

        assert!(!state.action_pressed(&map, "jump"));
        assert!(state.action_released(&map, "jump"));
        assert!(!state.action_held(&map, "jump"));
    }

    #[test]
    fn axis_actions_support_keyboard_gamepad_and_radial_deadzone() {
        let map = InputMap::default();
        let mut state = InputState::default();
        state.press_key(KeyboardKey::new("KeyW"));
        assert_eq!(state.action_axis(&map, "move"), Vec2::Y);

        state.set_gamepad_axis(GamepadAxis::LeftX, 0.1);
        assert_eq!(state.action_axis(&map, "move").x, 0.0);

        state.release_key(&KeyboardKey::new("KeyW"));
        state.set_gamepad_axis(GamepadAxis::LeftX, 0.5);
        assert!((state.action_axis(&map, "move").x - 0.375).abs() < 0.0001);
    }

    #[test]
    fn positive_gamepad_y_axes_map_up_without_inversion() {
        let map = InputMap::default();
        let mut state = InputState::default();

        state.set_gamepad_axis(GamepadAxis::LeftY, 1.0);
        assert_eq!(state.action_axis(&map, "move"), Vec2::Y);
        state.set_gamepad_axis(GamepadAxis::RightY, 1.0);
        assert_eq!(state.action_axis(&map, "look"), Vec2::Y);
    }

    #[test]
    fn mouse_delta_is_mapped_without_losing_vertical_direction() {
        let map = InputMap::default();
        let mut state = InputState::default();
        state.add_mouse_delta(Vec2::new(10.0, -5.0));
        let delta = state.action_delta(&map, "mouse_look");
        assert!((delta.x - 0.02).abs() < 0.0001);
        assert!((delta.y - 0.01).abs() < 0.0001);
    }

    #[test]
    fn canonical_keyboard_names_are_validated() {
        for name in [
            "KeyW",
            "Digit7",
            "F12",
            "F35",
            "NumpadEnter",
            "ShiftRight",
            "Space",
        ] {
            assert!(KeyboardKey::new(name).is_canonical(), "{name}");
        }
        for name in ["keyw", "Key W", "KeyWrog", "Digit07", "F0", "F36"] {
            assert!(!KeyboardKey::new(name).is_canonical(), "{name}");
        }
    }

    #[test]
    fn invalid_keyboard_names_are_rejected_when_loading_or_rebinding() {
        let mut invalid = InputMap::default();
        invalid
            .action_mut("jump")
            .unwrap()
            .bindings
            .push(Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new(
                "keyw",
            ))));
        assert!(matches!(
            invalid.validate(),
            Err(InputMapError::InvalidKeyboardKey { .. })
        ));

        let mut map = InputMap::default();
        let jump = map.action("jump").unwrap();
        let space_index = jump
            .bindings
            .iter()
            .position(|binding| {
                matches!(
                    binding,
                    Binding::Button(ButtonBinding::Keyboard(key)) if key.as_str() == "Space"
                )
            })
            .unwrap();
        assert!(matches!(
            map.rebind(
                "jump",
                space_index,
                Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new("Key W"))),
            ),
            Err(InputMapError::InvalidKeyboardKey { .. })
        ));
    }

    #[test]
    fn validation_rejects_duplicate_and_cross_action_bindings() {
        let mut duplicate = InputMap::default();
        duplicate
            .action_mut("jump")
            .unwrap()
            .bindings
            .push(Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new(
                "Space",
            ))));
        assert!(matches!(
            duplicate.validate(),
            Err(InputMapError::Conflict(_))
        ));

        let mut cross_action = InputMap::default();
        cross_action
            .action_mut("cancel")
            .unwrap()
            .bindings
            .push(Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new(
                "Space",
            ))));
        assert!(matches!(
            cross_action.validate(),
            Err(InputMapError::Conflict(_))
        ));
    }

    #[test]
    fn rebinding_rejects_conflicts_and_replaces_the_selected_binding() {
        let mut map = InputMap::default();
        let jump = map.action("jump").unwrap();
        let space_index = jump
            .bindings
            .iter()
            .position(|binding| {
                matches!(
                    binding,
                    Binding::Button(ButtonBinding::Keyboard(key)) if key.as_str() == "Space"
                )
            })
            .unwrap();

        let conflict = map.rebind(
            "jump",
            space_index,
            Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new("KeyW"))),
        );
        assert!(matches!(conflict, Err(InputMapError::Conflict(_))));

        let duplicate = map.rebind(
            "jump",
            space_index,
            Binding::Button(ButtonBinding::Gamepad(GamepadButton::South)),
        );
        assert!(matches!(duplicate, Err(InputMapError::Conflict(_))));

        map.rebind(
            "jump",
            space_index,
            Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new("KeyF"))),
        )
        .unwrap();
        let mut state = InputState::default();
        state.press_key(KeyboardKey::new("KeyF"));
        assert!(state.action_pressed(&map, "jump"));
    }
}
