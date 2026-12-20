//! Central registry and execution path for editor commands.

use crate::state::{
    EditorModal, EditorState, LogLevel, NewEntityKind, PendingConfirm, PlayMode, SettingsTab,
    TransformTool,
};
use egui::{Context, Key, KeyboardShortcut, Modifiers};
use std::path::PathBuf;
use vela_core::{BottomDockTab, InspectorDockTab};
use vela_scene::WorldEnvironment;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    CommandPalette,
    NewProject,
    OpenProject,
    SaveScene,
    NewScene,
    SetMainScene,
    OpenRecentProject,
    OpenSettings,
    CloseEditor,
    ImportAsset,
    RescanAssetDatabase,
    OpenSelectedAsset,
    Undo,
    Redo,
    DuplicateSelected,
    DeleteSelected,
    RenameSelected,
    FocusSelected,
    AddEmpty,
    AddCube,
    AddPlane,
    AddCamera,
    AddLight,
    AddTerrain,
    ScatterTerrainRocks,
    ScatterTerrainTrees,
    MakePrefab,
    ErodeTerrain,
    TransformMove,
    TransformRotate,
    TransformScale,
    TransformSculpt,
    ToggleHierarchy,
    ToggleInspector,
    ToggleBottomPanel,
    ToggleStatusBar,
    ResetLayout,
    SelectAssetsTab,
    SelectConsoleTab,
    SelectProfilerTab,
    SelectAnimationTab,
    SelectScriptTab,
    SelectDebuggerTab,
    SelectRendersTab,
    InspectorObject,
    InspectorWorld,
    PlayStart,
    PlayPause,
    PlayResume,
    PlayStop,
    ToggleDarkTheme,
    OpenMcpSettings,
    ResetWorld,
    Welcome,
    QuickStart,
    About,
    Basic3DStarter,
}

/// Every command ID, used by tests to prove the registry is exhaustive and stable.
#[cfg(test)]
pub const ALL_COMMAND_IDS: &[CommandId] = &[
    CommandId::CommandPalette,
    CommandId::NewProject,
    CommandId::OpenProject,
    CommandId::SaveScene,
    CommandId::NewScene,
    CommandId::SetMainScene,
    CommandId::OpenRecentProject,
    CommandId::OpenSettings,
    CommandId::CloseEditor,
    CommandId::ImportAsset,
    CommandId::RescanAssetDatabase,
    CommandId::OpenSelectedAsset,
    CommandId::Undo,
    CommandId::Redo,
    CommandId::DuplicateSelected,
    CommandId::DeleteSelected,
    CommandId::RenameSelected,
    CommandId::FocusSelected,
    CommandId::AddEmpty,
    CommandId::AddCube,
    CommandId::AddPlane,
    CommandId::AddCamera,
    CommandId::AddLight,
    CommandId::AddTerrain,
    CommandId::ScatterTerrainRocks,
    CommandId::ScatterTerrainTrees,
    CommandId::MakePrefab,
    CommandId::ErodeTerrain,
    CommandId::TransformMove,
    CommandId::TransformRotate,
    CommandId::TransformScale,
    CommandId::TransformSculpt,
    CommandId::ToggleHierarchy,
    CommandId::ToggleInspector,
    CommandId::ToggleBottomPanel,
    CommandId::ToggleStatusBar,
    CommandId::ResetLayout,
    CommandId::SelectAssetsTab,
    CommandId::SelectConsoleTab,
    CommandId::SelectProfilerTab,
    CommandId::SelectAnimationTab,
    CommandId::SelectScriptTab,
    CommandId::SelectDebuggerTab,
    CommandId::SelectRendersTab,
    CommandId::InspectorObject,
    CommandId::InspectorWorld,
    CommandId::PlayStart,
    CommandId::PlayPause,
    CommandId::PlayResume,
    CommandId::PlayStop,
    CommandId::ToggleDarkTheme,
    CommandId::OpenMcpSettings,
    CommandId::ResetWorld,
    CommandId::Welcome,
    CommandId::QuickStart,
    CommandId::About,
    CommandId::Basic3DStarter,
];

impl CommandId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CommandPalette => "editor.command_palette",
            Self::NewProject => "file.new_project",
            Self::OpenProject => "file.open_project",
            Self::SaveScene => "file.save_scene",
            Self::NewScene => "file.new_scene",
            Self::SetMainScene => "file.set_main_scene",
            Self::OpenRecentProject => "file.open_recent_project",
            Self::OpenSettings => "file.open_settings",
            Self::CloseEditor => "file.close_editor",
            Self::ImportAsset => "assets.import",
            Self::RescanAssetDatabase => "assets.rescan",
            Self::OpenSelectedAsset => "assets.open_selected",
            Self::Undo => "edit.undo",
            Self::Redo => "edit.redo",
            Self::DuplicateSelected => "edit.duplicate_selected",
            Self::DeleteSelected => "edit.delete_selected",
            Self::RenameSelected => "edit.rename_selected",
            Self::FocusSelected => "edit.focus_selected",
            Self::AddEmpty => "entity.add_empty",
            Self::AddCube => "entity.add_cube",
            Self::AddPlane => "entity.add_plane",
            Self::AddCamera => "entity.add_camera",
            Self::AddLight => "entity.add_light",
            Self::AddTerrain => "entity.add_terrain",
            Self::ScatterTerrainRocks => "entity.scatter_terrain_rocks",
            Self::ScatterTerrainTrees => "entity.scatter_terrain_trees",
            Self::MakePrefab => "entity.make_prefab",
            Self::ErodeTerrain => "terrain.erode",
            Self::TransformMove => "transform.move",
            Self::TransformRotate => "transform.rotate",
            Self::TransformScale => "transform.scale",
            Self::TransformSculpt => "transform.sculpt",
            Self::ToggleHierarchy => "view.toggle_hierarchy",
            Self::ToggleInspector => "view.toggle_inspector",
            Self::ToggleBottomPanel => "view.toggle_bottom_panel",
            Self::ToggleStatusBar => "view.toggle_status_bar",
            Self::ResetLayout => "view.reset_workspace_layout",
            Self::SelectAssetsTab => "view.select_assets_tab",
            Self::SelectConsoleTab => "view.select_console_tab",
            Self::SelectProfilerTab => "view.select_profiler_tab",
            Self::SelectAnimationTab => "view.select_animation_tab",
            Self::SelectScriptTab => "view.select_script_tab",
            Self::SelectDebuggerTab => "view.select_debugger_tab",
            Self::SelectRendersTab => "view.select_renders_tab",
            Self::InspectorObject => "inspector.select_object_tab",
            Self::InspectorWorld => "inspector.select_world_tab",
            Self::PlayStart => "play.start",
            Self::PlayPause => "play.pause",
            Self::PlayResume => "play.resume",
            Self::PlayStop => "play.stop",
            Self::ToggleDarkTheme => "editor.toggle_dark_theme",
            Self::OpenMcpSettings => "editor.open_mcp_settings",
            Self::ResetWorld => "world.reset_to_daylight",
            Self::Welcome => "help.welcome",
            Self::QuickStart => "help.quick_start",
            Self::About => "help.about",
            Self::Basic3DStarter => "template.basic_3d_starter",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandCategory {
    File,
    Edit,
    Assets,
    Entity,
    Transform,
    View,
    Inspector,
    Play,
    Editor,
    World,
    Help,
    Template,
}

impl CommandCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Edit => "Edit",
            Self::Assets => "Assets",
            Self::Entity => "Entity",
            Self::Transform => "Transform",
            Self::View => "View",
            Self::Inspector => "Inspector",
            Self::Play => "Play",
            Self::Editor => "Editor",
            Self::World => "World",
            Self::Help => "Help",
            Self::Template => "Template",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CommandShortcut {
    pub shortcut: KeyboardShortcut,
    pub allow_in_text_input: bool,
}

pub struct CommandSpec {
    pub id: CommandId,
    pub title: &'static str,
    pub category: CommandCategory,
    pub shortcuts: &'static [CommandShortcut],
    pub show_in_palette: bool,
    pub is_enabled: fn(&EditorState) -> bool,
}

const COMMAND_PALETTE_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::COMMAND, Key::K),
    allow_in_text_input: true,
};
const SAVE_SCENE_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::COMMAND, Key::S),
    allow_in_text_input: true,
};
const DUPLICATE_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::COMMAND, Key::D),
    allow_in_text_input: false,
};
const UNDO_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::COMMAND, Key::Z),
    allow_in_text_input: false,
};
const REDO_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::COMMAND, Key::Y),
    allow_in_text_input: false,
};
const REDO_SHIFT_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z),
    allow_in_text_input: false,
};
const DELETE_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::Delete),
    allow_in_text_input: false,
};
const FOCUS_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::F),
    allow_in_text_input: false,
};
const RENAME_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::F2),
    allow_in_text_input: false,
};
const MOVE_TOOL_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::W),
    allow_in_text_input: false,
};
const ROTATE_TOOL_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::E),
    allow_in_text_input: false,
};
const SCALE_TOOL_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::R),
    allow_in_text_input: false,
};
const ASSETS_TAB_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::CTRL, Key::Num1),
    allow_in_text_input: false,
};
const CONSOLE_TAB_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::CTRL, Key::Num2),
    allow_in_text_input: false,
};
const PROFILER_TAB_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::CTRL, Key::Num3),
    allow_in_text_input: false,
};
const ANIMATION_TAB_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::CTRL, Key::Num4),
    allow_in_text_input: false,
};
const SCRIPT_TAB_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::CTRL, Key::Num5),
    allow_in_text_input: false,
};
const RESCAN_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::CTRL, Key::R),
    allow_in_text_input: false,
};
const PLAY_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::F6),
    allow_in_text_input: false,
};
const STOP_SHORTCUT: CommandShortcut = CommandShortcut {
    shortcut: KeyboardShortcut::new(Modifiers::NONE, Key::F8),
    allow_in_text_input: false,
};

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: CommandId::CommandPalette,
        title: "Command Palette",
        category: CommandCategory::Editor,
        shortcuts: &[COMMAND_PALETTE_SHORTCUT],
        show_in_palette: false,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::NewProject,
        title: "New Project",
        category: CommandCategory::File,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::OpenProject,
        title: "Open Project",
        category: CommandCategory::File,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SaveScene,
        title: "Save Scene",
        category: CommandCategory::File,
        shortcuts: &[SAVE_SCENE_SHORTCUT],
        show_in_palette: true,
        is_enabled: project_save_enabled,
    },
    CommandSpec {
        id: CommandId::NewScene,
        title: "New Scene",
        category: CommandCategory::File,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: new_scene_enabled,
    },
    CommandSpec {
        id: CommandId::SetMainScene,
        title: "Set as Startup Scene",
        category: CommandCategory::File,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: main_scene_enabled,
    },
    CommandSpec {
        id: CommandId::OpenRecentProject,
        title: "Open Recent Project",
        category: CommandCategory::File,
        shortcuts: &[],
        show_in_palette: false,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::OpenSettings,
        title: "Editor Settings",
        category: CommandCategory::File,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::CloseEditor,
        title: "Close Editor",
        category: CommandCategory::File,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::ImportAsset,
        title: "Import Asset",
        category: CommandCategory::Assets,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: asset_import_enabled,
    },
    CommandSpec {
        id: CommandId::RescanAssetDatabase,
        title: "Rescan Project Files",
        category: CommandCategory::Assets,
        shortcuts: &[RESCAN_SHORTCUT],
        show_in_palette: true,
        is_enabled: project_save_enabled,
    },
    CommandSpec {
        id: CommandId::OpenSelectedAsset,
        title: "Open Selected Asset",
        category: CommandCategory::Assets,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: asset_selection_enabled,
    },
    CommandSpec {
        id: CommandId::Undo,
        title: "Undo",
        category: CommandCategory::Edit,
        shortcuts: &[UNDO_SHORTCUT],
        show_in_palette: true,
        is_enabled: undo_enabled,
    },
    CommandSpec {
        id: CommandId::Redo,
        title: "Redo",
        category: CommandCategory::Edit,
        shortcuts: &[REDO_SHORTCUT, REDO_SHIFT_SHORTCUT],
        show_in_palette: true,
        is_enabled: redo_enabled,
    },
    CommandSpec {
        id: CommandId::DuplicateSelected,
        title: "Duplicate Selected",
        category: CommandCategory::Edit,
        shortcuts: &[DUPLICATE_SHORTCUT],
        show_in_palette: true,
        is_enabled: selection_enabled,
    },
    CommandSpec {
        id: CommandId::DeleteSelected,
        title: "Delete Selected",
        category: CommandCategory::Edit,
        shortcuts: &[DELETE_SHORTCUT],
        show_in_palette: true,
        is_enabled: selection_enabled,
    },
    CommandSpec {
        id: CommandId::RenameSelected,
        title: "Rename Selected",
        category: CommandCategory::Edit,
        shortcuts: &[RENAME_SHORTCUT],
        show_in_palette: true,
        is_enabled: selection_enabled,
    },
    CommandSpec {
        id: CommandId::FocusSelected,
        title: "Focus Selected",
        category: CommandCategory::Edit,
        shortcuts: &[FOCUS_SHORTCUT],
        show_in_palette: true,
        is_enabled: selection_enabled,
    },
    CommandSpec {
        id: CommandId::AddEmpty,
        title: "Add Empty Object",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::AddCube,
        title: "Add Cube",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::AddPlane,
        title: "Add Plane",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::AddCamera,
        title: "Add Camera",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::AddLight,
        title: "Add Light",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::AddTerrain,
        title: "Add Terrain Island",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::ScatterTerrainRocks,
        title: "Scatter Rocks on Terrain",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: terrain_selection_enabled,
    },
    CommandSpec {
        id: CommandId::ScatterTerrainTrees,
        title: "Scatter Trees on Terrain",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: terrain_selection_enabled,
    },
    CommandSpec {
        id: CommandId::MakePrefab,
        title: "Make Prefab from Selection",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: selection_enabled,
    },
    CommandSpec {
        id: CommandId::ErodeTerrain,
        title: "Erode Terrain",
        category: CommandCategory::Entity,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: terrain_selection_enabled,
    },
    CommandSpec {
        id: CommandId::TransformMove,
        title: "Move Tool",
        category: CommandCategory::Transform,
        shortcuts: &[MOVE_TOOL_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::TransformRotate,
        title: "Rotate Tool",
        category: CommandCategory::Transform,
        shortcuts: &[ROTATE_TOOL_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::TransformScale,
        title: "Scale Tool",
        category: CommandCategory::Transform,
        shortcuts: &[SCALE_TOOL_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::TransformSculpt,
        title: "Sculpt Tool",
        category: CommandCategory::Transform,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::ToggleHierarchy,
        title: "Toggle Hierarchy Panel",
        category: CommandCategory::View,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::ToggleInspector,
        title: "Toggle Inspector Panel",
        category: CommandCategory::View,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::ToggleBottomPanel,
        title: "Toggle Bottom Panel",
        category: CommandCategory::View,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::ToggleStatusBar,
        title: "Toggle Status Bar",
        category: CommandCategory::View,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        // UI_SPEC §1.7: category Editor (View menu + palette +
        // Settings → Interface all run this one command). No shortcut:
        // §11.1's locked map and §11.2's proposed additions assign
        // none to Reset Workspace Layout, so none is invented here.
        // Executing it arms the §1.7 confirm modal; confirming runs
        // `EditorState::reset_workspace_layout`.
        id: CommandId::ResetLayout,
        title: "Reset Workspace Layout",
        category: CommandCategory::Editor,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SelectAssetsTab,
        title: "Select Assets Tab",
        category: CommandCategory::View,
        shortcuts: &[ASSETS_TAB_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SelectConsoleTab,
        title: "Select Console Tab",
        category: CommandCategory::View,
        shortcuts: &[CONSOLE_TAB_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SelectProfilerTab,
        title: "Select Profiler Tab",
        category: CommandCategory::View,
        shortcuts: &[PROFILER_TAB_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SelectAnimationTab,
        title: "Select Animation Tab",
        category: CommandCategory::View,
        shortcuts: &[ANIMATION_TAB_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SelectScriptTab,
        title: "Select Script Tab",
        category: CommandCategory::View,
        shortcuts: &[SCRIPT_TAB_SHORTCUT],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SelectDebuggerTab,
        title: "Select Debugger Tab",
        category: CommandCategory::View,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::SelectRendersTab,
        title: "Select Renders Tab",
        category: CommandCategory::View,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::InspectorObject,
        title: "Select Object Inspector Tab",
        category: CommandCategory::Inspector,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::InspectorWorld,
        title: "Select World Inspector Tab",
        category: CommandCategory::Inspector,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::PlayStart,
        title: "Start Play Preview",
        category: CommandCategory::Play,
        shortcuts: &[PLAY_SHORTCUT],
        show_in_palette: true,
        is_enabled: play_start_enabled,
    },
    CommandSpec {
        id: CommandId::PlayPause,
        title: "Pause Play Preview",
        category: CommandCategory::Play,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: play_pause_enabled,
    },
    CommandSpec {
        id: CommandId::PlayResume,
        title: "Resume Play Preview",
        category: CommandCategory::Play,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: play_resume_enabled,
    },
    CommandSpec {
        id: CommandId::PlayStop,
        title: "Stop Play Preview",
        category: CommandCategory::Play,
        shortcuts: &[STOP_SHORTCUT],
        show_in_palette: true,
        is_enabled: play_stop_enabled,
    },
    CommandSpec {
        id: CommandId::ToggleDarkTheme,
        title: "Toggle Dark Theme",
        category: CommandCategory::Editor,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::OpenMcpSettings,
        title: "Open AI & Automation Settings",
        category: CommandCategory::Editor,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::ResetWorld,
        title: "Reset World to Daylight",
        category: CommandCategory::World,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::Welcome,
        title: "Welcome to CUBES",
        category: CommandCategory::Help,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
    CommandSpec {
        id: CommandId::QuickStart,
        title: "Quick Start",
        category: CommandCategory::Help,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::About,
        title: "About CUBES",
        category: CommandCategory::Help,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: always_enabled,
    },
    CommandSpec {
        id: CommandId::Basic3DStarter,
        title: "Basic 3D Starter Template",
        category: CommandCategory::Template,
        shortcuts: &[],
        show_in_palette: true,
        is_enabled: editing_enabled,
    },
];

#[derive(Clone, Debug)]
pub struct CommandRequest {
    pub id: CommandId,
    pub argument: Option<PathBuf>,
}

impl CommandRequest {
    pub fn new(id: CommandId) -> Self {
        Self { id, argument: None }
    }

    pub fn with_path(id: CommandId, path: PathBuf) -> Self {
        Self {
            id,
            argument: Some(path),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    Executed,
    Unavailable,
    Failed(String),
}

impl CommandOutcome {
    pub fn executed(self) -> bool {
        self == Self::Executed
    }
}

pub fn spec(id: CommandId) -> &'static CommandSpec {
    COMMANDS
        .iter()
        .find(|command| command.id == id)
        .expect("command IDs must have a registry entry")
}

pub fn is_enabled(id: CommandId, state: &EditorState) -> bool {
    (spec(id).is_enabled)(state)
}

pub fn execute(
    request: CommandRequest,
    state: &mut EditorState,
    context: &Context,
) -> CommandOutcome {
    if !is_enabled(request.id, state) {
        return CommandOutcome::Unavailable;
    }

    let outcome = match request.id {
        CommandId::CommandPalette => {
            if state.command_palette_open {
                state.close_command_palette();
            } else {
                state.open_command_palette();
            }
            CommandOutcome::Executed
        }
        CommandId::NewProject => {
            state.modal = EditorModal::NewProject;
            CommandOutcome::Executed
        }
        CommandId::OpenProject => {
            state.modal = EditorModal::OpenProject;
            CommandOutcome::Executed
        }
        CommandId::SaveScene => match state.save_scene() {
            Ok(()) => CommandOutcome::Executed,
            Err(error) => CommandOutcome::Failed(error.to_string()),
        },
        CommandId::NewScene => match state.new_scene("Untitled") {
            Ok(path) => {
                state.log(LogLevel::Info, format!("Created scene '{path}'"));
                CommandOutcome::Executed
            }
            Err(error) => CommandOutcome::Failed(error),
        },
        CommandId::SetMainScene => match state.set_main_scene() {
            Ok(_) => CommandOutcome::Executed,
            Err(error) => CommandOutcome::Failed(error),
        },
        CommandId::OpenRecentProject => match request.argument {
            Some(path) => match state.open_project(&path) {
                Ok(()) => CommandOutcome::Executed,
                Err(error) => CommandOutcome::Failed(error.to_string()),
            },
            None => CommandOutcome::Failed("No recent project path was provided".to_owned()),
        },
        CommandId::OpenSettings => {
            state.open_settings();
            CommandOutcome::Executed
        }
        CommandId::CloseEditor => {
            state.close_requested = true;
            context.send_viewport_cmd(egui::ViewportCommand::Close);
            CommandOutcome::Executed
        }
        CommandId::ImportAsset => {
            let source = PathBuf::from(&state.asset_import_path);
            match state.import_asset(&source) {
                Ok(_) => CommandOutcome::Executed,
                Err(error) => CommandOutcome::Failed(error.to_string()),
            }
        }
        CommandId::RescanAssetDatabase => match state.refresh_asset_database() {
            Ok(summary) => {
                state.log(LogLevel::Info, summary);
                CommandOutcome::Executed
            }
            Err(error) => CommandOutcome::Failed(error.to_string()),
        },
        CommandId::OpenSelectedAsset => match state.open_selected_asset() {
            Ok(message) => {
                state.log(LogLevel::Info, message);
                CommandOutcome::Executed
            }
            Err(error) => CommandOutcome::Failed(error.to_string()),
        },
        CommandId::Undo => {
            if state.undo() {
                CommandOutcome::Executed
            } else {
                CommandOutcome::Unavailable
            }
        }
        CommandId::Redo => {
            if state.redo() {
                CommandOutcome::Executed
            } else {
                CommandOutcome::Unavailable
            }
        }
        CommandId::DuplicateSelected => {
            state.duplicate_selected();
            CommandOutcome::Executed
        }
        CommandId::DeleteSelected => {
            state.delete_selected();
            CommandOutcome::Executed
        }
        CommandId::RenameSelected => {
            if let Some(id) = state.selected {
                state.rename_target = Some(id);
                state.rename_buffer = state
                    .scene
                    .entity(id)
                    .map(|entity| entity.name.clone())
                    .unwrap_or_default();
                CommandOutcome::Executed
            } else {
                CommandOutcome::Unavailable
            }
        }
        CommandId::FocusSelected => {
            state.focus_selected();
            CommandOutcome::Executed
        }
        CommandId::AddEmpty => {
            state.add_entity(NewEntityKind::Empty);
            CommandOutcome::Executed
        }
        CommandId::AddCube => {
            state.add_entity(NewEntityKind::Cube);
            CommandOutcome::Executed
        }
        CommandId::AddPlane => {
            state.add_entity(NewEntityKind::Plane);
            CommandOutcome::Executed
        }
        CommandId::AddCamera => {
            state.add_entity(NewEntityKind::Camera);
            CommandOutcome::Executed
        }
        CommandId::AddLight => {
            state.add_entity(NewEntityKind::Light);
            CommandOutcome::Executed
        }
        CommandId::AddTerrain => {
            state.add_entity(NewEntityKind::Terrain);
            CommandOutcome::Executed
        }
        CommandId::ScatterTerrainRocks => {
            if state.scatter_rocks_on_selected_terrain(24, 1337) > 0 {
                CommandOutcome::Executed
            } else {
                CommandOutcome::Unavailable
            }
        }
        CommandId::ScatterTerrainTrees => {
            if state.scatter_trees_on_selected_terrain(24, 1337) > 0 {
                CommandOutcome::Executed
            } else {
                CommandOutcome::Unavailable
            }
        }
        CommandId::MakePrefab => {
            if state.make_prefab_from_selection().is_some() {
                CommandOutcome::Executed
            } else {
                CommandOutcome::Unavailable
            }
        }
        CommandId::ErodeTerrain => {
            if state.erode_selected_terrain() {
                CommandOutcome::Executed
            } else {
                CommandOutcome::Unavailable
            }
        }
        CommandId::TransformMove => {
            state.transform_tool = TransformTool::Translate;
            CommandOutcome::Executed
        }
        CommandId::TransformRotate => {
            state.transform_tool = TransformTool::Rotate;
            CommandOutcome::Executed
        }
        CommandId::TransformScale => {
            state.transform_tool = TransformTool::Scale;
            CommandOutcome::Executed
        }
        CommandId::TransformSculpt => {
            state.transform_tool = TransformTool::Sculpt;
            CommandOutcome::Executed
        }
        CommandId::ToggleHierarchy => {
            let visible = !state.preferences.show_hierarchy;
            state.set_hierarchy_visible(visible);
            CommandOutcome::Executed
        }
        CommandId::ToggleInspector => {
            let visible = !state.preferences.show_inspector;
            state.set_inspector_visible(visible);
            CommandOutcome::Executed
        }
        CommandId::ToggleBottomPanel => {
            let visible = !state.preferences.show_bottom_panel;
            state.set_bottom_panel_visible(visible);
            CommandOutcome::Executed
        }
        CommandId::ToggleStatusBar => {
            let visible = !state.preferences.show_status_bar;
            state.set_status_bar_visible(visible);
            CommandOutcome::Executed
        }
        CommandId::ResetLayout => {
            state.request_confirm(PendingConfirm::reset_layout());
            CommandOutcome::Executed
        }
        CommandId::SelectAssetsTab => {
            state.set_bottom_tab(BottomDockTab::Assets);
            CommandOutcome::Executed
        }
        CommandId::SelectConsoleTab => {
            state.set_bottom_tab(BottomDockTab::Console);
            CommandOutcome::Executed
        }
        CommandId::SelectProfilerTab => {
            state.set_bottom_tab(BottomDockTab::Profiler);
            CommandOutcome::Executed
        }
        CommandId::SelectAnimationTab => {
            state.set_bottom_tab(BottomDockTab::Animation);
            CommandOutcome::Executed
        }
        CommandId::SelectScriptTab => {
            state.set_bottom_tab(BottomDockTab::Script);
            CommandOutcome::Executed
        }
        CommandId::SelectDebuggerTab => {
            state.set_bottom_tab(BottomDockTab::Debugger);
            CommandOutcome::Executed
        }
        CommandId::SelectRendersTab => {
            state.set_bottom_tab(BottomDockTab::Renders);
            CommandOutcome::Executed
        }
        CommandId::InspectorObject => {
            state.set_inspector_tab(InspectorDockTab::Object);
            CommandOutcome::Executed
        }
        CommandId::InspectorWorld => {
            state.set_inspector_tab(InspectorDockTab::World);
            CommandOutcome::Executed
        }
        CommandId::PlayStart => {
            state.set_play_mode(PlayMode::Playing);
            CommandOutcome::Executed
        }
        CommandId::PlayPause => {
            state.set_play_mode(PlayMode::Paused);
            CommandOutcome::Executed
        }
        CommandId::PlayResume => {
            state.set_play_mode(PlayMode::Playing);
            CommandOutcome::Executed
        }
        CommandId::PlayStop => {
            state.set_play_mode(PlayMode::Editing);
            CommandOutcome::Executed
        }
        CommandId::ToggleDarkTheme => {
            state.toggle_dark_theme();
            CommandOutcome::Executed
        }
        CommandId::OpenMcpSettings => {
            state.open_settings();
            state.settings_tab = SettingsTab::Mcp;
            CommandOutcome::Executed
        }
        CommandId::ResetWorld => {
            state.set_environment(WorldEnvironment::default());
            CommandOutcome::Executed
        }
        CommandId::Welcome => {
            state.show_welcome = true;
            CommandOutcome::Executed
        }
        CommandId::QuickStart => {
            state.show_help = true;
            CommandOutcome::Executed
        }
        CommandId::About => {
            state.show_about = true;
            CommandOutcome::Executed
        }
        CommandId::Basic3DStarter => {
            state.start_starter_template();
            CommandOutcome::Executed
        }
    };

    if let CommandOutcome::Failed(message) = &outcome {
        state.log(LogLevel::Error, message.clone());
    }
    outcome
}

pub fn palette_commands(query: &str) -> Vec<&'static CommandSpec> {
    COMMANDS
        .iter()
        .filter(|command| command.show_in_palette && matches_query(command, query))
        .collect()
}

pub fn matches_query(command: &CommandSpec, query: &str) -> bool {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {}",
        command.title.to_ascii_lowercase(),
        command.category.as_str().to_ascii_lowercase(),
        command.id.as_str().to_ascii_lowercase()
    );
    query.split_whitespace().all(|term| haystack.contains(term))
}

pub fn handle_shortcuts(context: &Context, state: &mut EditorState) -> bool {
    // True modals block editor input (UI_SPEC §1.2 rule 7): while a
    // project modal or a generic confirm is up, no accelerator fires —
    // not even the palette toggle. Esc is not a command shortcut; the
    // §1.6 dismissal stack in `ui.rs` owns it.
    if state.input_capture
        || state.rename_target.is_some()
        || state.modal != EditorModal::None
        || state.pending_confirm.is_some()
    {
        return false;
    }
    let wants_keyboard_input = context.egui_wants_keyboard_input();
    // Godot gives the 3D viewport priority while the mouse hovers it: W/A/S/D/Q/E fly the
    // camera, so the W/E/R transform-tool shortcuts yield until the pointer leaves the
    // viewport. The toolbar buttons remain available for switching tools.
    let viewport_has_pointer = context
        .input(|input| input.pointer.latest_pos())
        .is_some_and(|p| {
            p.x >= state.viewport_rect.min.x
                && p.x <= state.viewport_rect.max.x
                && p.y >= state.viewport_rect.min.y
                && p.y <= state.viewport_rect.max.y
        });
    for command in COMMANDS {
        if viewport_has_pointer
            && matches!(
                command.id,
                CommandId::TransformMove | CommandId::TransformRotate | CommandId::TransformScale
            )
        {
            continue;
        }
        for accelerator in command.shortcuts {
            if !accelerator.allow_in_text_input && wants_keyboard_input {
                continue;
            }
            let matches = context.input_mut(|input| {
                let matches = shortcut_matches(
                    &accelerator.shortcut,
                    &input.modifiers,
                    input.key_pressed(accelerator.shortcut.logical_key),
                );
                if matches {
                    // Consume the key so a focused text field cannot also act on it. egui
                    // maps Ctrl+K to "delete to end of paragraph", so leaving the key
                    // unconsumed would silently edit text while opening the palette.
                    input.consume_key(
                        accelerator.shortcut.modifiers,
                        accelerator.shortcut.logical_key,
                    );
                }
                matches
            });
            if matches {
                return execute(CommandRequest::new(command.id), state, context).executed();
            }
        }
    }
    false
}

pub fn shortcut_matches(
    shortcut: &KeyboardShortcut,
    modifiers: &Modifiers,
    key_pressed: bool,
) -> bool {
    key_pressed && modifiers.matches_exact(shortcut.modifiers)
}

fn always_enabled(_: &EditorState) -> bool {
    true
}

fn editing_enabled(state: &EditorState) -> bool {
    state.play_mode == PlayMode::Editing
}

fn new_scene_enabled(state: &EditorState) -> bool {
    project_save_enabled(state) && !state.dirty
}

fn main_scene_enabled(state: &EditorState) -> bool {
    project_save_enabled(state) && state.current_scene_path.is_some()
}

fn project_save_enabled(state: &EditorState) -> bool {
    editing_enabled(state) && state.project.is_some()
}

fn asset_import_enabled(state: &EditorState) -> bool {
    editing_enabled(state) && state.project.is_some() && !state.asset_import_path.trim().is_empty()
}

fn asset_selection_enabled(state: &EditorState) -> bool {
    editing_enabled(state) && state.selected_asset.is_some()
}

fn undo_enabled(state: &EditorState) -> bool {
    editing_enabled(state) && state.can_undo()
}

fn redo_enabled(state: &EditorState) -> bool {
    editing_enabled(state) && state.can_redo()
}

fn selection_enabled(state: &EditorState) -> bool {
    editing_enabled(state) && !state.selected_ids.is_empty()
}

fn terrain_selection_enabled(state: &EditorState) -> bool {
    if !editing_enabled(state) {
        return false;
    }
    let Some(id) = state.selected else {
        return false;
    };
    matches!(
        state
            .scene
            .entity(id)
            .ok()
            .and_then(|entity| entity.components.get(&vela_scene::ComponentKind::Mesh)),
        Some(vela_scene::Component::Mesh(mesh))
            if mesh.primitive == vela_scene::PrimitiveKind::Terrain
    )
}

fn play_start_enabled(state: &EditorState) -> bool {
    state.play_mode == PlayMode::Editing
}

fn play_pause_enabled(state: &EditorState) -> bool {
    state.play_mode == PlayMode::Playing
}

fn play_resume_enabled(state: &EditorState) -> bool {
    state.play_mode == PlayMode::Paused
}

fn play_stop_enabled(state: &EditorState) -> bool {
    state.play_mode != PlayMode::Editing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::EditorModal;

    #[test]
    fn registry_ids_and_shortcuts_are_unique_and_stable() {
        let mut ids = std::collections::HashSet::new();
        let mut strings = std::collections::HashSet::new();
        let mut shortcut_owners = std::collections::HashMap::new();
        for command in COMMANDS {
            assert!(ids.insert(command.id));
            assert!(strings.insert(command.id.as_str()));
            assert!(!command.title.is_empty());
            assert!(!command.id.as_str().contains(char::is_whitespace));
            for accelerator in command.shortcuts {
                if let Some(owner) = shortcut_owners.insert(accelerator.shortcut, command.id) {
                    panic!(
                        "shortcut conflict: {owner:?} and {:?} share an accelerator",
                        command.id
                    );
                }
            }
        }
    }

    #[test]
    fn every_command_id_has_a_registry_entry_and_stable_string() {
        let golden = [
            "editor.command_palette",
            "file.new_project",
            "file.open_project",
            "file.save_scene",
            "file.new_scene",
            "file.set_main_scene",
            "file.open_recent_project",
            "file.open_settings",
            "file.close_editor",
            "assets.import",
            "assets.rescan",
            "assets.open_selected",
            "edit.undo",
            "edit.redo",
            "edit.duplicate_selected",
            "edit.delete_selected",
            "edit.rename_selected",
            "edit.focus_selected",
            "entity.add_empty",
            "entity.add_cube",
            "entity.add_plane",
            "entity.add_camera",
            "entity.add_light",
            "entity.add_terrain",
            "entity.scatter_terrain_rocks",
            "entity.scatter_terrain_trees",
            "entity.make_prefab",
            "terrain.erode",
            "transform.move",
            "transform.rotate",
            "transform.scale",
            "transform.sculpt",
            "view.toggle_hierarchy",
            "view.toggle_inspector",
            "view.toggle_bottom_panel",
            "view.toggle_status_bar",
            "view.reset_workspace_layout",
            "view.select_assets_tab",
            "view.select_console_tab",
            "view.select_profiler_tab",
            "view.select_animation_tab",
            "view.select_script_tab",
            "view.select_debugger_tab",
            "view.select_renders_tab",
            "inspector.select_object_tab",
            "inspector.select_world_tab",
            "play.start",
            "play.pause",
            "play.resume",
            "play.stop",
            "editor.toggle_dark_theme",
            "editor.open_mcp_settings",
            "world.reset_to_daylight",
            "help.welcome",
            "help.quick_start",
            "help.about",
            "template.basic_3d_starter",
        ];
        assert_eq!(ALL_COMMAND_IDS.len(), golden.len());
        assert_eq!(COMMANDS.len(), golden.len());
        for (id, expected) in ALL_COMMAND_IDS.iter().zip(golden) {
            assert_eq!(id.as_str(), expected);
            assert_eq!(spec(*id).id, *id);
        }
    }

    #[test]
    fn filtering_matches_title_category_and_id() {
        let command = spec(CommandId::AddCube);
        assert!(matches_query(command, "cube"));
        assert!(matches_query(command, "entity"));
        assert!(matches_query(command, "entity.add"));
        assert!(!matches_query(command, "profile"));
        assert_eq!(
            palette_commands("add cube")
                .into_iter()
                .map(|command| command.id)
                .collect::<Vec<_>>(),
            vec![CommandId::AddCube]
        );
        assert!(palette_commands("").len() >= COMMANDS.len() - 2);
    }

    #[test]
    fn disabled_commands_do_not_execute() {
        let mut state = EditorState::default();
        let context = Context::default();
        let outcome = execute(CommandRequest::new(CommandId::Undo), &mut state, &context);
        assert_eq!(outcome, CommandOutcome::Unavailable);
        assert!(!state.can_undo());

        let before = state.scene.entities.len();
        let outcome = execute(
            CommandRequest::new(CommandId::DeleteSelected),
            &mut state,
            &context,
        );
        assert_eq!(outcome, CommandOutcome::Unavailable);
        assert_eq!(state.scene.entities.len(), before);
    }

    #[test]
    fn play_mode_disables_mutations_but_keeps_global_commands_available() {
        let mut state = EditorState::default();
        state.set_play_mode(PlayMode::Playing);

        assert!(!is_enabled(CommandId::AddCube, &state));
        assert!(!is_enabled(CommandId::SaveScene, &state));
        assert!(is_enabled(CommandId::About, &state));
        assert!(is_enabled(CommandId::ToggleDarkTheme, &state));
        assert_eq!(
            execute(
                CommandRequest::new(CommandId::About),
                &mut state,
                &Context::default()
            ),
            CommandOutcome::Executed
        );
        assert!(state.show_about);
    }

    #[test]
    fn missing_recent_project_path_is_logged_centrally() {
        let mut state = EditorState::default();
        let outcome = execute(
            CommandRequest::new(CommandId::OpenRecentProject),
            &mut state,
            &Context::default(),
        );

        assert!(matches!(outcome, CommandOutcome::Failed(_)));
        assert!(state.logs.iter().any(|entry| {
            entry.level == LogLevel::Error && entry.message.contains("No recent project path")
        }));
    }

    #[test]
    fn dispatch_runs_real_editor_actions() {
        let mut state = EditorState::default();
        let context = Context::default();
        let before = state.scene.entities.len();

        assert_eq!(
            execute(
                CommandRequest::new(CommandId::AddCube),
                &mut state,
                &context
            ),
            CommandOutcome::Executed
        );
        assert_eq!(state.scene.entities.len(), before + 1);
        assert_eq!(
            execute(
                CommandRequest::new(CommandId::NewProject),
                &mut state,
                &context
            ),
            CommandOutcome::Executed
        );
        assert!(matches!(state.modal, EditorModal::NewProject));
        assert_eq!(
            execute(
                CommandRequest::new(CommandId::ToggleHierarchy),
                &mut state,
                &context
            ),
            CommandOutcome::Executed
        );
        assert!(!state.preferences.show_hierarchy);
    }

    #[test]
    fn close_editor_requests_a_real_application_exit() {
        let mut state = EditorState::default();
        assert_eq!(
            execute(
                CommandRequest::new(CommandId::CloseEditor),
                &mut state,
                &Context::default()
            ),
            CommandOutcome::Executed
        );
        assert!(state.close_requested);
    }

    #[test]
    fn opening_the_palette_resets_its_query_and_selection() {
        let mut state = EditorState::default();
        state.command_palette_query = "cube".to_owned();
        state.command_palette_selected = 7;

        execute(
            CommandRequest::new(CommandId::CommandPalette),
            &mut state,
            &Context::default(),
        );

        assert!(state.command_palette_open);
        assert!(state.command_palette_query.is_empty());
        assert_eq!(state.command_palette_selected, 0);
        assert!(state.command_palette_focus_requested);

        execute(
            CommandRequest::new(CommandId::CommandPalette),
            &mut state,
            &Context::default(),
        );
        assert!(!state.command_palette_open);
    }

    #[test]
    fn command_palette_shortcut_opens_the_palette() {
        let mut state = EditorState::default();
        let context = Context::default();
        let mut input = egui::RawInput::default();
        input
            .events
            .push(egui::Event::ModifiersChanged(Modifiers::COMMAND));
        input.events.push(egui::Event::Key {
            key: Key::K,
            physical_key: Some(Key::K),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        });

        let output = context.run_ui(input, |_| {
            handle_shortcuts(&context, &mut state);
        });
        output.drop_without_applying_deltas();

        assert!(state.command_palette_open);
    }

    #[test]
    fn rename_command_starts_the_inline_editor_for_the_primary_selection() {
        let mut state = EditorState::default();
        let id = *state.scene.entities.keys().next().unwrap();
        state.select_only(id);
        let original = state.scene.entity(id).unwrap().name.clone();

        assert_eq!(
            execute(
                CommandRequest::new(CommandId::RenameSelected),
                &mut state,
                &Context::default()
            ),
            CommandOutcome::Executed
        );
        assert_eq!(state.rename_target, Some(id));
        assert_eq!(state.rename_buffer, original);
    }

    #[test]
    fn palette_shortcut_does_not_edit_focused_text() {
        use egui::{Event, RawInput, TextEdit};

        let context = Context::default();
        let mut state = EditorState::default();
        let mut text = "keep/this".to_owned();
        let mut field_id = None;

        let output = context.run_ui(RawInput::default(), |ui| {
            let response = ui.add(TextEdit::singleline(&mut text).id_source("shortcut-text"));
            field_id = Some(response.id);
        });
        output.drop_without_applying_deltas();
        context.memory_mut(|memory| memory.request_focus(field_id.unwrap()));

        // Put the caret at the start so Ctrl+K would delete the whole field if unconsumed.
        let mut input = RawInput::default();
        input.events.push(Event::Key {
            key: Key::Home,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let output = context.run_ui(input, |ui| {
            ui.add(TextEdit::singleline(&mut text).id_source("shortcut-text"));
        });
        output.drop_without_applying_deltas();

        // egui-winit sets both `ctrl` and `command` on Windows, so mirror that here.
        let windows_command = Modifiers::COMMAND | Modifiers::CTRL;
        let mut input = RawInput::default();
        input.events.push(Event::ModifiersChanged(windows_command));
        input.events.push(Event::Key {
            key: Key::K,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: windows_command,
        });
        let output = context.run_ui(input, |ui| {
            handle_shortcuts(&context, &mut state);
            ui.add(TextEdit::singleline(&mut text).id_source("shortcut-text"));
        });
        output.drop_without_applying_deltas();

        assert!(state.command_palette_open);
        assert_eq!(text, "keep/this");
    }

    #[test]
    fn reset_layout_is_registered_for_the_palette_without_a_shortcut() {
        // UI_SPEC §1.7/§11.2: Reset Workspace Layout is an Editor
        // category command, palette-searchable, with no shortcut in
        // either the locked map (§11.1) or the proposed additions
        // (§11.2) — so the registry must claim none.
        let command = spec(CommandId::ResetLayout);
        assert_eq!(command.id.as_str(), "view.reset_workspace_layout");
        assert_eq!(command.title, "Reset Workspace Layout");
        assert_eq!(command.category, CommandCategory::Editor);
        assert!(command.show_in_palette);
        assert!(command.shortcuts.is_empty());
        assert!(matches_query(command, "reset workspace"));
        assert!(matches_query(command, "view.reset_workspace_layout"));
        assert_eq!(
            palette_commands("reset workspace layout")
                .into_iter()
                .map(|command| command.id)
                .collect::<Vec<_>>(),
            vec![CommandId::ResetLayout]
        );
        assert!(ALL_COMMAND_IDS.contains(&CommandId::ResetLayout));
    }

    #[test]
    fn reset_layout_command_arms_the_confirm_without_resetting_yet() {
        use crate::state::ConfirmAction;
        use vela_core::preferences::WindowGeometry;

        let mut state = EditorState::default();
        state.preferences.window_geometry.insert(
            "welcome".to_owned(),
            WindowGeometry {
                pos: [10.0, 20.0],
                size: [440.0, 320.0],
            },
        );
        state.set_bottom_tab(BottomDockTab::Console);

        assert_eq!(
            execute(
                CommandRequest::new(CommandId::ResetLayout),
                &mut state,
                &Context::default()
            ),
            CommandOutcome::Executed
        );
        // Arming the confirm must not have reset anything yet.
        let pending = state.pending_confirm.expect("confirm armed");
        assert_eq!(pending.action, ConfirmAction::ResetLayout);
        assert_eq!(pending.title, "Reset layout?");
        assert_eq!(pending.confirm_label, "Reset layout");
        assert!(!state.preferences.window_geometry.is_empty());
        assert_eq!(state.preferences.layout.bottom_tab, BottomDockTab::Console);

        // Cancelling drops the confirm and leaves the layout alone.
        state.cancel_confirm();
        assert!(state.pending_confirm.is_none());
        assert!(!state.preferences.window_geometry.is_empty());

        // Re-arming through the same command path and confirming runs
        // the reset exactly once.
        execute(
            CommandRequest::new(CommandId::ResetLayout),
            &mut state,
            &Context::default(),
        );
        state.confirm_pending();
        assert!(state.pending_confirm.is_none());
        assert!(state.preferences.window_geometry.is_empty());
        assert_eq!(
            state.preferences.layout,
            vela_core::FixedDockLayout::default()
        );
    }

    #[test]
    fn reset_layout_is_unavailable_while_playing() {
        let mut state = EditorState::default();
        state.set_play_mode(PlayMode::Playing);
        assert!(!is_enabled(CommandId::ResetLayout, &state));
        assert_eq!(
            execute(
                CommandRequest::new(CommandId::ResetLayout),
                &mut state,
                &Context::default()
            ),
            CommandOutcome::Unavailable
        );
        assert!(state.pending_confirm.is_none());
    }

    #[test]
    fn modal_blocks_command_shortcuts() {
        // §1.2 rule 7: with a true modal up, accelerators must not fire
        // (here: Ctrl+K must not open the palette over the modal).
        let mut state = EditorState::default();
        state.modal = EditorModal::NewProject;
        let context = Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: Key::K,
            physical_key: Some(Key::K),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        });
        let output = context.run_ui(input, |_| {
            assert!(!handle_shortcuts(&context, &mut state));
        });
        output.drop_without_applying_deltas();
        assert!(!state.command_palette_open);
    }

    #[test]
    fn shortcut_matching_requires_exact_modifiers() {
        let shortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);
        assert!(shortcut_matches(&shortcut, &Modifiers::COMMAND, true));
        assert!(!shortcut_matches(
            &shortcut,
            &(Modifiers::COMMAND | Modifiers::SHIFT),
            true
        ));
        assert!(!shortcut_matches(&shortcut, &Modifiers::NONE, true));
        assert!(!shortcut_matches(&shortcut, &Modifiers::COMMAND, false));
    }
}
