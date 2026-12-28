use crate::commands::{self, CommandId, CommandOutcome, CommandRequest};
use crate::design::{self, ACCENT, ERROR, SUCCESS, WARNING};
use crate::hierarchy::HierarchyIndex;
use crate::properties;
use crate::state::{
    AssetKindFilter, AssetSort, AssetViewMode, EditorModal, EditorState, EntityKindPriority,
    GizmoAxis, GizmoDrag, GroupingRule, LogEntry, LogLevel, PlayMode, RenderJobState, SceneSummary,
    SettingsTab, TransformSnapshot, TransformTool, Workspace, entity_is_group_like,
};
use egui::{
    Align, Align2, Button, Color32, Context, CornerRadius, FontId, Frame, Id, Key, Modifiers,
    PointerButton, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use glam::{Vec3, Vec4Swizzles};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use vela_core::preferences::WindowGeometry;
use vela_core::{
    BottomDockTab, EditorPreferences, FixedDockLayout, GraphicsBackend, GraphicsPreset,
    InspectorDockTab, McpServerConfig, RenderSettings,
};
use vela_input::{
    AxisBinding, AxisTarget, Binding, ButtonBinding, GamepadAxis, GamepadButton, InputMap,
    MouseAxis, MouseButton,
};
use vela_mcp::McpStatus;
use vela_renderer::Camera;
use vela_scene::{
    AnimationProperty, CameraControllerMode, Component, ComponentKind, Interpolation, LightType,
    PrimitiveKind, SkyMode, ToneMappingMode,
};

pub fn show(root: &mut Ui, state: &mut EditorState) {
    let context = root.ctx().clone();
    design::apply(&context, state.dark_theme, state.reduced_effects);
    commands::handle_shortcuts(&context, state);
    // The Render Lab queue lives in EditorState and runs on a worker
    // thread: drain its (real, per-row-band) progress every frame and
    // keep repainting while a job is running so the bars stay live
    // without any animation-only percentages.
    state.poll_render_queue();
    // The first-run tour predicates are checked every frame (UI_SPEC
    // §10.1: after each command and for manual steps like orbit/select),
    // in Editing and Play alike so the Play step's latch sees F6/F8.
    state.poll_tour();
    if state.render_queue.is_running() {
        context.request_repaint();
    }
    if state.play_mode == PlayMode::Editing {
        menu_bar(root, state);
        tool_rail_panel(root, state);
        // Panel-collapse breakpoints (UI_SPEC §2.2): derived effective
        // visibility/widths for this frame's window size. The stored
        // preferences are never mutated by clamping (see
        // `effective_dock_layout`), so resizing back up restores them.
        let screen = context.viewport_rect();
        let effective = effective_dock_layout(
            state.preferences.show_hierarchy,
            state.preferences.show_inspector,
            state.preferences.show_bottom_panel,
            state.preferences.layout.hierarchy_width,
            state.preferences.layout.inspector_width,
            state.preferences.layout.bottom_height,
            screen.width(),
            screen.height(),
            tool_rail_width_pt(state.preferences.beginner_mode),
        );
        if current_workspace(state) == Some(Workspace::RenderLab) && !effective.minimal_mode {
            render_lab_panel(root, state, &effective);
        }
        if effective.show_hierarchy {
            hierarchy_panel(root, state, &effective);
        }
        if effective.show_inspector {
            inspector_panel(root, state, &effective);
        }
        if state.preferences.show_status_bar {
            // Added first so egui places it at the bottom-most edge of the window.
            status_bar(root, state);
        }
        if effective.show_bottom {
            bottom_panel(root, state, &effective);
        }
        viewport_panel(root, state);
        // Tier-3 overlays for panels the breakpoints hid (UI_SPEC §2.2):
        // rendered after the viewport so they float over it.
        hierarchy_overlay(root, state, &effective);
        inspector_overlay(root, state, &effective);
        bottom_overlay(root, state, &effective);
        project_modal(&context, state);
        settings_window(&context, state);
        // The generic confirm renders after Settings so Reset
        // Workspace Layout's modal sits on top of the window that
        // armed it (UI_SPEC §1.6/§1.7).
        confirm_window(&context, state);
        welcome_window(&context, state);
        template_window(&context, state);
        // Non-modal tour card: rendered last in Editing so it floats
        // over the viewport without ever dimming or blocking input.
        tour_card(root, state);
    } else {
        collapsed_play_bar(root, state);
        if state.preferences.show_status_bar {
            status_bar(root, state);
        }
        play_mode_viewport(root, state);
        tour_card(root, state);
    }
    help_window(&context, state);
    about_window(&context, state);
    command_palette(&context, state);
    // Lowest-priority Esc layer (UI_SPEC §1.6): every layer above
    // (rename, context menus, palette, modals, Settings, confirm) had its
    // chance to consume the press while it was shown this frame. What is
    // left clears the viewport selection.
    if state.play_mode == PlayMode::Editing
        && context.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
    {
        state.clear_selection();
    }
}

/// The ONE application bar (UI_SPEC §3): identity, the project name (its
/// only occurrence in top chrome), the menus, the workspace pills, and the
/// right-hand undo/redo, AI/MCP, theme and transport clusters. The former
/// second toolbar panel was folded into this bar; `collapsed_play_bar` is
/// its play-mode form.
/// The compact single-row top bar (46pt): identity, project name, menus,
/// workspace pills and the right-hand clusters share one glass strip, so
/// the viewport gets the vertical space the old two-row bar wasted.
fn menu_bar(root: &mut Ui, state: &mut EditorState) {
    egui::Panel::top("menu_bar")
        .exact_size(design::tokens::TOP_BAR_HEIGHT)
        .frame(design::menu_frame(state.dark_theme))
        .show(root, |ui| {
            // The glass strip: gradient + gloss line painted under the row.
            design::paint_chrome(ui.painter(), ui.clip_rect(), state.dark_theme);
            // Centre the 26pt-tall controls in the 46pt bar.
            ui.add_space(10.0);
            let total_width = ui.available_width();
            let project_name: String = state
                .project
                .as_ref()
                .map(|project| project.manifest().name.clone())
                .unwrap_or_else(|| "Untitled Scene".to_owned());
            let active_workspace = current_workspace(state);
            let screen = ui.ctx().viewport_rect();
            let dock = effective_dock_layout(
                state.preferences.show_hierarchy,
                state.preferences.show_inspector,
                state.preferences.show_bottom_panel,
                state.preferences.layout.hierarchy_width,
                state.preferences.layout.inspector_width,
                state.preferences.layout.bottom_height,
                screen.width(),
                screen.height(),
                tool_rail_width_pt(state.preferences.beginner_mode),
            );
            let metrics = top_bar_metrics(
                ui,
                &project_name,
                state.dirty,
                state.preferences.beginner_mode,
                active_workspace,
                dock.hierarchy_overlay_available,
                dock.inspector_overlay_available,
                dock.bottom_overlay_available,
            );
            let plan = top_bar_plan(total_width, &metrics);
            // Compact typography for this row only: 12pt buttons with
            // tighter padding keep every group on one line at 1280pt.
            ui.scope(|ui| {
                ui.spacing_mut().button_padding = vec2(8.0, 3.0);
                ui.style_mut().text_styles.insert(
                    egui::TextStyle::Button,
                    egui::FontId::proportional(design::FONT_SMALL),
                );
                ui.style_mut().spacing.item_spacing.x = 6.0;
                ui.horizontal(|ui| {
                    // Measured fit, allocation-ahead: every segment width is
                    // measured from the live fonts (and the dock breakpoints
                    // from the screen size) BEFORE anything is drawn, so the
                    // pill/menu/truncation decision uses real numbers.
                    // The application identity leads the bar, so the product name
                    // is never mistaken for another tool.
                    app_identity(ui, false);
                    design::separator(ui);
                    // The project name's only occurrence in top chrome (D1);
                    // the status bar no longer repeats it. Its allocation is
                    // the measured budget, so the label truncates to exactly
                    // the room the fit reserved for it.
                    if plan.show_project_label {
                        // The budget includes the dirty dot and the trailing
                        // item gap; the label allocation is what remains.
                        let project_label_width =
                            (plan.project_width_pt - metrics.dirty_extra_pt - metrics.spacing
                                + 4.0)
                                .max(40.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(project_label_width, 26.0),
                            egui::Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(project_name.as_str()).strong())
                                        .truncate(),
                                );
                            },
                        );
                    }
                    if state.dirty {
                        ui.label(RichText::new("●").color(WARNING).small())
                            .on_hover_text("Unsaved changes");
                    }
                    // Menus hide only in the fit's last-resort tiers (the
                    // palette still reaches their commands); at every
                    // width down to ~900pt they render as before.
                    if plan.show_menus {
                        ui.menu_button("File", |ui| {
                            menu_command(ui, state, CommandId::NewProject);
                            menu_command(ui, state, CommandId::OpenProject);
                            menu_command(ui, state, CommandId::SaveScene);
                            menu_command(ui, state, CommandId::NewScene);
                            menu_command(ui, state, CommandId::SetMainScene);
                            ui.menu_button("Open recent", |ui| {
                                let recent = state.preferences.recent_projects.clone();
                                if recent.is_empty() {
                                    ui.label("No recent projects");
                                } else {
                                    for path in recent {
                                        let source = PathBuf::from(&path);
                                        let label = source
                                            .file_name()
                                            .map(|name| name.to_string_lossy().into_owned())
                                            .unwrap_or(path.clone());
                                        if ui.button(label).on_hover_text(&path).clicked() {
                                            commands::execute(
                                                CommandRequest::with_path(
                                                    CommandId::OpenRecentProject,
                                                    source,
                                                ),
                                                state,
                                                ui.ctx(),
                                            );
                                            ui.close();
                                        }
                                    }
                                }
                            });
                            design::separator(ui);
                            menu_command(ui, state, CommandId::OpenSettings);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::CloseEditor);
                        });
                        ui.menu_button("Edit", |ui| {
                            menu_command(ui, state, CommandId::CommandPalette);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::Undo);
                            menu_command(ui, state, CommandId::Redo);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::RenameSelected);
                            menu_command(ui, state, CommandId::DuplicateSelected);
                            menu_command(ui, state, CommandId::DeleteSelected);
                            menu_command(ui, state, CommandId::FocusSelected);
                        });
                        ui.menu_button("Project", |ui| {
                            // Project-level actions only; file operations live in File.
                            menu_command(ui, state, CommandId::Basic3DStarter);
                        });
                        // The reference's Scene menu: what lives in the scene.
                        ui.menu_button("Scene", |ui| {
                            menu_command(ui, state, CommandId::AddEmpty);
                            menu_command(ui, state, CommandId::AddCube);
                            menu_command(ui, state, CommandId::AddPlane);
                            menu_command(ui, state, CommandId::AddCamera);
                            menu_command(ui, state, CommandId::AddLight);
                            menu_command(ui, state, CommandId::AddTerrain);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::MakePrefab);
                        });
                        ui.menu_button("View", |ui| {
                            menu_command(ui, state, CommandId::ToggleHierarchy);
                            menu_command(ui, state, CommandId::ToggleInspector);
                            menu_command(ui, state, CommandId::ToggleBottomPanel);
                            menu_command(ui, state, CommandId::ToggleStatusBar);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::SelectAssetsTab);
                            menu_command(ui, state, CommandId::SelectConsoleTab);
                            menu_command(ui, state, CommandId::SelectProfilerTab);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::ResetLayout);
                        });
                        // The reference's Tools menu: editor-wide utilities.
                        ui.menu_button("Tools", |ui| {
                            menu_command(ui, state, CommandId::CommandPalette);
                            menu_command(ui, state, CommandId::OpenSettings);
                            menu_command(ui, state, CommandId::OpenMcpSettings);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::ToggleDarkTheme);
                        });
                        ui.menu_button("Debug", |ui| {
                            menu_command(ui, state, CommandId::PlayStart);
                            menu_command(ui, state, CommandId::PlayPause);
                            menu_command(ui, state, CommandId::PlayResume);
                            menu_command(ui, state, CommandId::PlayStop);
                            design::separator(ui);
                            menu_command(ui, state, CommandId::OpenMcpSettings);
                        });
                        ui.menu_button("Help", |ui| {
                            menu_command(ui, state, CommandId::Welcome);
                            menu_command(ui, state, CommandId::QuickStart);
                            // Tour restart (UI_SPEC §10.1, Help entry per task):
                            // a direct state call, since the command registry in
                            // commands.rs is outside this slice's owned files.
                            if ui
                                .button("First-run tour")
                                .on_hover_text("Restart the 8-step first-run tour")
                                .clicked()
                            {
                                state.start_tour();
                                ui.close();
                            }
                            menu_command(ui, state, CommandId::About);
                        });
                    }
                    // Narrow-window panel toggles (§2.2): panels the
                    // breakpoints hid dock-wise are reachable here as
                    // overlays; their widths were reserved in the fit above.
                    if dock.hierarchy_overlay_available {
                        let clicked = if plan.toggles_icon_only {
                            design::svg_icon_button(
                                ui,
                                "entity-empty",
                                "Scene panel overlay (hidden at this width)",
                                state.hierarchy_overlay_open,
                                true,
                            )
                        } else {
                            overlay_toggle_button(
                                ui,
                                "Scene",
                                state.hierarchy_overlay_open,
                                "Scene panel overlay (hidden at this width)",
                            )
                        };
                        if clicked {
                            state.hierarchy_overlay_open = !state.hierarchy_overlay_open;
                        }
                    }
                    if dock.inspector_overlay_available {
                        let clicked = if plan.toggles_icon_only {
                            design::svg_icon_button(
                                ui,
                                "settings-layout",
                                "Inspector overlay (hidden at this width)",
                                state.inspector_overlay_open,
                                true,
                            )
                        } else {
                            overlay_toggle_button(
                                ui,
                                "Inspector",
                                state.inspector_overlay_open,
                                "Inspector overlay (hidden at this width)",
                            )
                        };
                        if clicked {
                            state.inspector_overlay_open = !state.inspector_overlay_open;
                        }
                    }
                    if dock.bottom_overlay_available {
                        let clicked = if plan.toggles_icon_only {
                            design::svg_icon_button(
                                ui,
                                "folder",
                                "Bottom dock overlay (hidden at this width)",
                                state.bottom_overlay_open,
                                true,
                            )
                        } else {
                            overlay_toggle_button(
                                ui,
                                "Bottom",
                                state.bottom_overlay_open,
                                "Bottom dock overlay (hidden at this width)",
                            )
                        };
                        if clicked {
                            state.bottom_overlay_open = !state.bottom_overlay_open;
                        }
                    }
                    // The workspace strip sits between the menus and the
                    // right-hand cluster: full pills when they fit, one
                    // `Workspace` menu when they do not, hidden at tiny widths.
                    match plan.middle {
                        TopBarMiddle::Pills | TopBarMiddle::Menu => {
                            let middle_width = match plan.middle {
                                TopBarMiddle::Pills => metrics.pills_pt,
                                _ => metrics.workspace_menu_pt,
                            }
                            .min((ui.available_width() - 4.0).max(0.0));
                            ui.allocate_ui_with_layout(
                                egui::vec2(middle_width, 26.0),
                                egui::Layout::left_to_right(Align::Center),
                                |ui| {
                                    if plan.middle == TopBarMiddle::Pills {
                                        workspace_tabs(ui, state);
                                    } else {
                                        let active = active_workspace;
                                        ui.menu_button("Workspace", |ui| {
                                            for workspace in [
                                                Workspace::Studio,
                                                Workspace::WorldLab,
                                                Workspace::RenderLab,
                                                Workspace::GameStudio,
                                            ] {
                                                if ui
                                                    .selectable_label(
                                                        active == Some(workspace),
                                                        workspace_label(workspace),
                                                    )
                                                    .clicked()
                                                {
                                                    apply_workspace(state, workspace);
                                                    ui.close();
                                                }
                                            }
                                            if active.is_none() {
                                                ui.add_enabled(false, egui::Button::new("Custom"))
                                                    .on_hover_text(CUSTOM_WORKSPACE_TOOLTIP);
                                            }
                                        });
                                    }
                                },
                            );
                        }
                        TopBarMiddle::Hidden => {}
                    }
                    // Right cluster (§3 items 6-7): right-to-left, so transport
                    // is added first (rightmost) and undo/redo last (leftmost
                    // of the cluster). Disabled states come from the registry.
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        transport_cluster(ui, state, !plan.play_labelled);
                        design::separator(ui);
                        // The theme glyph names the mode being switched to:
                        // a sun in the dark theme, a moon in the light one.
                        let theme_icon = if state.dark_theme {
                            "sky-sun"
                        } else {
                            "sky-moon"
                        };
                        if design::svg_icon_button(
                            ui,
                            theme_icon,
                            "Toggle editor theme",
                            false,
                            commands::is_enabled(CommandId::ToggleDarkTheme, state),
                        ) {
                            commands::execute(
                                CommandRequest::new(CommandId::ToggleDarkTheme),
                                state,
                                ui.ctx(),
                            );
                        }
                        let indicator =
                            mcp_indicator(&state.preferences.mcp_servers, &state.mcp_status);
                        let dot_color = match indicator {
                            McpIndicator::Connected => SUCCESS,
                            McpIndicator::Error => ERROR,
                            McpIndicator::ConfiguredNotConnected => WARNING,
                            McpIndicator::None => ui.visuals().weak_text_color(),
                        };
                        if design::svg_icon_button_with_status_dot(
                            ui,
                            "ai-plug",
                            indicator.tooltip(),
                            false,
                            commands::is_enabled(CommandId::OpenMcpSettings, state),
                            Some(dot_color),
                        ) {
                            commands::execute(
                                CommandRequest::new(CommandId::OpenMcpSettings),
                                state,
                                ui.ctx(),
                            );
                        }
                        design::separator(ui);
                        let undo_hint = shortcut_hint(ui.ctx(), CommandId::Undo, "Undo");
                        let redo_hint = shortcut_hint(ui.ctx(), CommandId::Redo, "Redo");
                        if design::svg_icon_button(
                            ui,
                            "redo",
                            &redo_hint,
                            false,
                            commands::is_enabled(CommandId::Redo, state),
                        ) {
                            commands::execute(
                                CommandRequest::new(CommandId::Redo),
                                state,
                                ui.ctx(),
                            );
                        }
                        if design::svg_icon_button(
                            ui,
                            "undo",
                            &undo_hint,
                            false,
                            commands::is_enabled(CommandId::Undo, state),
                        ) {
                            commands::execute(
                                CommandRequest::new(CommandId::Undo),
                                state,
                                ui.ctx(),
                            );
                        }
                    });
                });
            });
        });
}

/// The play-mode form of the ONE app bar (UI_SPEC §3 item 7): identity,
/// the mode pill and the transport cluster only. The play-mode viewport
/// overlay keeps its own Pause/Stop controls as the secondary surface.
fn collapsed_play_bar(root: &mut Ui, state: &mut EditorState) {
    egui::Panel::top("menu_bar")
        .exact_size(design::tokens::TOP_BAR_HEIGHT)
        .frame(design::menu_frame(state.dark_theme))
        .show(root, |ui| {
            design::paint_chrome(ui.painter(), ui.clip_rect(), state.dark_theme);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                app_identity(ui, true);
                design::separator(ui);
                design::status_pill(
                    ui,
                    match state.play_mode {
                        PlayMode::Editing => "Editing",
                        PlayMode::Playing => "Playing",
                        PlayMode::Paused => "Paused",
                    },
                    ACCENT,
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    transport_cluster(ui, state, false);
                });
            });
            design::gloss_top_line(ui);
        });
}

/// `CUBES` wordmark + weak product descriptor, leading the app bar.
/// The descriptor is the measured fit's first sacrifice at narrow
/// widths (`app_bar_fit`), never below the wordmark itself.
fn app_identity(ui: &mut Ui, show_descriptor: bool) {
    design::draw_svg_icon(ui, "entity-cube", 16.0, ACCENT);
    ui.label(
        RichText::new("CUBES")
            .strong()
            .font(design::fira_bold(design::FONT_WORDMARK))
            .color(ACCENT),
    );
    if show_descriptor {
        ui.label(RichText::new("Creative Studio").weak().small());
    }
}

/// Transport cluster (UI_SPEC §3 item 7) for the right-hand end of the app
/// bar. The container is right-to-left: Stop is added first (rightmost,
/// at the edge), then Pause/Resume, then the primary Play. Play is the
/// labelled primary button in Beginner mode and icon-only in Pro; in play
/// mode Stop takes the primary role. Enabled states come from the command
/// registry, so F6/F8 keep their locked meanings (UI_SPEC §11).
/// `play_icon_only` is the measured fit's last degradation (extreme
/// widths): Play stays fully visible as an icon button with its
/// shortcut tooltip instead of the Beginner label.
fn transport_cluster(ui: &mut Ui, state: &mut EditorState, play_icon_only: bool) {
    match state.play_mode {
        PlayMode::Editing => {
            if design::svg_icon_button(
                ui,
                "transport-stop",
                &shortcut_hint(ui.ctx(), CommandId::PlayStop, "Stop play preview"),
                false,
                commands::is_enabled(CommandId::PlayStop, state),
            ) {
                commands::execute(CommandRequest::new(CommandId::PlayStop), state, ui.ctx());
            }
            if design::svg_icon_button(
                ui,
                "transport-pause",
                "Pause preview",
                false,
                commands::is_enabled(CommandId::PlayPause, state),
            ) {
                commands::execute(CommandRequest::new(CommandId::PlayPause), state, ui.ctx());
            }
            let play_enabled = commands::is_enabled(CommandId::PlayStart, state);
            if state.preferences.beginner_mode && !play_icon_only {
                if design::primary_icon_button(ui, "transport-play", "Play", play_enabled) {
                    commands::execute(CommandRequest::new(CommandId::PlayStart), state, ui.ctx());
                }
            } else if design::svg_icon_button(
                ui,
                "transport-play",
                &shortcut_hint(ui.ctx(), CommandId::PlayStart, "Play preview"),
                false,
                play_enabled,
            ) {
                commands::execute(CommandRequest::new(CommandId::PlayStart), state, ui.ctx());
            }
        }
        PlayMode::Playing | PlayMode::Paused => {
            if design::primary_button(ui, "Stop", commands::is_enabled(CommandId::PlayStop, state))
            {
                commands::execute(CommandRequest::new(CommandId::PlayStop), state, ui.ctx());
            }
            let (icon, command, tooltip) = if state.play_mode == PlayMode::Playing {
                ("transport-pause", CommandId::PlayPause, "Pause preview")
            } else {
                ("transport-play", CommandId::PlayResume, "Resume preview")
            };
            if design::svg_icon_button(
                ui,
                icon,
                tooltip,
                false,
                commands::is_enabled(command, state),
            ) {
                commands::execute(CommandRequest::new(command), state, ui.ctx());
            }
        }
    }
}

/// The creative workspaces of the single CUBES application (UI_SPEC
/// §3/§10): a workspace is a saved arrangement of the existing docks,
/// not a separate product. The type and its read/apply logic live in
/// `state.rs` (`Workspace`, `EditorState::current_workspace` /
/// `apply_workspace`) so the Reset Workspace Layout command, which
/// runs through `commands.rs`, shares exactly this code path; these
/// wrappers keep the UI call sites and tests readable. An arrangement
/// matching no workspace reads back as `None` and the tab strip shows
/// an honest `Custom` pill for it instead of silently highlighting
/// nothing.
fn current_workspace(state: &EditorState) -> Option<Workspace> {
    state.current_workspace()
}

fn apply_workspace(state: &mut EditorState, workspace: Workspace) {
    state.apply_workspace(workspace);
}

/// Why the `Custom` pill shows (UI_SPEC §3 item 5); Reset Workspace
/// Layout lives in Settings → Interface today.
const CUSTOM_WORKSPACE_TOOLTIP: &str = "Arrangement doesn't match a workspace — Reset Workspace Layout to restore (Settings → Interface)";
/// `design::separator` in a horizontal row: 2pt spaces + hairline, with
/// the item-spacing gaps counted separately at each call site.
const APP_BAR_SEPARATOR_PT: f32 = 6.0;

/// Live-font text width (points) for one string at one font size — the
/// measured half of the app-bar fit. Allocation-ahead: callers measure
/// every segment before drawing any of them.
fn measured_text_width(ui: &Ui, text: &str, font_id: egui::FontId) -> f32 {
    ui.ctx().fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font_id, Color32::WHITE)
            .rect
            .width()
    })
}

/// Measured widths of every top-bar group in its compact row typography
/// (12pt buttons, 8pt horizontal padding, 6pt item gap), each including its
/// trailing gap.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TopBarMetrics {
    identity_pt: f32,
    project_full_pt: f32,
    dirty_extra_pt: f32,
    menus_pt: f32,
    toggles_labelled_pt: f32,
    toggles_icon_pt: f32,
    pills_pt: f32,
    workspace_menu_pt: f32,
    transport_labelled_pt: f32,
    transport_icon_pt: f32,
    right_cluster_pt: f32,
    spacing: f32,
}

/// Compact top-bar typography constants (mirrored by the drawing scope in
/// `menu_bar`).
const TOP_BAR_BUTTON_PADDING_X: f32 = 8.0;
const TOP_BAR_ITEM_GAP: f32 = 6.0;
const TOP_BAR_TEXT_SAFETY: f32 = 1.05;
const TOP_BAR_MIN_PROJECT_PT: f32 = 72.0;
const TOP_BAR_ICON_BUTTON_PT: f32 = 26.0;

#[allow(clippy::too_many_arguments)]
fn top_bar_metrics(
    ui: &Ui,
    project_name: &str,
    dirty: bool,
    beginner_mode: bool,
    active: Option<Workspace>,
    hierarchy_toggle: bool,
    inspector_toggle: bool,
    bottom_toggle: bool,
) -> TopBarMetrics {
    let gap = TOP_BAR_ITEM_GAP;
    let padding = TOP_BAR_BUTTON_PADDING_X;
    let small = FontId::proportional(design::FONT_SMALL);
    let bold_small = design::fira_bold(design::FONT_SMALL);
    let text = |value: &str, font: &FontId| {
        measured_text_width(ui, value, font.clone()) * TOP_BAR_TEXT_SAFETY
    };

    // Cube glyph + gap + wordmark + group gap.
    let identity_pt =
        16.0 + gap + text("CUBES", &design::fira_bold(design::FONT_WORDMARK)) + gap * 2.0;
    let dirty_extra_pt = if dirty {
        gap + measured_text_width(ui, "●", small.clone())
    } else {
        0.0
    };
    let project_full_pt = text(project_name, &bold_small) + dirty_extra_pt + gap;
    let mut menus_pt = 0.0;
    for label in [
        "File", "Edit", "Project", "Scene", "View", "Tools", "Debug", "Help",
    ] {
        menus_pt += text(label, &small) + 2.0 * padding + gap;
    }
    let labelled_toggle = |label: &str| text(label, &bold_small) + 2.0 * padding + 4.0 + gap;
    let mut toggles_labelled_pt = 0.0;
    let mut toggles_icon_pt = 0.0;
    if hierarchy_toggle {
        toggles_labelled_pt += labelled_toggle("Scene");
        toggles_icon_pt += TOP_BAR_ICON_BUTTON_PT + gap;
    }
    if inspector_toggle {
        toggles_labelled_pt += labelled_toggle("Inspector");
        toggles_icon_pt += TOP_BAR_ICON_BUTTON_PT + gap;
    }
    if bottom_toggle {
        toggles_labelled_pt += labelled_toggle("Bottom");
        toggles_icon_pt += TOP_BAR_ICON_BUTTON_PT + gap;
    }
    let mut pills_pt = 0.0;
    for pill in workspace_pills(active) {
        let label = match pill {
            WorkspacePill::Named(workspace) => workspace_label(workspace),
            WorkspacePill::Custom => "Custom",
        };
        pills_pt += (text(label, &bold_small) + 2.0 * padding + 2.0).max(64.0) + gap;
    }
    let workspace_menu_pt = text("Workspace", &small) + 2.0 * padding + 16.0 + gap;
    // Transport: Play (labelled in Beginner), Pause and Stop as 26pt icon
    // buttons plus gaps; the right cluster carries undo/redo, MCP and theme
    // around one separator.
    let play_labelled_pt = if beginner_mode {
        (text("Play", &bold_small) + 16.0 + 2.0 * padding).max(72.0)
    } else {
        TOP_BAR_ICON_BUTTON_PT
    };
    let transport_labelled_pt = play_labelled_pt + 2.0 * TOP_BAR_ICON_BUTTON_PT + 2.0 * gap + gap;
    let transport_icon_pt = 3.0 * TOP_BAR_ICON_BUTTON_PT + 2.0 * gap + gap;
    let right_cluster_pt = 4.0 * TOP_BAR_ICON_BUTTON_PT + APP_BAR_SEPARATOR_PT + 4.0 * gap + gap;

    TopBarMetrics {
        identity_pt,
        project_full_pt,
        dirty_extra_pt,
        menus_pt,
        toggles_labelled_pt,
        toggles_icon_pt,
        pills_pt,
        workspace_menu_pt,
        transport_labelled_pt,
        transport_icon_pt,
        right_cluster_pt,
        spacing: gap,
    }
}

/// Where the workspace selector lives in the single-row top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TopBarMiddle {
    Pills,
    Menu,
    Hidden,
}

/// The measured-fit outcome for the single-row top bar.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TopBarPlan {
    /// Project segment budget (name + dirty dot + trailing gap).
    project_width_pt: f32,
    /// False only in the last-resort tier: the name hides entirely and
    /// only the dirty dot (if any) renders.
    show_project_label: bool,
    /// False only when even the collapsed bar cannot fit the menus;
    /// the command palette (Ctrl+K) still reaches every menu command.
    show_menus: bool,
    middle: TopBarMiddle,
    /// Whether Play keeps its Beginner label.
    play_labelled: bool,
    toggles_icon_only: bool,
}

#[derive(Clone, Copy)]
struct TopBarChoice {
    project_pt: f32,
    show_label: bool,
    menus: bool,
    middle: TopBarMiddle,
    play_labelled: bool,
    toggles_icon: bool,
}

impl TopBarChoice {
    fn width(&self, m: &TopBarMetrics) -> f32 {
        m.identity_pt
            + self.project_pt
            + if self.menus { m.menus_pt } else { 0.0 }
            + match self.middle {
                TopBarMiddle::Pills => m.pills_pt,
                TopBarMiddle::Menu => m.workspace_menu_pt,
                TopBarMiddle::Hidden => 0.0,
            }
            + if self.toggles_icon {
                m.toggles_icon_pt
            } else {
                m.toggles_labelled_pt
            }
            + if self.play_labelled {
                m.transport_labelled_pt
            } else {
                m.transport_icon_pt
            }
            + m.right_cluster_pt
    }

    fn plan(&self) -> TopBarPlan {
        TopBarPlan {
            project_width_pt: self.project_pt,
            show_project_label: self.show_label,
            show_menus: self.menus,
            middle: self.middle,
            play_labelled: self.play_labelled,
            toggles_icon_only: self.toggles_icon,
        }
    }
}

/// Pure measured-fit decision for the single-row top bar. The right cluster
/// and transport stay fully visible; everything else degrades in order:
/// truncate the project name -> icon-only Play -> workspace pills collapse
/// into one `Workspace` menu -> overlay toggles shrink to icons -> hide the
/// workspace strip -> hide the menus -> hide the project label.
fn top_bar_plan(total_width_pt: f32, m: &TopBarMetrics) -> TopBarPlan {
    let total = if total_width_pt.is_finite() && total_width_pt > 0.0 {
        total_width_pt
    } else {
        1920.0
    };
    let full = TopBarChoice {
        project_pt: m.project_full_pt,
        show_label: true,
        menus: true,
        middle: TopBarMiddle::Pills,
        play_labelled: m.transport_labelled_pt > m.transport_icon_pt,
        toggles_icon: false,
    };
    if total >= full.width(m) {
        return full.plan();
    }
    let floor = TOP_BAR_MIN_PROJECT_PT.max(m.dirty_extra_pt);
    let truncated = TopBarChoice {
        project_pt: floor,
        ..full
    };
    if total >= truncated.width(m) {
        // The project segment takes exactly the leftover width.
        let others = truncated.width(m) - truncated.project_pt;
        return TopBarChoice {
            project_pt: (total - others).clamp(floor, m.project_full_pt),
            ..truncated
        }
        .plan();
    }
    let mut choice = truncated;
    for step in 0..6 {
        match step {
            0 => choice.play_labelled = false,
            1 => choice.middle = TopBarMiddle::Menu,
            2 => choice.toggles_icon = true,
            3 => choice.middle = TopBarMiddle::Hidden,
            4 => choice.menus = false,
            _ => {
                // Last resort: identity + toggles + right cluster only.
                return TopBarPlan {
                    project_width_pt: m.dirty_extra_pt,
                    show_project_label: false,
                    show_menus: false,
                    middle: TopBarMiddle::Hidden,
                    play_labelled: choice.play_labelled,
                    toggles_icon_only: true,
                };
            }
        }
        if total >= choice.width(m) {
            return choice.plan();
        }
    }
    choice.plan()
}

/// A narrow-window panel toggle in the app bar (UI_SPEC §2.2): filled
/// accent while its overlay is open, quiet button otherwise.
fn overlay_toggle_button(ui: &mut Ui, label: &str, open: bool, tooltip: &str) -> bool {
    let text_color = if open {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let button = egui::Button::new(RichText::new(label).strong().color(text_color));
    let button = if open { button.fill(ACCENT) } else { button };
    ui.add(button).on_hover_text(tooltip).clicked()
}

/// Beginner density for an inspector section (UI_SPEC §10.1): Pro is
/// always `(default_open = true, force_open = None)` — the exact
/// pre-density rendering. Beginner starts the section collapsed, but an
/// active property-filter search forces it open for that frame, so a
/// searched control is revealed (with its `Advanced` title chip) rather
/// than hidden behind the Beginner default.
fn beginner_section_open(beginner_mode: bool, searching: bool) -> (bool, Option<bool>) {
    if !beginner_mode {
        (true, None)
    } else if searching {
        (true, Some(true))
    } else {
        (false, None)
    }
}

/// Section title under Beginner density: a filter-revealed Beginner
/// section carries the `· Advanced` chip the density rule promises.
fn beginner_section_title(beginner_mode: bool, searching: bool, title: &str) -> String {
    if beginner_mode && searching {
        format!("{title} · Advanced")
    } else {
        title.to_owned()
    }
}

/// A fresh terrain seed for the §6.3 dice button: clock nanos folded
/// into the seed DragValue's 0..=1_000_000 range. The editor has no RNG
/// service; the test fixtures already use this time-nanos pattern for
/// unique temp dirs, and a seed only needs to differ from the last one.
fn random_terrain_seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(1337);
    terrain_seed_from_nanos(nanos)
}

fn terrain_seed_from_nanos(nanos: u128) -> u64 {
    (nanos % 1_000_000) as u64
}

/// Whether the advanced fog fields (sky-blend, height falloff, base
/// height) render: always in Pro; in Beginner only when the filter
/// search actually matches Fog (an empty query does not count, even
/// though `section_matches` treats it as a match for whole sections).
fn fog_advanced_visible(beginner_mode: bool, query: &str) -> bool {
    !beginner_mode || (!query.trim().is_empty() && properties::section_matches("Fog", query))
}

/// Inspector empty-state density (UI_SPEC §10.1): Beginner gets the full
/// summary card with quick actions; Pro collapses it to a single quiet
/// counts line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EmptyStateDensity {
    BeginnerCard,
    ProQuietLine,
}

fn empty_state_density(beginner_mode: bool) -> EmptyStateDensity {
    if beginner_mode {
        EmptyStateDensity::BeginnerCard
    } else {
        EmptyStateDensity::ProQuietLine
    }
}

/// One entry of the workspace pill strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkspacePill {
    Named(Workspace),
    /// Manually rearranged docks matching no named workspace.
    Custom,
}

/// The pill strip for the current arrangement: the four named workspaces,
/// plus `Custom` when the arrangement matches none of them (the honest
/// replacement for the former silent no-highlight).
fn workspace_pills(active: Option<Workspace>) -> Vec<WorkspacePill> {
    let mut pills: Vec<WorkspacePill> = [
        Workspace::Studio,
        Workspace::WorldLab,
        Workspace::RenderLab,
        Workspace::GameStudio,
    ]
    .iter()
    .map(|workspace| WorkspacePill::Named(*workspace))
    .collect();
    if active.is_none() {
        pills.push(WorkspacePill::Custom);
    }
    pills
}

fn workspace_tabs(ui: &mut Ui, state: &mut EditorState) {
    let active = current_workspace(state);
    // AI configuration is not a workspace: it lives in Settings (AI &
    // Automation), reached from the app-bar MCP button.
    for pill in workspace_pills(active) {
        match pill {
            WorkspacePill::Named(workspace) => {
                if design::pill_tab_button(
                    ui,
                    workspace_label(workspace),
                    active == Some(workspace),
                ) {
                    apply_workspace(state, workspace);
                }
            }
            // Custom: muted (never the accent-filled active style), and
            // clicking it changes nothing — switching a named workspace
            // above is the way back.
            WorkspacePill::Custom => {
                let _ = design::pill_tab_button_tooltipped(
                    ui,
                    "Custom",
                    false,
                    CUSTOM_WORKSPACE_TOOLTIP,
                );
            }
        }
    }
}

fn workspace_label(workspace: Workspace) -> &'static str {
    workspace.label()
}

/// The §4.2 glyph for a command, where the command has an exact icon home
/// (File/Edit/View menu items, asset-browser actions, Make prefab). `None`
/// for commands with no §4.2 glyph: those stay text-only rather than
/// borrowing a wrong glyph.
fn command_icon(id: CommandId) -> Option<&'static str> {
    Some(match id {
        CommandId::NewProject => "file-new",
        CommandId::OpenProject | CommandId::OpenSelectedAsset => "file-open",
        CommandId::SaveScene => "file-save",
        CommandId::NewScene => "file-new",
        CommandId::CloseEditor => "file-close",
        CommandId::ImportAsset => "file-import",
        CommandId::RescanAssetDatabase => "asset-rescan",
        CommandId::Undo => "undo",
        CommandId::Redo => "redo",
        CommandId::RenameSelected => "rename",
        CommandId::DuplicateSelected => "duplicate",
        CommandId::DeleteSelected => "delete",
        CommandId::FocusSelected => "camera-focus",
        CommandId::MakePrefab => "prefab-box",
        CommandId::OpenSettings => "settings-gear",
        CommandId::OpenMcpSettings => "ai-server",
        CommandId::ResetLayout => "settings-reset-layout",
        CommandId::PlayStart | CommandId::PlayResume => "transport-play",
        CommandId::PlayPause => "transport-pause",
        CommandId::PlayStop => "transport-stop",
        CommandId::SelectAssetsTab => "folder",
        CommandId::SelectProfilerTab => "ai-activity",
        CommandId::SelectAnimationTab => "transport-loop",
        CommandId::SelectScriptTab => "entity-script",
        CommandId::SelectRendersTab => "render-gallery",
        _ => return None,
    })
}

fn command_button(ui: &mut Ui, state: &mut EditorState, id: CommandId, label: &str) -> bool {
    let enabled = commands::is_enabled(id, state);
    // Icon + label where the command has a §4.2 glyph; the text label
    // (with any shortcut hint) is kept either way, and is itself the
    // fallback when the icon texture is unavailable.
    let image = command_icon(id).and_then(|icon| {
        let tint = if enabled {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        design::icon_image(ui.ctx(), icon, 16.0, tint)
    });
    let clicked = match image {
        Some(image) => ui
            .add_enabled(enabled, egui::Button::image_and_text(image, label))
            .clicked(),
        None => ui.add_enabled(enabled, egui::Button::new(label)).clicked(),
    };
    if clicked {
        commands::execute(CommandRequest::new(id), state, ui.ctx());
    }
    clicked
}

fn mixed_label(
    mixed: &BTreeSet<properties::PropertyKey>,
    key: properties::PropertyKey,
    label: &str,
) -> String {
    if mixed.contains(&key) {
        format!("{label} (mixed)")
    } else {
        label.to_owned()
    }
}

fn revert_tooltip(key: properties::PropertyKey) -> String {
    let descriptor = key.descriptor();
    format!("Revert {} to {}", descriptor.label, descriptor.default)
}

fn menu_command(ui: &mut Ui, state: &mut EditorState, id: CommandId) -> bool {
    let label = shortcut_hint(ui.ctx(), id, commands::spec(id).title);
    let clicked = command_button(ui, state, id, &label);
    if clicked {
        ui.close();
    }
    clicked
}

fn shortcut_hint(context: &Context, id: CommandId, label: &str) -> String {
    commands::spec(id)
        .shortcuts
        .first()
        .map(|accelerator| {
            format!(
                "{label} ({})",
                context.format_shortcut(&accelerator.shortcut)
            )
        })
        .unwrap_or_else(|| label.to_owned())
}

/// Beginner/Pro tool-rail width (UI_SPEC §10.1): 72pt with a text label
/// under each glyph in Beginner, 52pt icon-only in Pro.
fn tool_rail_width_pt(beginner_mode: bool) -> f32 {
    if beginner_mode { 72.0 } else { 52.0 }
}

/// One tool of the left rail: a full-width glossy chip that is accent-filled
/// while the tool is active, with the glyph centred (the beginner label goes
/// underneath).
fn rail_tool_button(
    ui: &mut Ui,
    icon: &'static str,
    tooltip: &str,
    selected: bool,
    enabled: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let hovered = response.hovered() && enabled;
    let painter = ui.painter_at(rect);
    let radius = egui::CornerRadius::same(design::CONTROL_RADIUS);
    let inner = rect.shrink(1.0);
    if selected {
        painter.rect_filled(
            inner,
            radius,
            Color32::from_rgba_unmultiplied(18, 158, 190, 130),
        );
        painter.rect_stroke(
            inner,
            radius,
            Stroke::new(design::HAIRLINE_PT, ACCENT),
            egui::StrokeKind::Inside,
        );
        painter.hline(
            inner.x_range(),
            inner.top() + 1.0,
            Stroke::new(design::HAIRLINE_PT, Color32::from_white_alpha(70)),
        );
    } else if hovered {
        painter.rect_filled(inner, radius, ui.visuals().widgets.hovered.bg_fill);
    }
    let tint = if !enabled {
        ui.visuals().weak_text_color()
    } else if selected {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let icon_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
    design::draw_svg_icon_at(ui, icon_rect, icon, tint);
    enabled && response.on_hover_text(tooltip).clicked()
}

/// The vertical tool rail at the left edge of the workspace.
///
/// It carries the transform tools at the point of the work — next to the
/// hierarchy they act on — instead of only in the top toolbar. Every button
/// runs the same command as its toolbar twin, so the two never disagree.
/// Beginner mode (§10.1 density rule) widens the rail and labels each
/// glyph underneath; Pro keeps the icon-only 52pt rail byte-for-byte.
fn tool_rail_panel(root: &mut Ui, state: &mut EditorState) {
    let beginner = state.preferences.beginner_mode;
    egui::Panel::left("tool_rail")
        .exact_size(tool_rail_width_pt(beginner))
        .frame(design::panel_frame(root.visuals().dark_mode))
        .show(root, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                for (icon, tool, command, tooltip) in [
                    (
                        "tool-move",
                        TransformTool::Translate,
                        CommandId::TransformMove,
                        "Move tool (W)",
                    ),
                    (
                        "tool-rotate",
                        TransformTool::Rotate,
                        CommandId::TransformRotate,
                        "Rotate tool (E)",
                    ),
                    (
                        "tool-scale",
                        TransformTool::Scale,
                        CommandId::TransformScale,
                        "Scale tool (R)",
                    ),
                    (
                        "tool-sculpt",
                        TransformTool::Sculpt,
                        CommandId::TransformSculpt,
                        "Sculpt terrain (drag on a terrain; Shift lowers)",
                    ),
                ] {
                    if rail_tool_button(
                        ui,
                        icon,
                        tooltip,
                        state.transform_tool == tool,
                        commands::is_enabled(command, state),
                    ) {
                        commands::execute(CommandRequest::new(command), state, ui.ctx());
                    }
                    if beginner {
                        ui.label(RichText::new(tool.as_str()).weak().small());
                    }
                    ui.add_space(4.0);
                }
                design::separator(ui);
                // Focusing the selection belongs with the tools that move it:
                // frame first, then adjust.
                if rail_tool_button(
                    ui,
                    "camera-focus",
                    "Frame selected in viewport",
                    false,
                    commands::is_enabled(CommandId::FocusSelected, state),
                ) {
                    commands::execute(
                        CommandRequest::new(CommandId::FocusSelected),
                        state,
                        ui.ctx(),
                    );
                }
                if beginner {
                    ui.label(RichText::new("Frame").weak().small());
                }
            });
        });
}

/// Layout-computation-time dock state for one window size (UI_SPEC §2.2).
///
/// Derived per frame from the stored preferences and the current window
/// size; it is never written back. Widths that differ from the stored
/// widths carry their `*_clamped` flag so the panels skip recording them
/// (persisted-layout safety: resizing back up restores the user widths).
#[derive(Clone, Copy, Debug, PartialEq)]
struct EffectiveDockLayout {
    show_hierarchy: bool,
    hierarchy_width: f32,
    hierarchy_min_width: f32,
    /// The widest the Scene panel may be dragged here (the viewport floor).
    hierarchy_max_width: f32,
    hierarchy_clamped: bool,
    show_inspector: bool,
    inspector_width: f32,
    inspector_min_width: f32,
    /// The widest the Inspector may be dragged here (the viewport floor).
    inspector_max_width: f32,
    inspector_clamped: bool,
    show_bottom: bool,
    bottom_tab_bar_only: bool,
    bottom_height: f32,
    /// The tallest the bottom dock may be dragged here (the viewport-share cap).
    bottom_max_height: f32,
    bottom_clamped: bool,
    minimal_mode: bool,
    hierarchy_overlay_available: bool,
    inspector_overlay_available: bool,
    bottom_overlay_available: bool,
}

/// Breakpoints (points) from UI_SPEC §2.2, evaluated per frame.
const DOCK_WIDE_MIN_PT: f32 = 1280.0;
const DOCK_MID_MIN_PT: f32 = 900.0;
const DOCK_MINIMAL_BELOW_PT: f32 = 640.0;
/// Hierarchy floor below the 900–1280pt band (the task fallback's 200pt
/// scene-tree minimum; the band itself enforces the spec's 232pt).
const HIERARCHY_MIN_PT: f32 = 200.0;
/// §2.2: hierarchy min-width 232pt enforced in the 900–1280pt band.
const HIERARCHY_BAND_MIN_PT: f32 = 232.0;
/// Inspector floor in narrow bands (task fallback minimum).
const INSPECTOR_MIN_PT: f32 = 240.0;
/// §2.1 display clamp: panels must not stretch absurdly on huge screens
/// (the storage clamp in `FixedDockLayout` stays 960pt).
const INSPECTOR_DISPLAY_MAX_PT: f32 = 480.0;
/// §2.2: bottom dock capped at 160pt in the 900–1280pt band.
const BOTTOM_BAND_CAP_PT: f32 = 160.0;
/// §2.2 height rule: below 480pt of window height the bottom dock's
/// content hides (here: collapses to its tab bar, see below).
const BOTTOM_HIDDEN_BELOW_HEIGHT_PT: f32 = 480.0;
/// Height of the tab-bar-only bottom dock (tabs row + card padding).
const BOTTOM_TAB_BAR_HEIGHT_PT: f32 = 46.0;
/// The viewport keeps at least this fraction of the window width (§2.2
/// priority: panels shrink to their minima before the viewport does).
const VIEWPORT_MIN_FRACTION: f32 = 0.4;
/// App bar + status bar heights the bottom-dock height clamp reserves.
const APP_BAR_HEIGHT_PT: f32 = design::tokens::TOP_BAR_HEIGHT;
const STATUS_BAR_HEIGHT_PT: f32 = design::tokens::STATUS_BAR_HEIGHT;
/// The viewport keeps at least this share of the workspace height (window
/// height minus the top bar and the status bar): the bottom dock is capped
/// at the remaining 40% so the centre viewport always stays the largest
/// surface, even when a stored height from a taller window is larger.
const VIEWPORT_MIN_SHARE_OF_WORKSPACE: f32 = 0.60;

/// UI_SPEC §2.2 panel-collapse breakpoints as a pure function of the
/// stored visibility/widths and the current window size (points).
///
/// Deviation notes, per the task brief's fallback where §2.2 is silent:
/// - §2.2's <480pt-height "bottom dock defaults hidden" is implemented
///   as tab-bar-only (tabs stay reachable, content hides) rather than
///   removing the panel entirely; the stored flag is untouched either way.
/// - §2.2's minimal-mode (<640pt) and 640–900pt hierarchy overlays are
///   the app-bar toggle overlays in `hierarchy_overlay` etc., not stored
///   visibility flips.
/// - At ≥1280pt §2.2 says "everything as stored", subject to the §2.1
///   480pt inspector display clamp and the viewport-width floor, without
///   which stored 960pt panels would squeeze the viewport off-screen.
#[allow(clippy::too_many_arguments)]
fn effective_dock_layout(
    stored_show_hierarchy: bool,
    stored_show_inspector: bool,
    stored_show_bottom: bool,
    stored_hierarchy_width: f32,
    stored_inspector_width: f32,
    stored_bottom_height: f32,
    window_width: f32,
    window_height: f32,
    rail_width: f32,
) -> EffectiveDockLayout {
    let width = if window_width.is_finite() && window_width > 0.0 {
        window_width
    } else {
        1920.0
    };
    let height = if window_height.is_finite() && window_height > 0.0 {
        window_height
    } else {
        1080.0
    };
    let rail = if rail_width.is_finite() && rail_width > 0.0 {
        rail_width
    } else {
        0.0
    };
    let minimal_mode = width < DOCK_MINIMAL_BELOW_PT;
    let in_band_900_1280 = (DOCK_MID_MIN_PT..DOCK_WIDE_MIN_PT).contains(&width);

    // Side-panel widths: spec floors/caps first, then shrink toward the
    // floors in priority order (hierarchy, then inspector) so the
    // viewport keeps >= VIEWPORT_MIN_FRACTION of the window width. The
    // floors win over the exact fraction at the 900pt edge (232+240 at
    // 900pt leaves a 356pt / 39.6% viewport) — §2.2's band minima are
    // normative there.
    let hierarchy_floor = if in_band_900_1280 {
        HIERARCHY_BAND_MIN_PT
    } else {
        HIERARCHY_MIN_PT
    };
    let mut hierarchy_width = stored_hierarchy_width.clamp(
        FixedDockLayout::MIN_PANEL_WIDTH,
        FixedDockLayout::MAX_PANEL_WIDTH,
    );
    if width < DOCK_WIDE_MIN_PT {
        hierarchy_width = hierarchy_width.max(hierarchy_floor);
    }
    let mut inspector_width = stored_inspector_width.clamp(
        FixedDockLayout::MIN_PANEL_WIDTH,
        FixedDockLayout::MAX_PANEL_WIDTH,
    );
    if width < DOCK_WIDE_MIN_PT {
        inspector_width = inspector_width.clamp(INSPECTOR_MIN_PT, INSPECTOR_DISPLAY_MAX_PT);
    } else {
        inspector_width = inspector_width.min(INSPECTOR_DISPLAY_MAX_PT);
    }
    let panel_budget = (width - rail - width * VIEWPORT_MIN_FRACTION).max(0.0);
    let mut excess = hierarchy_width + inspector_width - panel_budget;
    if excess > 0.0 {
        let shrink_hierarchy = excess.min((hierarchy_width - hierarchy_floor).max(0.0));
        hierarchy_width -= shrink_hierarchy;
        excess -= shrink_hierarchy;
    }
    if excess > 0.0 {
        let shrink_inspector = excess.min((inspector_width - INSPECTOR_MIN_PT).max(0.0));
        inspector_width -= shrink_inspector;
    }
    // The widest each side panel may be dragged at this window size: the
    // viewport keeps its floor, so the splitter is capped there instead of
    // accepting a drag that the next frame would undo.
    let viewport_floor = width * VIEWPORT_MIN_FRACTION;
    let hierarchy_max_width = (width - rail - inspector_width - viewport_floor).clamp(
        FixedDockLayout::MIN_PANEL_WIDTH,
        FixedDockLayout::MAX_PANEL_WIDTH,
    );
    let inspector_max_width = (width - rail - hierarchy_width - viewport_floor).clamp(
        FixedDockLayout::MIN_PANEL_WIDTH,
        FixedDockLayout::MAX_PANEL_WIDTH,
    );

    // Bottom dock: §2.2 band cap, then the height rules. The viewport-share
    // cap keeps the centre viewport the largest surface at every height:
    // the bottom dock never exceeds 40% of the workspace height. The stored
    // height is untouched, so a taller window restores it.
    let mut bottom_height = stored_bottom_height.clamp(
        FixedDockLayout::MIN_BOTTOM_HEIGHT,
        FixedDockLayout::MAX_BOTTOM_HEIGHT,
    );
    let workspace_height = (height - APP_BAR_HEIGHT_PT - STATUS_BAR_HEIGHT_PT).max(0.0);
    let bottom_max_height = (workspace_height * (1.0 - VIEWPORT_MIN_SHARE_OF_WORKSPACE)).clamp(
        FixedDockLayout::MIN_BOTTOM_HEIGHT,
        FixedDockLayout::MAX_BOTTOM_HEIGHT,
    );
    let mut bottom_tab_bar_only = false;
    if stored_show_bottom && !minimal_mode {
        if height < BOTTOM_HIDDEN_BELOW_HEIGHT_PT {
            bottom_tab_bar_only = true;
            bottom_height = BOTTOM_TAB_BAR_HEIGHT_PT;
        } else {
            if in_band_900_1280 {
                bottom_height = bottom_height.min(BOTTOM_BAND_CAP_PT);
            }
            bottom_height = bottom_height.min(bottom_max_height);
        }
    }

    EffectiveDockLayout {
        // §2.2: hierarchy hidden (effective) below 900pt; reachable via
        // the app-bar overlay toggle (`hierarchy_overlay_available`).
        show_hierarchy: stored_show_hierarchy && width >= DOCK_MID_MIN_PT,
        hierarchy_width,
        hierarchy_min_width: if width < DOCK_WIDE_MIN_PT {
            hierarchy_floor
        } else {
            FixedDockLayout::MIN_PANEL_WIDTH
        },
        hierarchy_max_width,
        hierarchy_clamped: (hierarchy_width - stored_hierarchy_width).abs() > 0.5,
        // §2.2 minimal mode (<640pt): viewport + app bar + status bar
        // only; inspector/bottom become app-bar toggle overlays.
        show_inspector: stored_show_inspector && !minimal_mode,
        inspector_width,
        inspector_min_width: if width < DOCK_WIDE_MIN_PT {
            INSPECTOR_MIN_PT
        } else {
            FixedDockLayout::MIN_PANEL_WIDTH
        },
        inspector_max_width,
        inspector_clamped: (inspector_width - stored_inspector_width).abs() > 0.5,
        show_bottom: stored_show_bottom && !minimal_mode,
        bottom_tab_bar_only,
        bottom_height,
        bottom_max_height,
        bottom_clamped: bottom_tab_bar_only || (bottom_height - stored_bottom_height).abs() > 0.5,
        minimal_mode,
        hierarchy_overlay_available: width < DOCK_MID_MIN_PT,
        inspector_overlay_available: minimal_mode,
        bottom_overlay_available: minimal_mode,
    }
}

/// Drive an egui panel's persisted size state to `size` before showing
/// it. egui 0.37 panels remember their outer size in `PanelState` (ctx
/// data) and after the first frame that stored size — clamped only to
/// the current range — wins over `default_size`. A size squeezed by a
/// small window therefore sticks (and previously recorded itself into
/// the stored preferences at the next wide frame). Overwriting the
/// state with the layout-computed size every frame makes the panel
/// size deterministic: the effective (possibly clamped) width while
/// small, the stored width again once the window recovers. Dragging
/// still works: a drag recomputes the size from the pointer inside
/// `Panel::show`, and the record calls track the dragged size into the
/// stored preferences, which is what we write back here next frame.
/// Whether a release is a real resize of a panel the layout drove to
/// `driven_width`: the outer width must have moved away from it.
///
/// A plain click anywhere in the app also releases the pointer, and
/// recording then would bake whatever width the layout happened to drive
/// (clamped for a small window or the viewport floor) into the preferences -
/// the panel ratcheted back to its default click by click.
fn is_panel_resize(outer_width: f32, driven_width: f32) -> bool {
    const JITTER: f32 = 2.0;
    outer_width.is_finite()
        && driven_width.is_finite()
        && (outer_width - driven_width).abs() > JITTER
        && outer_width >= FixedDockLayout::MIN_PANEL_WIDTH
}

/// Records a resized panel's outer size, read from egui's own panel state,
/// into the preferences on the frame the pointer is released.
///
/// This is the size `drive_panel_size` writes back, so a drag persists
/// exactly. The panel's response rect is not used: it carries the frame's
/// chrome (margins + separator), whose width differs between contexts.
/// `driven_size` is what the layout drove the panel to this frame: a release
/// that did not move the panel away from it is not a resize, so a plain
/// click records nothing (the stored preference is never overwritten by a
/// clamped layout value). A drag that reached the panel's max size (the
/// viewport-share cap) is clamped, so the pointer can end up far from the
/// panel edge; the size check alone still recognises it as a real resize.
fn record_dragged_panel_size(
    root: &Ui,
    id_salt: &str,
    axis: usize,
    driven_size: f32,
    record: impl FnOnce(&mut EditorState, f32),
    state: &mut EditorState,
) {
    let id = root.scope_id().with_salt(egui::IdSalt::new(id_salt));
    let Some(panel_state) = egui::PanelState::load(root.ctx(), id) else {
        return;
    };
    let rect = panel_state.outer_rect;
    let size = if axis == 0 {
        rect.width()
    } else {
        rect.height()
    };
    if is_panel_resize(size, driven_size) {
        record(state, size);
    }
}

/// Persisted state id of a dock panel, mirroring `Panel::new`'s derivation
/// (root scope + IdSalt of the panel's id string).
fn panel_state_id(root: &Ui, id_salt: &str) -> Id {
    root.scope_id().with_salt(egui::IdSalt::new(id_salt))
}

/// Moves a panel's stored outer rect to `size`, keeping its fixed edge.
fn set_panel_outer_size(rect: &mut Rect, axis: usize, align_end: bool, size: f32) {
    *rect = if axis == 0 {
        if align_end {
            Rect::from_min_max(Pos2::new(rect.max.x - size, rect.min.y), rect.max)
        } else {
            Rect::from_min_max(rect.min, Pos2::new(rect.min.x + size, rect.max.y))
        }
    } else if align_end {
        Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - size), rect.max)
    } else {
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + size))
    };
}

fn drive_panel_size(root: &Ui, id_salt: &str, axis: usize, align_end: bool, size: f32) {
    let ctx = root.ctx();
    let id = panel_state_id(root, id_salt);
    let resize_id = id.with("__resize");
    // Never fight a real resize-handle drag: while that gesture is active,
    // egui's Panel owns the size and the record call after the show persists
    // it. A plain press or release anywhere else must not stop the drive:
    // content-driven panel widths made the docks jump under the pointer on
    // every click (which broke double-clicks when a list row shifted between
    // the two clicks).
    if ctx.is_being_dragged(resize_id) || ctx.dragged_id() == Some(resize_id) {
        return;
    }
    let Some(mut panel_state) = egui::PanelState::load(ctx, id) else {
        return;
    };
    set_panel_outer_size(&mut panel_state.outer_rect, axis, align_end, size);
    ctx.data_mut(|data| data.insert_persisted(id, panel_state));
}

/// Settles a dock panel after `Panel::show`.
///
/// Only a resize-handle drag (or the frame it is released) may change the
/// stored size, and only that size is recorded into preferences. On every
/// other frame the stored outer rect is pinned back to the layout-driven
/// size, so a widget that briefly demands extra width can never ratchet the
/// dock wider one click at a time.
fn finish_panel(
    root: &Ui,
    id_salt: &str,
    axis: usize,
    align_end: bool,
    driven_size: f32,
    record: impl FnOnce(&mut EditorState, f32),
    state: &mut EditorState,
) {
    let ctx = root.ctx();
    let id = panel_state_id(root, id_salt);
    let resize_id = id.with("__resize");
    let response = ctx.read_response(resize_id);
    let stopped = response.as_ref().is_some_and(|r| r.drag_stopped());
    let dragging =
        ctx.is_being_dragged(resize_id) || response.as_ref().is_some_and(|r| r.dragged());
    if stopped {
        record_dragged_panel_size(root, id_salt, axis, driven_size, record, state);
        return;
    }
    if dragging {
        return;
    }
    if let Some(mut panel_state) = egui::PanelState::load(ctx, id) {
        set_panel_outer_size(&mut panel_state.outer_rect, axis, align_end, driven_size);
        ctx.data_mut(|data| data.insert_persisted(id, panel_state));
    }
}

fn hierarchy_panel(root: &mut Ui, state: &mut EditorState, effective: &EffectiveDockLayout) {
    // Persisted-layout safety (§2.2): a clamped width is derived at layout
    // time only - recording it would overwrite the user's stored width on
    // every small-window frame. Only a real resize-handle drag records a new
    // width, read from egui's own panel state on the release frame.
    drive_panel_size(root, "hierarchy", 0, false, effective.hierarchy_width);
    egui::Panel::left("hierarchy")
        .resizable(true)
        .default_size(effective.hierarchy_width)
        .min_size(effective.hierarchy_min_width)
        .max_size(effective.hierarchy_max_width)
        .frame(design::panel_frame(root.visuals().dark_mode))
        .show(root, |ui| hierarchy_content(ui, state));
    finish_panel(
        root,
        "hierarchy",
        0,
        false,
        effective.hierarchy_width,
        |state, width| state.record_hierarchy_width(width),
        state,
    );
}

/// Claim the whole area a dock panel was given.
///
/// egui sizes a panel to its content, not to the size the user dragged: a
/// console with few rows, or an inspector whose rows are narrower than the
/// panel, made the frame shrink back to the content's natural size. The
/// layout recorder then stored that shrunk size as the panel's preference,
/// so the next frame reset the drag and the resize handle appeared dead.
/// Forcing the content minimum to the available area keeps the dragged
/// size, so the recorded width/height is the one the user chose.
fn fill_dock(ui: &mut Ui) {
    let available = ui.available_size();
    ui.set_min_size(egui::vec2(available.x.max(0.0), available.y.max(0.0)));
}

fn hierarchy_content(ui: &mut Ui, state: &mut EditorState) {
    fill_dock(ui);
    design::panel_heading_with_icon(ui, Some("entity-empty"), "Scene", Some("scene tree"));
    // Search with a clear button (UI_SPEC §5.3); the match count
    // rides in the counts line below and hides at zero.
    let mut search_focused = false;
    ui.horizontal(|ui| {
        let query_active = !state.hierarchy_search.trim().is_empty();
        let spacing = ui.spacing().item_spacing.x;
        // Reserve the clear button (when shown) and the panel's close button
        // plus their item spacing before sizing the search field. Sizing the
        // field to the full available width left the close button outside the
        // row, which widened the hierarchy panel by 7-8 pt every frame.
        let clear_width = if query_active { 26.0 + spacing } else { 0.0 };
        let close_reserve = 26.0 + spacing + 2.0;
        let search_width = (ui.available_width() - clear_width - close_reserve).max(48.0);
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.hierarchy_search)
                .hint_text("Filter nodes...")
                .desired_width(search_width),
        );
        search_focused = response.has_focus();
        if query_active && design::svg_icon_button(ui, "close", "Clear filter", false, true) {
            state.hierarchy_search.clear();
        }
        // The reference's panel close affordance: hides the dock (the View
        // menu brings it back).
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if design::svg_icon_button(ui, "close", "Close the Scene panel", false, true) {
                state.set_hierarchy_visible(false);
            }
        });
    });

    // Rows are collected once, before the scroll area, so the
    // counts line and the Ctrl+A handler share this frame's list
    // instead of rebuilding the (cached) index walk per widget.
    let (rows, total, matches) = hierarchy_rows(state);
    let mut counts = format!(
        "{} nodes · {} selected",
        state.scene.entities.len(),
        state.selected_count()
    );
    if matches > 0 {
        counts.push_str(&format!(" · {matches} matches"));
    }
    ui.label(RichText::new(counts).weak().small());

    // Ctrl+A selects the visible rows while the pointer is over
    // this panel and no text field owns the keyboard (UI_SPEC
    // §5.3). The search field and inline rename keep native
    // select-all-text behaviour.
    let pointer_over_panel = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|pos| ui.available_rect_before_wrap().contains(pos));
    if !search_focused
        && state.rename_target.is_none()
        && pointer_over_panel
        && ui.input(|input| {
            (input.modifiers.ctrl || input.modifiers.command) && input.key_pressed(egui::Key::A)
        })
    {
        let visible: Vec<vela_core::EntityId> = rows.iter().map(|row| row.id).collect();
        state.select_all_visible(&visible);
    }
    design::separator(ui);

    // Wrapped: at spec-minimum panel widths the buttons alone exceed
    // the panel, and a horizontal row allocating past the panel edge
    // expands the panel frame rect (see the gutter note in
    // `hierarchy_row`).
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Add").weak());
        egui::ComboBox::from_id_salt("add-entity")
            .selected_text("Object")
            .show_ui(ui, |ui| {
                for (label, command) in [
                    // The manual group creator (UI_SPEC §5.1).
                    ("Group (empty parent)", CommandId::AddEmpty),
                    ("Mesh cube", CommandId::AddCube),
                    ("Mesh plane", CommandId::AddPlane),
                    ("Camera", CommandId::AddCamera),
                    ("Light", CommandId::AddLight),
                    ("Terrain island", CommandId::AddTerrain),
                ] {
                    if ui.selectable_label(false, label).clicked() {
                        commands::execute(CommandRequest::new(command), state, ui.ctx());
                    }
                }
            });
        command_button(ui, state, CommandId::MakePrefab, "Make prefab");
        outliner_group_menu(ui, state);
        // Truncating: in a horizontal row an untruncated label allocates
        // its natural width past the panel edge, which expands the
        // panel ui's rect — and every scroll row after it then fills
        // the grown width, inflating the panel frame to its max size.
        ui.add(
            egui::Label::new(
                RichText::new("Drag nodes onto a parent to reparent")
                    .weak()
                    .small(),
            )
            .truncate(),
        );
    });
    design::separator(ui);

    egui::ScrollArea::vertical().show(ui, |ui| {
        let root_response = ui.selectable_label(false, "Scene (root)");
        if root_response
            .dnd_release_payload::<Vec<vela_core::EntityId>>()
            .is_some()
        {
            reparent_payload(state, None);
        }
        design::separator(ui);

        if rows.is_empty() {
            design::empty_state(ui, "No nodes found", "Add a node or clear the filter.");
        }
        for row in &rows {
            hierarchy_row(ui, state, row);
        }
        if total > HIERARCHY_VISIBLE_ROWS {
            ui.label(
                RichText::new(format!(
                    "Showing {} of {total} nodes — use the filter to narrow the list",
                    HIERARCHY_VISIBLE_ROWS
                ))
                .weak()
                .small(),
            );
        }
    });
    // The old Rename/Duplicate/Delete/Focus footer row is deleted
    // (UI_SPEC §5.3): those actions live in the row context menu,
    // the Edit menu and shortcuts; the reclaimed height goes to rows.
}

struct HierarchyRow {
    id: vela_core::EntityId,
    name: String,
    depth: usize,
    visible: bool,
    locked: bool,
    has_children: bool,
    /// Direct children count, shown on the count chip (UI_SPEC §5.2).
    child_count: usize,
    /// Group-like parent (only a Transform, with children; §5.1).
    is_group: bool,
    /// Effective expansion for the chevron: the stored expansion, or —
    /// while searching — kept ancestors of matches, which expand
    /// temporarily without mutating the stored set (§5.3).
    expanded_effective: bool,
}

/// Maximum rows drawn in one frame; large imported scenes must not lock the UI.
const HIERARCHY_VISIBLE_ROWS: usize = 200;

/// The visible rows, the total node count behind them, and the number of
/// name matches for the current filter (0 when not searching).
fn hierarchy_rows(state: &mut EditorState) -> (Vec<HierarchyRow>, usize, usize) {
    let query = state.hierarchy_search.trim().to_ascii_lowercase();
    // The index of the tree is kept in the state and rebuilt only when the
    // hierarchy changes. The forest scene has 113,703 entities, and walking them
    // every frame cost more than the rest of the editor put together.
    let index = state.hierarchy_index();
    let mut keep = BTreeSet::new();
    let mut matches = 0;
    let searching = !query.is_empty();
    if searching {
        mark_matching_branches(state, &index, None, &query, &mut keep, &mut matches);
    }
    let mut rows = Vec::new();
    let mut total = 0;
    let mut collect = HierarchyCollect {
        keep: &keep,
        searching,
        output: &mut rows,
        total: &mut total,
    };
    collect_hierarchy(state, &index, None, 0, &mut collect);
    (rows, total, matches)
}

/// Keeps matching nodes and their ancestors, so filtering never shows orphaned
/// rows, and counts the name matches for the header ("N matches").
fn mark_matching_branches(
    state: &EditorState,
    index: &HierarchyIndex,
    parent: Option<vela_core::EntityId>,
    query: &str,
    keep: &mut BTreeSet<vela_core::EntityId>,
    matches: &mut usize,
) -> bool {
    let mut any = false;
    for id in index.children(parent) {
        let children_match = mark_matching_branches(state, index, Some(*id), query, keep, matches);
        let name_matches = index.name(*id).contains(query);
        if name_matches {
            *matches += 1;
        }
        let matches = children_match || name_matches;
        if matches {
            keep.insert(*id);
            any = true;
        }
    }
    let _ = state;
    any
}

/// Accumulators for [`collect_hierarchy`] (bundled so the recursive
/// collector stays under the argument-count lint).
struct HierarchyCollect<'a> {
    keep: &'a BTreeSet<vela_core::EntityId>,
    searching: bool,
    output: &'a mut Vec<HierarchyRow>,
    total: &'a mut usize,
}

fn collect_hierarchy(
    state: &EditorState,
    index: &HierarchyIndex,
    parent: Option<vela_core::EntityId>,
    depth: usize,
    collect: &mut HierarchyCollect<'_>,
) {
    for id in index.children(parent) {
        if collect.searching && !collect.keep.contains(id) {
            continue;
        }
        *collect.total += 1;
        let expanded_effective = state.expanded_entities.contains(id)
            || (collect.searching && collect.keep.contains(id));
        if collect.output.len() < HIERARCHY_VISIBLE_ROWS {
            let entity = state.scene.entity(*id);
            let has_children = index.has_children(*id);
            collect.output.push(HierarchyRow {
                id: *id,
                name: entity
                    .as_ref()
                    .map(|entity| entity.name.clone())
                    .unwrap_or_default(),
                depth,
                visible: entity
                    .as_ref()
                    .map(|entity| entity.visible)
                    .unwrap_or(false),
                locked: entity.as_ref().map(|entity| entity.locked).unwrap_or(false),
                has_children,
                child_count: index.children(Some(*id)).len(),
                is_group: has_children
                    && entity
                        .as_ref()
                        .is_ok_and(|entity| entity_is_group_like(entity)),
                expanded_effective,
            });
        }
        // Searching temporarily expands kept ancestors (their matches must
        // be reachable) without touching the stored expansion set; clearing
        // the search restores the stored state by itself.
        if expanded_effective {
            collect_hierarchy(state, index, Some(*id), depth + 1, collect);
        }
    }
}

/// The Group-by / expand / collapse operations (UI_SPEC §5.1, §5.3),
/// shared by the panel-header menu and the row context menu. These are
/// menu actions over the state grouping operations (one undo checkpoint
/// each, logged), not `CommandId`s: the command registry is a separate
/// slice's file, and these two call sites are the complete surface.
fn outliner_group_items(ui: &mut Ui, state: &mut EditorState) {
    if ui
        .button("Group by prefix")
        .on_hover_text("Group the selection (or all roots if none) by name prefix")
        .clicked()
    {
        state.group_selected(GroupingRule::Prefix);
        ui.close();
    }
    if ui
        .button("Group by type")
        .on_hover_text("Group the selection (or all roots if none) by component kind")
        .clicked()
    {
        state.group_selected(GroupingRule::Type);
        ui.close();
    }
    if ui
        .button("Ungroup")
        .on_hover_text("Lift a selected group's children to its parent and delete the group")
        .clicked()
    {
        state.ungroup_selected();
        ui.close();
    }
    ui.separator();
    if ui.button("Expand all").clicked() {
        state.expand_all_outliner();
        ui.close();
    }
    if ui.button("Collapse all").clicked() {
        state.collapse_all_outliner();
        ui.close();
    }
}

/// The panel-header overflow menu (`more`): Group by…, Ungroup, expand
/// and collapse everything.
fn outliner_group_menu(ui: &mut Ui, state: &mut EditorState) {
    design::draw_svg_icon(ui, "more", 16.0, ui.visuals().text_color());
    ui.menu_button("Group", |ui| {
        outliner_group_items(ui, state);
    });
}

/// Row anatomy (UI_SPEC §5.2, 24pt): `[indent 16/depth] [chevron 16]
/// [type icon 16] [name] [count chip] … [eye 20][lock 20]`. The eye/lock
/// gutter is fixed, but glyphs paint only on hover/selected/hidden/
/// locked, so the always-on buttons that ate a quarter of every row are
/// gone; hovering the invisible gutter paints the glyph in the same
/// frame because the allocation's hover state is read before painting.
fn hierarchy_row(ui: &mut Ui, state: &mut EditorState, row: &HierarchyRow) {
    let desired_id = ui.scope_id().with(("hierarchy-row", row.id.raw()));
    ui.horizontal(|ui| {
        ui.add_space(row.depth as f32 * 16.0);
        if row.has_children {
            let (rect, response) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::click());
            design::draw_svg_icon_at(
                ui,
                rect,
                if row.expanded_effective {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                ui.visuals().text_color(),
            );
            let response = response.on_hover_text(if row.expanded_effective {
                "Collapse"
            } else {
                "Expand"
            });
            if response.clicked() {
                state.set_outliner_expanded(row.id, !state.expanded_entities.contains(&row.id));
            }
        } else {
            ui.add_space(16.0);
        }

        if state.rename_target == Some(row.id) {
            let mut text = state.rename_buffer.clone();
            let response = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .id(desired_id)
                    .desired_width(160.0),
            );
            response.request_focus();
            state.rename_buffer = text;
            if ui.input(|input| input.key_pressed(egui::Key::Enter)) || response.lost_focus() {
                let name = state.rename_buffer.clone();
                state.rename_selection(name);
                state.rename_target = None;
            } else if ui
                .ctx()
                .input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
            {
                // Consume (not just observe) so no other layer can
                // also act on this press: exactly one Esc layer per
                // press (UI_SPEC §1.6).
                state.rename_target = None;
            }
            return;
        }

        let kind = entity_row_kind(state, row);
        let kind_label = kind.label();
        let (icon_rect, icon_response) =
            ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
        design::draw_svg_icon_at(
            ui,
            icon_rect,
            entity_row_icon_id(state, row),
            ui.visuals().weak_text_color(),
        );
        icon_response.on_hover_text(format!("{kind_label} · #{}", row.id));

        let selected = state.selected_ids.contains(&row.id);
        let mut name = RichText::new(&row.name);
        if !row.visible {
            // Hidden = muted + italic; locked = muted (UI_SPEC §5.2).
            name = name
                .color(ui.visuals().weak_text_color())
                .font(design::fira_italic(design::FONT_BODY));
        } else if row.locked {
            name = name.color(ui.visuals().weak_text_color());
        }
        let response = ui
            .selectable_label(selected, name)
            .on_hover_text(format!("{kind_label} · #{} · {}", row.id, row.name));
        if response.clicked() {
            let modifiers = ui.input(|input| input.modifiers);
            let ordered: Vec<vela_core::EntityId> = hierarchy_rows(state)
                .0
                .into_iter()
                .map(|candidate| candidate.id)
                .collect();
            if modifiers.shift {
                state.select_range_to(row.id, &ordered);
            } else if modifiers.ctrl || modifiers.command {
                state.toggle_selected(row.id);
            } else {
                state.select_only(row.id);
            }
        }
        if response.double_clicked() {
            state.rename_target = Some(row.id);
            state.rename_buffer = row.name.clone();
        }
        response.dnd_set_drag_payload(state.selection_ids());
        // Drag-over parent tint (UI_SPEC §5.2): the row under the payload
        // is the actual drop target (drop on row = reparent under).
        if response
            .dnd_hover_payload::<Vec<vela_core::EntityId>>()
            .is_some()
        {
            ui.painter().rect_filled(
                response.rect.shrink(1.0),
                design::RADIUS_INSET as f32,
                Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 46),
            );
        }
        if let Some(payload) = response.dnd_release_payload::<Vec<vela_core::EntityId>>()
            && !payload.contains(&row.id)
        {
            reparent_payload(state, Some(row.id));
        }
        response.context_menu(|ui| {
            if design::svg_icon_text_button(ui, "rename", "Rename (F2)", true, "") {
                state.rename_target = Some(row.id);
                state.rename_buffer = row.name.clone();
            }
            if design::svg_icon_text_button(ui, "duplicate", "Duplicate", true, "") {
                commands::execute(
                    CommandRequest::new(CommandId::DuplicateSelected),
                    state,
                    ui.ctx(),
                );
            }
            ui.menu_button("Group", |ui| {
                // Group operations act on the selection; a context menu on an
                // unselected row selects that row first (§5.1 selection rule).
                if !state.selected_ids.contains(&row.id) {
                    state.select_only(row.id);
                }
                outliner_group_items(ui, state);
            });
            if ui.button("Move to root").clicked() {
                reparent_payload(state, None);
            }
            if design::svg_icon_text_button(ui, "delete", "Delete", true, "") {
                commands::execute(
                    CommandRequest::new(CommandId::DeleteSelected),
                    state,
                    ui.ctx(),
                );
            }
        });

        if row.is_group || (row.has_children && !row.expanded_effective) {
            ui.label(RichText::new(row.child_count.to_string()).weak().small());
        }
        // Fixed right gutter: the eye/lock boxes always occupy their 20pt
        // slots, glyphs paint per the hover/selected/hidden/locked rule.
        // Bounded by this row's own rect, not `available_width()`: inside
        // the scroll area that reported screen-wide space, which expanded
        // the panel's frame rect to its max and squeezed the inspector
        // off-screen (the small-window defect's dock half).
        let consumed = ui.cursor().min.x - ui.max_rect().min.x;
        // One item-spacing of slack at the edge: filling flush to
        // max_rect grew the scroll content rect by a spacing per row.
        let gutter =
            (ui.max_rect().width() - consumed - 40.0 - ui.spacing().item_spacing.x).max(0.0);
        ui.add_space(gutter);
        let (eye_rect, eye_response) =
            ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::click());
        let (lock_rect, lock_response) =
            ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::click());
        let text_color = ui.visuals().text_color();
        let weak_color = ui.visuals().weak_text_color();
        let row_hovered = response.hovered();
        if row_hovered || selected || eye_response.hovered() || !row.visible {
            if row.visible {
                design::draw_svg_icon_at(ui, eye_rect, "eye", text_color);
            } else {
                design::draw_svg_icon_at(ui, eye_rect, "eye-off", weak_color);
            }
        }
        if row_hovered || selected || lock_response.hovered() || row.locked {
            // A locked entity's lock paints at 60% always: a safety signal.
            let (icon, color) = if row.locked {
                (
                    "lock",
                    Color32::from_rgba_unmultiplied(
                        text_color.r(),
                        text_color.g(),
                        text_color.b(),
                        153,
                    ),
                )
            } else {
                ("unlock", text_color)
            };
            design::draw_svg_icon_at(ui, lock_rect, icon, color);
        }
        // Spec §5.2: selection-wide when the clicked row is in the
        // selection, single-entity otherwise — the tooltip says which.
        let eye_scope = if selected {
            "applies to the selection"
        } else {
            "this entity only"
        };
        let eye_response = eye_response.on_hover_text(format!(
            "{} ({eye_scope})",
            if row.visible { "Hide" } else { "Show" }
        ));
        let lock_response = lock_response.on_hover_text(format!(
            "{} ({eye_scope})",
            if row.locked { "Unlock" } else { "Lock" }
        ));
        if eye_response.clicked() {
            if selected {
                state.set_selection_flags(!row.visible, row.locked);
            } else {
                state.set_entity_flags_for(row.id, !row.visible, row.locked);
            }
        }
        if lock_response.clicked() {
            if selected {
                state.set_selection_flags(row.visible, !row.locked);
            } else {
                state.set_entity_flags_for(row.id, row.visible, !row.locked);
            }
        }
    });
}

/// The §5.2 priority kind of a row's entity (group-ness from the row).
fn entity_row_kind(state: &EditorState, row: &HierarchyRow) -> EntityKindPriority {
    match state.scene.entity(row.id) {
        Ok(entity) => crate::state::entity_kind_priority(entity, row.is_group),
        Err(_) => EntityKindPriority::Empty,
    }
}

/// The per-component-kind type icon of a row (UI_SPEC §5.2): priority
/// kind first, then the mesh primitive glyph for plain meshes.
fn entity_row_icon_id(state: &EditorState, row: &HierarchyRow) -> &'static str {
    match entity_row_kind(state, row) {
        EntityKindPriority::Camera => "entity-camera",
        EntityKindPriority::Light => "entity-light",
        EntityKindPriority::Audio => "entity-audio",
        EntityKindPriority::Water => "water-wave",
        EntityKindPriority::Animation => "transport-loop",
        EntityKindPriority::Particles => "entity-particles",
        EntityKindPriority::Script => "entity-script",
        EntityKindPriority::Physics => "entity-physics",
        EntityKindPriority::Material => "material-layers",
        EntityKindPriority::Terrain => "entity-terrain",
        EntityKindPriority::Group => "entity-group",
        EntityKindPriority::Empty => "entity-empty",
        EntityKindPriority::Mesh => {
            let primitive = state.scene.entity(row.id).ok().and_then(|entity| {
                entity
                    .components
                    .get(&ComponentKind::Mesh)
                    .and_then(|component| match component {
                        vela_scene::Component::Mesh(mesh) => Some(mesh.primitive),
                        _ => None,
                    })
            });
            match primitive {
                Some(PrimitiveKind::Sphere) => "entity-sphere",
                Some(PrimitiveKind::Plane) => "entity-plane",
                Some(PrimitiveKind::Cylinder) => "entity-cylinder",
                Some(PrimitiveKind::Terrain) => "entity-terrain",
                _ => "entity-cube",
            }
        }
    }
}

fn entity_type_label(
    scene: &vela_scene::Scene,
    id: vela_core::EntityId,
    has_children: bool,
) -> &'static str {
    let Ok(entity) = scene.entity(id) else {
        return "Object";
    };
    let is_group = has_children && entity_is_group_like(entity);
    crate::state::entity_kind_priority(entity, is_group).label()
}

fn reparent_payload(state: &mut EditorState, parent: Option<vela_core::EntityId>) {
    if let Err(error) = state.reparent_selected(parent) {
        state.log(LogLevel::Error, format!("Reparent rejected: {error}"));
    }
}

fn inspector_panel(root: &mut Ui, state: &mut EditorState, effective: &EffectiveDockLayout) {
    // Persisted-layout safety (§2.2): see `hierarchy_panel`.
    drive_panel_size(root, "inspector", 0, true, effective.inspector_width);
    egui::Panel::right("inspector")
        .resizable(true)
        .default_size(effective.inspector_width)
        .min_size(effective.inspector_min_width)
        .max_size(effective.inspector_max_width)
        .frame(design::panel_frame(root.visuals().dark_mode))
        .show(root, |ui| inspector_content(ui, state));
    finish_panel(
        root,
        "inspector",
        0,
        true,
        effective.inspector_width,
        |state, width| state.record_inspector_width(width),
        state,
    );
}

fn inspector_content(ui: &mut Ui, state: &mut EditorState) {
    fill_dock(ui);
    design::panel_heading_with_icon(ui, Some("settings-layout"), "Inspector", None);
    let active_tab = state.preferences.layout.inspector_tab;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if design::dock_tab_button(ui, None, "Object", active_tab == InspectorDockTab::Object) {
            commands::execute(
                CommandRequest::new(CommandId::InspectorObject),
                state,
                ui.ctx(),
            );
        }
        if design::dock_tab_button(ui, None, "World", active_tab == InspectorDockTab::World) {
            commands::execute(
                CommandRequest::new(CommandId::InspectorWorld),
                state,
                ui.ctx(),
            );
        }
        if design::dock_tab_button(ui, None, "History", active_tab == InspectorDockTab::History) {
            state.set_inspector_tab(InspectorDockTab::History);
        }
        // The reference's panel close affordance: hides the dock.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if design::svg_icon_button(ui, "close", "Close the Inspector", false, true) {
                state.set_inspector_visible(false);
            }
        });
    });
    design::separator(ui);
    egui::ScrollArea::vertical()
        .id_salt("inspector-body-scroll")
        .show(ui, |ui| match state.preferences.layout.inspector_tab {
            InspectorDockTab::Object => object_inspector(ui, state),
            InspectorDockTab::World => world_inspector(ui, state),
            InspectorDockTab::History => history_panel(ui, state),
        });
}

/// The undo history: one row per step, the current state highlighted;
/// clicking a row goes there and the buttons step one at a time. The steps
/// are unlabelled - the undo stack stores scene copies, not action names.
fn history_panel(ui: &mut Ui, state: &mut EditorState) {
    let undo = state.undo_stack.len();
    let redo = state.redo_stack.len();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(undo > 0, egui::Button::new("Undo"))
            .clicked()
        {
            state.undo();
        }
        if ui
            .add_enabled(redo > 0, egui::Button::new("Redo"))
            .clicked()
        {
            state.redo();
        }
        ui.label(
            RichText::new(format!("{undo} back · {redo} forward"))
                .weak()
                .small(),
        );
    });
    design::separator(ui);
    egui::ScrollArea::vertical()
        .id_salt("history-scroll")
        .show(ui, |ui| {
            for step in (0..=undo + redo).rev() {
                let current = step == undo;
                let label = if step == 0 {
                    "Start".to_owned()
                } else {
                    format!("Step {step}")
                };
                if ui.selectable_label(current, label).clicked() && !current {
                    state.go_to_history_step(step);
                }
            }
        });
}

/// The honesty label for every CPU proof surface (UI_SPEC §9/§10,
/// RENDERER audit §6): the offline renderer raymarches terrain with a
/// sky, fog and a reflective water plane — it is not a path tracer and
/// it does not draw the full scene.
const CPU_PROOF_HONESTY: &str = "CPU terrain study: renders terrain + sky + water only. Props, trees \
     and other meshes are not in this image. No GPU is used.";

/// The Render Lab's left control column (UI_SPEC §10, Bryce steps 7-8):
/// camera framing bound to the existing editor-camera state, the
/// atmosphere preset picker bound to `artistic_presets()`, and the
/// proof size + queue action. Shown only in the Render Lab workspace;
/// Studio and World Lab keep their existing panels untouched, and the
/// centre viewport is unchanged. Beginner mode (§10.1 density rule)
/// keeps every place visible but hides the exact pixel-size fields —
/// the size presets stay.
fn render_lab_panel(root: &mut Ui, state: &mut EditorState, effective: &EffectiveDockLayout) {
    // §2.2 viewport priority: the column shrinks toward its 230pt
    // minimum (and below it only via Panel squeezing at minimal widths,
    // where `show()` hides it) instead of pushing the inspector out.
    let screen_width = root.ctx().viewport_rect().width();
    let rail_width = tool_rail_width_pt(state.preferences.beginner_mode);
    let inspector_width = if effective.show_inspector {
        effective.inspector_width
    } else {
        0.0
    };
    let budget =
        (screen_width - rail_width - inspector_width - screen_width * VIEWPORT_MIN_FRACTION)
            .max(230.0);
    let width = 284.0f32.min(budget);
    drive_panel_size(root, "render_lab_controls", 0, false, width);
    egui::Panel::left("render_lab_controls")
        .resizable(true)
        .default_size(width)
        .min_size(230.0)
        .max_size(420.0)
        .frame(design::panel_frame(root.visuals().dark_mode))
        .show(root, |ui| {
            fill_dock(ui);
            egui::ScrollArea::vertical()
                .id_salt("render-lab-controls")
                .show(ui, |ui| {
                    design::panel_heading(ui, "Render Lab", Some("CPU terrain study"));
                    ui.label(RichText::new(CPU_PROOF_HONESTY).weak().small());
                    design::property_section(ui, "render-lab-camera", "Camera", |ui| {
                        let mut position = state.editor_camera().position.to_array();
                        let (position_changed, _) = vector3_editor(ui, "Position", &mut position);
                        if position_changed {
                            state.set_editor_camera_position_target(
                                Vec3::from_array(position),
                                state.camera_target,
                            );
                        }
                        let mut target = state.camera_target.to_array();
                        let (target_changed, _) = vector3_editor(ui, "Target", &mut target);
                        if target_changed {
                            let kept_position = state.editor_camera().position;
                            state.set_editor_camera_position_target(
                                kept_position,
                                Vec3::from_array(target),
                            );
                        }
                        let distance =
                            (state.editor_camera().position - state.camera_target).length();
                        ui.label(
                            RichText::new(format!("Camera distance {distance:.1} m"))
                                .weak()
                                .small(),
                        );
                        ui.horizontal(|ui| {
                            ui.label("Vertical FOV");
                            let mut fov = state.camera_fov_degrees();
                            let response = ui.add(
                                egui::DragValue::new(&mut fov)
                                    .range(
                                        crate::state::CAMERA_FOV_MIN_DEGREES
                                            ..=crate::state::CAMERA_FOV_MAX_DEGREES,
                                    )
                                    .speed(0.5)
                                    .suffix("°"),
                            );
                            if response.changed() {
                                state.set_camera_vertical_fov_degrees(fov);
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            for (label, focal_mm) in crate::state::LENS_PRESETS {
                                let active = (state.camera_fov_degrees()
                                    - crate::state::lens_vertical_fov_degrees(focal_mm))
                                .abs()
                                    < 0.5;
                                if design::pill_tab_button(ui, label, active) {
                                    state.apply_lens_preset(focal_mm);
                                }
                            }
                        });
                        ui.label(
                            RichText::new(
                                "Shot recipes: Vista 24mm and Still 48mm set the \
                                 full-frame vertical FOV (viewport and proof).",
                            )
                            .weak()
                            .small(),
                        );
                    });
                    design::property_section(ui, "render-lab-atmosphere", "Atmosphere", |ui| {
                        let environment = state.environment_snapshot();
                        ui.horizontal_wrapped(|ui| {
                            for (name, preset) in vela_scene::artistic_presets() {
                                let active = environment == preset;
                                if design::pill_tab_button(ui, name, active) {
                                    state.set_environment(preset);
                                }
                            }
                        });
                        let active_name = vela_scene::artistic_presets()
                            .iter()
                            .find(|(_, preset)| *preset == environment)
                            .map(|(name, _)| *name)
                            .unwrap_or("Custom sky");
                        ui.label(
                            RichText::new(format!(
                                "Active: {active_name}. The picker sets sky, fog and \
                                 exposure for the viewport and the queued proof."
                            ))
                            .weak()
                            .small(),
                        );
                    });
                    design::property_section(
                        ui,
                        "render-lab-render-settings",
                        "Render settings",
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for (label, width, height) in [
                                    ("Proof 640×360", 640_u32, 360_u32),
                                    ("HD 1280×720", 1280, 720),
                                    ("Full HD 1920×1080", 1920, 1080),
                                ] {
                                    let active = state.render_width == width
                                        && state.render_height == height;
                                    if design::pill_tab_button(ui, label, active) {
                                        state.set_render_size(width, height);
                                    }
                                }
                            });
                            if state.preferences.beginner_mode {
                                ui.label(
                                    RichText::new(format!(
                                        "Output {}×{} px (exact size in Pro mode)",
                                        state.render_width, state.render_height
                                    ))
                                    .weak()
                                    .small(),
                                );
                            } else {
                                ui.horizontal(|ui| {
                                    ui.label("Width");
                                    let mut width = state.render_width;
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut width)
                                                .range(16..=3840)
                                                .suffix(" px"),
                                        )
                                        .changed()
                                    {
                                        state.set_render_size(width, state.render_height);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Height");
                                    let mut height = state.render_height;
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut height)
                                                .range(16..=2160)
                                                .suffix(" px"),
                                        )
                                        .changed()
                                    {
                                        state.set_render_size(state.render_width, height);
                                    }
                                });
                            }
                            if let Some(project) = state.project.as_ref() {
                                ui.label(
                                    RichText::new(format!(
                                        "Project real-time quality: {:?} — applies to \
                                         the viewport/runtime, not to CPU proof \
                                         sampling (the proof uses the scene's \
                                         exposure and fog).",
                                        project.manifest().render.preset
                                    ))
                                    .weak()
                                    .small(),
                                );
                            }
                            ui.label(
                                RichText::new(
                                    "Offline budget: up to 16,384² / 64 Mpx. Larger \
                                     requests fail in the queue with the reason shown.",
                                )
                                .weak()
                                .small(),
                            );
                            let can_queue = state.can_queue_scene_render();
                            if design::primary_button(
                                ui,
                                "Queue full-scene render (CPU)",
                                can_queue,
                            ) {
                                state.enqueue_scene_render();
                            }
                            if !can_queue {
                                let reason = if state.project.is_none() {
                                    "Open a project to choose the assets/renders folder."
                                } else {
                                    "Add a camera to frame the render."
                                };
                                ui.label(RichText::new(reason).weak().small());
                            }
                            if let Some((job_id, progress)) =
                                state.running_render_job().map(|job| (job.id, job.progress))
                            {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Rendering… {:.0}%",
                                            progress * 100.0
                                        ))
                                        .small(),
                                    );
                                    if ui.small_button("Cancel").clicked() {
                                        state.cancel_render_job(job_id);
                                    }
                                });
                            }
                        },
                    );
                });
        });
}

/// An icon+label quick-action button for the empty-state card (UI_SPEC
/// §6.2): existing commands only, disabled via `commands::is_enabled`,
/// text-only fallback when the icon texture is unavailable.
fn quick_action_button(
    ui: &mut Ui,
    state: &mut EditorState,
    command: CommandId,
    label: &str,
    icon: &'static str,
) -> bool {
    let enabled = commands::is_enabled(command, state);
    let tint = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let button = match design::icon_image(ui.ctx(), icon, 16.0, tint) {
        Some(image) => egui::Button::image_and_text(image, label),
        None => egui::Button::new(label),
    }
    // Truncates instead of allocating past the panel edge: an over-wide
    // button widened the whole inspector content at the 960pt minimum.
    .truncate();
    let clicked = ui.add_enabled(enabled, button).clicked();
    if clicked {
        commands::execute(CommandRequest::new(command), state, ui.ctx());
    }
    clicked
}

/// The §6.2 summary counts as one quiet line (also the Pro form of both
/// the empty-state card and the World-tab lead-in below).
fn scene_summary_line(summary: &SceneSummary) -> String {
    format!(
        "{} entities · {} meshes · {} terrains · {} lights · {} cameras · {} particles — Environment: {}",
        summary.entities,
        summary.meshes,
        summary.terrains,
        summary.lights,
        summary.cameras,
        summary.particles,
        summary.environment_label
    )
}

/// The tier-1 flat card frame the §6.2 summary surfaces sit in.
fn summary_card_frame(ui: &Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().widgets.noninteractive.bg_fill)
        .stroke(Stroke::new(
            design::HAIRLINE_PT,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ))
        .corner_radius(design::SURFACE_RADIUS as f32)
        .inner_margin(egui::Margin::same(design::SPACING_MD as i8))
}

/// The §6.2 counts grid: Caption labels, Fira Mono numerals.
fn scene_counts_grid(ui: &mut Ui, summary: &SceneSummary) {
    egui::Grid::new("scene-summary-counts")
        .num_columns(2)
        .spacing(vec2(18.0, 2.0))
        .show(ui, |ui| {
            for (label, value) in [
                ("Entities", summary.entities),
                ("Meshes", summary.meshes),
                ("Terrains", summary.terrains),
                ("Lights", summary.lights),
                ("Cameras", summary.cameras),
                ("Particles", summary.particles),
            ] {
                ui.label(RichText::new(label).weak().small());
                ui.label(
                    RichText::new(value.to_string())
                        .font(design::fira_monospace(design::FONT_BODY)),
                );
                ui.end_row();
            }
        });
}

/// The World-tab summary lead-in (UI_SPEC §6.2 clause 2: the summary
/// card is shown "always at the top of World tab lead-in"). It reuses
/// the same counts grid + environment line and the same Beginner/Pro
/// density as the empty-state card; the card's Object-specific parts
/// (the `Nothing selected` title and the `Open World tab` link) are
/// omitted here because on the World tab nothing is empty and the tab
/// is already open — the title is the scene name instead.
fn world_summary_lead_in(ui: &mut Ui, state: &mut EditorState) {
    let summary = state.scene_summary();
    if empty_state_density(state.preferences.beginner_mode) == EmptyStateDensity::ProQuietLine {
        ui.label(RichText::new(scene_summary_line(&summary)).weak().small());
        return;
    }
    summary_card_frame(ui).show(ui, |ui| {
        ui.label(RichText::new(&summary.name).strong());
        ui.add_space(design::SPACING_XS);
        scene_counts_grid(ui, &summary);
        ui.add_space(design::SPACING_SM);
        ui.label(
            RichText::new(format!("Environment: {}", summary.environment_label))
                .weak()
                .small(),
        );
    });
}

/// The empty-state scene-summary card (UI_SPEC §6.2, kills D4): scene
/// name, entity counts by kind from the real scene, the environment
/// preset line with a jump to the World tab, and quick actions mapped to
/// existing commands only. Shown when nothing is selected (Object tab);
/// the World tab shows the adapted lead-in of
/// [`world_summary_lead_in`], never this card verbatim.
fn inspector_empty_state(ui: &mut Ui, state: &mut EditorState) {
    let summary = state.scene_summary();
    // Pro density (UI_SPEC §10.1): the same card collapses to a single
    // quiet counts line; Beginner keeps the full card below.
    if empty_state_density(state.preferences.beginner_mode) == EmptyStateDensity::ProQuietLine {
        ui.label(RichText::new(scene_summary_line(&summary)).weak().small());
        return;
    }
    let frame = summary_card_frame(ui);
    frame.show(ui, |ui| {
        ui.label(
            RichText::new("Nothing selected")
                .strong()
                .font(design::fira_bold(design::FONT_BODY)),
        );
        ui.label(
            RichText::new("Choose an object in the scene hierarchy.")
                .weak()
                .small(),
        );
        ui.add_space(design::SPACING_SM);
        ui.label(RichText::new(&summary.name).strong());
        ui.add_space(design::SPACING_XS);
        scene_counts_grid(ui, &summary);
        ui.add_space(design::SPACING_SM);
        // Wraps: the environment line plus the link is wider than the
        // inspector at the 960pt minimum, and an overflowing row widens the
        // whole scroll content (everything after it is then clipped).
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("Environment: {}", summary.environment_label))
                    .weak()
                    .small(),
            );
            if ui.link("Open World tab").clicked() {
                commands::execute(
                    CommandRequest::new(CommandId::InspectorWorld),
                    state,
                    ui.ctx(),
                );
            }
        });
        ui.add_space(design::SPACING_SM);
        ui.label(RichText::new("Quick actions").strong().small());
        ui.horizontal_wrapped(|ui| {
            quick_action_button(
                ui,
                state,
                CommandId::AddTerrain,
                "Add Terrain Island",
                "entity-terrain",
            );
            quick_action_button(
                ui,
                state,
                CommandId::AddCamera,
                "Add Camera",
                "entity-camera",
            );
            quick_action_button(ui, state, CommandId::AddLight, "Add Light", "entity-light");
            quick_action_button(ui, state, CommandId::AddCube, "Add Cube", "entity-cube");
            let play_label = shortcut_hint(ui.ctx(), CommandId::PlayStart, "Play");
            quick_action_button(
                ui,
                state,
                CommandId::PlayStart,
                &play_label,
                "transport-play",
            );
        });
    });
}

fn object_inspector(ui: &mut Ui, state: &mut EditorState) {
    let Some(mut snapshot) = state.inspector_snapshot() else {
        inspector_empty_state(ui, state);
        return;
    };

    let mixed = state.mixed_properties();
    let has_children = state.hierarchy_index().has_children(snapshot.id);
    design::panel_heading(
        ui,
        &snapshot.name.clone(),
        Some(entity_type_label(&state.scene, snapshot.id, has_children)),
    );
    if state.selected_count() > 1 {
        ui.label(
            RichText::new(format!(
                "{} nodes selected — editing the primary node",
                state.selected_count()
            ))
            .weak()
            .small(),
        );
    }
    let mut flags_changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("#{}", snapshot.id)).weak());
        flags_changed |= ui.checkbox(&mut snapshot.visible, "Visible").changed();
        flags_changed |= ui.checkbox(&mut snapshot.locked, "Locked").changed();
    });
    if flags_changed {
        state.set_entity_flags(snapshot.visible, snapshot.locked);
    }
    let name_response = ui.text_edit_singleline(&mut snapshot.name);
    if name_response.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        state.rename_selection(snapshot.name.clone());
    }

    design::property_filter(ui, &mut state.inspector_search);
    design::separator(ui);
    let query = state.inspector_search.clone();

    if properties::section_matches("Transform", &query) {
        design::property_section(ui, "inspector-transform", "Transform", |ui| {
            let mut transform_changed = false;
            let mut transform_drag_started = false;
            let key = properties::PropertyKey::Position;
            let ((changed, drag_started), revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Position (m)"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| vector3_editor(ui, "", &mut snapshot.transform.translation),
            );
            if revert {
                state.revert_property(key);
            }
            transform_changed |= changed;
            transform_drag_started |= drag_started;

            let key = properties::PropertyKey::Rotation;
            let ((changed, drag_started), revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Rotation °"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| vector3_editor(ui, "", &mut snapshot.transform.rotation_degrees),
            );
            if revert {
                state.revert_property(key);
            }
            transform_changed |= changed;
            transform_drag_started |= drag_started;

            let key = properties::PropertyKey::Scale;
            let ((changed, drag_started), revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Scale ×"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| vector3_editor(ui, "", &mut snapshot.transform.scale),
            );
            if revert {
                state.revert_property(key);
            }
            transform_changed |= changed;
            transform_drag_started |= drag_started;
            if transform_drag_started {
                state.checkpoint();
            }
            if transform_changed {
                state.apply_transform(snapshot.transform);
            }
        });
    }

    if let Some(mut mesh) = snapshot.mesh.clone()
        && properties::section_matches("Mesh", &query)
    {
        design::property_section(ui, "inspector-mesh", "Mesh", |ui| {
            let mut mesh_changed = false;
            let key = properties::PropertyKey::MeshPrimitive;
            let (changed, revert) = design::property_row(
                ui,
                "Primitive",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("mesh-primitive")
                        .selected_text(format!("{:?}", mesh.primitive))
                        .show_ui(ui, |ui| {
                            for primitive in [
                                PrimitiveKind::Cube,
                                PrimitiveKind::Sphere,
                                PrimitiveKind::Plane,
                                PrimitiveKind::Cylinder,
                                PrimitiveKind::Terrain,
                            ] {
                                if ui
                                    .selectable_label(
                                        mesh.primitive == primitive,
                                        format!("{primitive:?}"),
                                    )
                                    .clicked()
                                {
                                    mesh.primitive = primitive;
                                    changed = true;
                                }
                            }
                        });
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            mesh_changed |= changed;

            let key = properties::PropertyKey::MeshAsset;
            let (changed, revert) = design::property_row(
                ui,
                "Asset",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let asset = mesh.asset.get_or_insert_with(String::new);
                    let changed = ui.text_edit_singleline(asset).changed();
                    if let Some(error) = key.validate(asset) {
                        ui.label(RichText::new(error).color(ERROR).small());
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            mesh_changed |= changed;
            if mesh.asset.as_deref() == Some("") {
                mesh.asset = None;
            }

            let key = properties::PropertyKey::MeshVisible;
            let (changed, revert) = design::property_row(
                ui,
                "Visible",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut mesh.visible, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            mesh_changed |= changed;

            let key = properties::PropertyKey::CastShadow;
            let (changed, revert) = design::property_row(
                ui,
                "Cast shadows",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut mesh.cast_shadow, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            mesh_changed |= changed;

            if mesh.primitive == PrimitiveKind::Terrain {
                let key = properties::PropertyKey::TerrainSeed;
                let (changed, revert) = design::property_row(
                    ui,
                    "Terrain seed",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        let mut seed = mesh.terrain_seed.unwrap_or(1337) as f32;
                        let mut changed = ui
                            .add(
                                egui::DragValue::new(&mut seed)
                                    .speed(1.0)
                                    .range(0.0..=1_000_000.0),
                            )
                            .changed();
                        // Dice (§6.3): a fresh seed from the clock. There is
                        // no editor RNG service to wire to, so this reuses
                        // the time-nanos pattern the test fixtures use.
                        if design::svg_icon_button(
                            ui,
                            "terrain-seed",
                            "Random terrain seed",
                            false,
                            true,
                        ) {
                            seed = random_terrain_seed() as f32;
                            changed = true;
                        }
                        if changed {
                            mesh.terrain_seed = Some(seed.round().max(0.0) as u64);
                        }
                        changed
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                mesh_changed |= changed;

                let key = properties::PropertyKey::TerrainResolution;
                let (changed, revert) = design::property_row(
                    ui,
                    "Terrain resolution",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        let mut resolution = mesh.terrain_resolution.unwrap_or(48) as f32;
                        let changed = ui
                            .add(
                                egui::DragValue::new(&mut resolution)
                                    .speed(1.0)
                                    .range(2.0..=256.0),
                            )
                            .changed();
                        if changed {
                            mesh.terrain_resolution =
                                Some(resolution.round().clamp(2.0, 256.0) as u32);
                        }
                        changed
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                mesh_changed |= changed;

                let key = properties::PropertyKey::TerrainIsland;
                let (changed, revert) = design::property_row(
                    ui,
                    "Terrain island",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        let island = mesh.terrain_island.get_or_insert(true);
                        ui.checkbox(island, "").changed()
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                mesh_changed |= changed;

                // Size/height caveat (§6.3): the generated sheet is a
                // fixed 2 m across locally, so landscape size and height
                // travel through this entity's Transform Scale above.
                // Surfaced as a note rather than hidden fake fields.
                ui.label(
                    RichText::new(
                        "Size and height come from this entity's Transform Scale — \
                         the terrain sheet is 2 m across in local space.",
                    )
                    .weak()
                    .small(),
                );

                ui.horizontal(|ui| {
                    if design::toolbar_icon_button(
                        ui,
                        "scatter-dots",
                        "Scatter rocks",
                        false,
                        commands::is_enabled(CommandId::ScatterTerrainRocks, state),
                        "Scatter 24 seeded rocks over this terrain (one undo step)",
                    ) {
                        commands::execute(
                            CommandRequest::new(CommandId::ScatterTerrainRocks),
                            state,
                            ui.ctx(),
                        );
                    }
                    if design::toolbar_icon_button(
                        ui,
                        "vegetation-tree",
                        "Scatter trees",
                        false,
                        commands::is_enabled(CommandId::ScatterTerrainTrees, state),
                        "Scatter 24 two-part trees over this terrain (one undo step)",
                    ) {
                        commands::execute(
                            CommandRequest::new(CommandId::ScatterTerrainTrees),
                            state,
                            ui.ctx(),
                        );
                    }
                    if design::toolbar_icon_button(
                        ui,
                        "tool-erode",
                        "Erode",
                        false,
                        commands::is_enabled(CommandId::ErodeTerrain, state),
                        "Run thermal erosion passes over this terrain (one undo step)",
                    ) {
                        commands::execute(
                            CommandRequest::new(CommandId::ErodeTerrain),
                            state,
                            ui.ctx(),
                        );
                    }
                });
            }
            if mesh_changed {
                state.set_mesh(mesh);
            }
        });
    }

    if let Some(mut material) = snapshot.material
        && properties::section_matches("Material", &query)
    {
        design::property_section(ui, "inspector-material", "Material", |ui| {
            let key = properties::PropertyKey::MaterialColor;
            let (changed, revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Base color"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut color = Color32::from_rgba_unmultiplied(
                        (material.base_color[0] * 255.0) as u8,
                        (material.base_color[1] * 255.0) as u8,
                        (material.base_color[2] * 255.0) as u8,
                        (material.base_color[3] * 255.0) as u8,
                    );
                    let changed = ui.color_edit_button_srgba(&mut color).changed();
                    if changed {
                        let rgba = color.to_srgba_unmultiplied();
                        material.base_color = [
                            rgba[0] as f32 / 255.0,
                            rgba[1] as f32 / 255.0,
                            rgba[2] as f32 / 255.0,
                            rgba[3] as f32 / 255.0,
                        ];
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_material(material.clone());
            }

            // §6.4 slider + numeric rows (0..=1 in the normalised domain).
            let key = properties::PropertyKey::Metallic;
            let response = design::slider_numeric_row(
                ui,
                "Metallic",
                &mut material.metallic,
                0.0..=1.0,
                0.01,
                2,
                "",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_material(material.clone());
            }

            let key = properties::PropertyKey::Roughness;
            let response = design::slider_numeric_row(
                ui,
                "Roughness",
                &mut material.roughness,
                0.0..=1.0,
                0.01,
                2,
                "",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_material(material.clone());
            }

            let key = properties::PropertyKey::Emissive;
            let (changed, revert) = design::property_row(
                ui,
                "Emissive color",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut color = Color32::from_rgba_unmultiplied(
                        (material.emissive[0].clamp(0.0, 1.0) * 255.0) as u8,
                        (material.emissive[1].clamp(0.0, 1.0) * 255.0) as u8,
                        (material.emissive[2].clamp(0.0, 1.0) * 255.0) as u8,
                        255,
                    );
                    let changed = ui.color_edit_button_srgba(&mut color).changed();
                    if changed {
                        let rgba = color.to_srgba_unmultiplied();
                        material.emissive = [
                            rgba[0] as f32 / 255.0,
                            rgba[1] as f32 / 255.0,
                            rgba[2] as f32 / 255.0,
                        ];
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_material(material.clone());
            }

            let key = properties::PropertyKey::EmissiveFactor;
            let ((changed, _drag_started), revert) = design::property_row(
                ui,
                "Emissive factor",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| vector3_editor(ui, "", &mut material.emissive_factor),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_material(material.clone());
            }
            ui.label(
                RichText::new("Factor multiplies the emissive colour (and emissive map).")
                    .weak()
                    .small(),
            );

            macro_rules! material_bool_row {
                ($key:expr, $label:expr, $field:ident) => {{
                    let key = $key;
                    let (changed, revert) = design::property_row(
                        ui,
                        $label,
                        &revert_tooltip(key),
                        state.property_is_modified(key),
                        |ui| ui.checkbox(&mut material.$field, "").changed(),
                    );
                    if revert {
                        state.revert_property(key);
                    }
                    if changed {
                        state.set_material(material.clone());
                    }
                }};
            }
            material_bool_row!(
                properties::PropertyKey::MaterialWater,
                "Water surface",
                water
            );
            material_bool_row!(
                properties::PropertyKey::AlphaCutout,
                "Alpha cutout",
                alpha_cutout
            );

            let key = properties::PropertyKey::AlphaThreshold;
            let response = design::slider_numeric_row(
                ui,
                "Alpha threshold",
                &mut material.alpha_threshold,
                0.0..=1.0,
                0.01,
                2,
                "",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_material(material.clone());
            }

            material_bool_row!(properties::PropertyKey::Sway, "Sway", sway);
            ui.add(
                egui::Label::new(
                    RichText::new("Sways in the wind at full vegetation strength.")
                        .weak()
                        .small(),
                )
                .wrap(),
            );
            material_bool_row!(
                properties::PropertyKey::TerrainPaint,
                "Terrain paint",
                terrain_paint
            );
            ui.label(
                RichText::new("Rock on steep slopes, snow near the top, over the base color.")
                    .weak()
                    .small(),
            );

            let key = properties::PropertyKey::BaseColorTexture;
            let (changed, revert) = design::property_row(
                ui,
                "Base texture",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut texture = material.base_color_texture.clone().unwrap_or_default();
                    let changed = ui.text_edit_singleline(&mut texture).changed();
                    if let Some(error) = key.validate(&texture) {
                        ui.label(RichText::new(error).color(ERROR).small());
                    }
                    if changed {
                        material.base_color_texture = if texture.is_empty() {
                            None
                        } else {
                            Some(texture)
                        };
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_material(material.clone());
            }

            macro_rules! pbr_map_row {
                ($key:expr, $label:expr, $field:ident) => {{
                    let key = $key;
                    let (changed, revert) = design::property_row(
                        ui,
                        $label,
                        &revert_tooltip(key),
                        state.property_is_modified(key),
                        |ui| {
                            let mut value = material.$field.clone().unwrap_or_default();
                            let changed = ui.text_edit_singleline(&mut value).changed();
                            if let Some(error) = key.validate(&value) {
                                ui.label(RichText::new(error).color(ERROR).small());
                            }
                            if changed {
                                material.$field = if value.is_empty() { None } else { Some(value) };
                            }
                            changed
                        },
                    );
                    if revert {
                        state.revert_property(key);
                    }
                    if changed {
                        state.set_material(material.clone());
                    }
                }};
            }
            pbr_map_row!(
                properties::PropertyKey::NormalTexture,
                "Normal map",
                normal_texture
            );
            pbr_map_row!(
                properties::PropertyKey::MetallicRoughnessTexture,
                "Metallic/roughness map",
                metallic_roughness_texture
            );
            pbr_map_row!(
                properties::PropertyKey::OcclusionTexture,
                "Occlusion map",
                occlusion_texture
            );
            pbr_map_row!(
                properties::PropertyKey::EmissiveTexture,
                "Emissive map",
                emissive_texture
            );
            pbr_map_row!(
                properties::PropertyKey::SplatTexture,
                "Splat map",
                splat_texture
            );
            pbr_map_row!(
                properties::PropertyKey::Layer1Texture,
                "Layer 1 texture",
                layer1_texture
            );
            pbr_map_row!(
                properties::PropertyKey::Layer2Texture,
                "Layer 2 texture",
                layer2_texture
            );
            pbr_map_row!(
                properties::PropertyKey::Layer3Texture,
                "Layer 3 texture",
                layer3_texture
            );
            ui.label(
                RichText::new(
                    "Splat: R = layer 1, G = layer 2, B = layer 3, base = the rest, \
                     sampled over world XZ.",
                )
                .weak()
                .small(),
            );
        });
    }

    if let Some(mut light) = snapshot.light
        && properties::section_matches("Light", &query)
    {
        design::property_section(ui, "inspector-light", "Light", |ui| {
            // §6.3 Light rows in spec order: type, colour, intensity,
            // range, cast shadow, then the spot cone cosines for spots.
            let key = properties::PropertyKey::LightType;
            let (changed, revert) = design::property_row(
                ui,
                "Type",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("light-type")
                        .selected_text(format!("{:?}", light.light_type))
                        .show_ui(ui, |ui| {
                            for light_type in
                                [LightType::Directional, LightType::Point, LightType::Spot]
                            {
                                if ui
                                    .selectable_label(
                                        light.light_type == light_type,
                                        format!("{light_type:?}"),
                                    )
                                    .clicked()
                                {
                                    light.light_type = light_type;
                                    changed = true;
                                }
                            }
                        });
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_light(light);
            }

            let key = properties::PropertyKey::LightColor;
            let (changed, revert) = design::property_row(
                ui,
                "Color",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut color = Color32::from_rgba_unmultiplied(
                        (light.color[0].clamp(0.0, 1.0) * 255.0) as u8,
                        (light.color[1].clamp(0.0, 1.0) * 255.0) as u8,
                        (light.color[2].clamp(0.0, 1.0) * 255.0) as u8,
                        255,
                    );
                    let changed = ui.color_edit_button_srgba(&mut color).changed();
                    if changed {
                        let rgba = color.to_srgba_unmultiplied();
                        light.color = [
                            rgba[0] as f32 / 255.0,
                            rgba[1] as f32 / 255.0,
                            rgba[2] as f32 / 255.0,
                        ];
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_light(light);
            }

            let key = properties::PropertyKey::LightIntensity;
            let intensity_label = mixed_label(&mixed, key, "Intensity");
            let response = design::slider_numeric_row(
                ui,
                &intensity_label,
                &mut light.intensity,
                0.0..=20.0,
                0.1,
                2,
                " ×",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_light(light);
            }

            let key = properties::PropertyKey::LightRange;
            let response = design::slider_numeric_row(
                ui,
                "Range",
                &mut light.range,
                0.0..=100.0,
                0.5,
                1,
                " m",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_light(light);
            }

            let key = properties::PropertyKey::LightCastShadow;
            let (changed, revert) = design::property_row(
                ui,
                "Cast shadows",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut light.cast_shadow, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_light(light);
            }

            if light.light_type == LightType::Spot {
                // Cone cosines: 1 is a hairline cone, 0 a hemisphere.
                // The sliders present 0..=1; the registry setter clamps
                // to [-1, 1] and stores the pair as authored — the
                // renderers' `validated_spot_cosines` swap stays the
                // authoritative fix for an inverted pair downstream.
                let key = properties::PropertyKey::SpotInnerCos;
                let response = design::slider_numeric_row(
                    ui,
                    "Spot inner cosine",
                    &mut light.spot_inner_cos,
                    0.0..=1.0,
                    0.01,
                    3,
                    "",
                    state.property_is_modified(key),
                    &revert_tooltip(key),
                );
                if response.revert {
                    state.revert_property(key);
                }
                if response.changed {
                    state.set_light(light);
                }

                let key = properties::PropertyKey::SpotOuterCos;
                let response = design::slider_numeric_row(
                    ui,
                    "Spot outer cosine",
                    &mut light.spot_outer_cos,
                    0.0..=1.0,
                    0.01,
                    3,
                    "",
                    state.property_is_modified(key),
                    &revert_tooltip(key),
                );
                if response.revert {
                    state.revert_property(key);
                }
                if response.changed {
                    state.set_light(light);
                }
                ui.label(
                    RichText::new(
                        "Cone falloff between the inner and outer cosine. \
                         An inverted pair is swapped when shaded.",
                    )
                    .weak()
                    .small(),
                );
            }
        });
    }

    if let Some(mut camera) = snapshot.camera
        && properties::section_matches("Camera", &query)
    {
        design::property_section(ui, "inspector-camera", "Camera", |ui| {
            let key = properties::PropertyKey::CameraController;
            let (changed, revert) = design::property_row(
                ui,
                "Controller",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("camera-controller")
                        .selected_text(match camera.controller {
                            CameraControllerMode::Fixed => "Fixed",
                            CameraControllerMode::FirstPerson => "First person",
                        })
                        .show_ui(ui, |ui| {
                            for (mode, label) in [
                                (CameraControllerMode::Fixed, "Fixed"),
                                (CameraControllerMode::FirstPerson, "First person"),
                            ] {
                                if ui
                                    .selectable_label(camera.controller == mode, label)
                                    .clicked()
                                {
                                    camera.controller = mode;
                                    changed = true;
                                }
                            }
                        });
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_camera(camera);
            }

            let key = properties::PropertyKey::Fov;
            let fov_label = mixed_label(&mixed, key, "Field of view");
            let response = design::slider_numeric_row(
                ui,
                &fov_label,
                &mut camera.vertical_fov_degrees,
                20.0..=120.0,
                0.5,
                1,
                "°",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_camera(camera);
            }

            let key = properties::PropertyKey::CameraNear;
            let response = design::slider_numeric_row(
                ui,
                "Near",
                &mut camera.near,
                0.01..=10.0,
                0.01,
                2,
                " m",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_camera(camera);
            }

            let key = properties::PropertyKey::CameraFar;
            let response = design::slider_numeric_row(
                ui,
                "Far",
                &mut camera.far,
                10.0..=10_000.0,
                1.0,
                0,
                " m",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_camera(camera);
            }
        });
    }

    if let Some(mut physics) = snapshot.physics
        && properties::section_matches("Physics", &query)
    {
        // Beginner density (§10.1): Physics starts collapsed with its
        // explainer always on; a filter search reveals it (Advanced chip).
        let beginner = state.preferences.beginner_mode;
        let searching = !query.trim().is_empty();
        if beginner {
            ui.label(
                RichText::new("Bodies and colliders. Collapsed in Beginner mode — expand here or search the filter to edit.")
                    .weak()
                    .small(),
            );
        }
        let (default_open, force_open) = beginner_section_open(beginner, searching);
        let section_title = beginner_section_title(beginner, searching, "Physics");
        design::property_section_with_default(
            ui,
            "inspector-physics",
            &section_title,
            default_open,
            force_open,
            |ui| {
                // The type of the body. A static body does not move, a dynamic body
                // falls and a kinematic body is moved by the game.
                let key = properties::PropertyKey::PhysicsBody;
                let mut body_name = format!("{:?}", physics.body_type);
                let (changed, revert) = design::property_row(
                    ui,
                    "Body",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        let before = body_name.clone();
                        egui::ComboBox::from_id_salt("inspector-physics-body")
                            .selected_text(body_name.clone())
                            .show_ui(ui, |ui| {
                                for option in ["Static", "Dynamic", "Kinematic"] {
                                    ui.selectable_value(&mut body_name, option.to_owned(), option);
                                }
                            });
                        before != body_name
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                if changed && let Some(body_type) = properties::body_type_from_name(&body_name) {
                    physics.body_type = body_type;
                    state.set_physics(physics);
                }
                // The shape of the collider. Changing the shape replaces it with the
                // default of that shape, because the numbers of two shapes cannot be
                // carried over from one to the other.
                let key = properties::PropertyKey::PhysicsCollider;
                let mut shape_name = properties::collider_name(&physics.collider);
                let (changed, revert) = design::property_row(
                    ui,
                    "Collider",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        let before = shape_name.clone();
                        egui::ComboBox::from_id_salt("inspector-physics-collider")
                            .selected_text(shape_name.clone())
                            .show_ui(ui, |ui| {
                                for option in ["Box", "Sphere", "Capsule"] {
                                    ui.selectable_value(&mut shape_name, option.to_owned(), option);
                                }
                            });
                        before != shape_name
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                if changed && let Some(collider) = properties::collider_from_name(&shape_name) {
                    physics.collider = collider;
                    state.set_physics(physics);
                }
                let key = properties::PropertyKey::Mass;
                let response = design::slider_numeric_row(
                    ui,
                    "Mass",
                    &mut physics.mass,
                    0.01..=100.0,
                    0.1,
                    2,
                    " kg",
                    state.property_is_modified(key),
                    &revert_tooltip(key),
                );
                if response.revert {
                    state.revert_property(key);
                }
                if response.changed {
                    state.set_physics(physics);
                }
                let key = properties::PropertyKey::Friction;
                let response = design::slider_numeric_row(
                    ui,
                    "Friction",
                    &mut physics.friction,
                    0.0..=2.0,
                    0.05,
                    2,
                    "",
                    state.property_is_modified(key),
                    &revert_tooltip(key),
                );
                if response.revert {
                    state.revert_property(key);
                }
                if response.changed {
                    state.set_physics(physics);
                }
                let key = properties::PropertyKey::Restitution;
                let response = design::slider_numeric_row(
                    ui,
                    "Restitution",
                    &mut physics.restitution,
                    0.0..=1.0,
                    0.05,
                    2,
                    "",
                    state.property_is_modified(key),
                    &revert_tooltip(key),
                );
                if response.revert {
                    state.revert_property(key);
                }
                if response.changed {
                    state.set_physics(physics);
                }
                let key = properties::PropertyKey::Trigger;
                let (changed, revert) = design::property_row(
                    ui,
                    "Trigger",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| ui.checkbox(&mut physics.is_trigger, "").changed(),
                );
                if revert {
                    state.revert_property(key);
                }
                if changed {
                    state.set_physics(physics);
                }
                // The layers. Two bodies touch only when the layer of the one is in
                // the mask of the other and the layer of the other is in the mask of
                // the one.
                let key = properties::PropertyKey::PhysicsLayer;
                let mut layer = physics.layer as f32;
                let (changed, revert) = design::property_row(
                    ui,
                    "Layer",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        ui.add(egui::DragValue::new(&mut layer).range(0..=255).speed(1.0))
                            .changed()
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                if changed {
                    physics.layer = layer.round().clamp(0.0, 255.0) as u8;
                    state.set_physics(physics);
                }
                let key = properties::PropertyKey::PhysicsMask;
                let mut mask = physics.mask as f32;
                let (changed, revert) = design::property_row(
                    ui,
                    "Mask",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        ui.add(egui::DragValue::new(&mut mask).range(0..=255).speed(1.0))
                            .changed()
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                if changed {
                    physics.mask = mask.round().clamp(0.0, 255.0) as u8;
                    state.set_physics(physics);
                }
            },
        );
    }

    if let Some(mut volume) = snapshot.water_volume
        && properties::section_matches("Water", &query)
    {
        design::property_section(ui, "inspector-water", "Water", |ui| {
            let key = properties::PropertyKey::WaterCenterX;
            let (changed, revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Center X"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut volume.center[0])
                            .speed(0.5)
                            .suffix(" m")
                            .range(-10000.0..=10000.0),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_water_volume(volume);
            }
            let key = properties::PropertyKey::WaterCenterZ;
            let (changed, revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Center Z"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut volume.center[1])
                            .speed(0.5)
                            .suffix(" m")
                            .range(-10000.0..=10000.0),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_water_volume(volume);
            }
            let key = properties::PropertyKey::WaterRadius;
            let (changed, revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Radius"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut volume.radius)
                            .speed(0.5)
                            .suffix(" m")
                            .range(0.0..=10000.0),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_water_volume(volume);
            }
            let key = properties::PropertyKey::WaterLevel;
            let (changed, revert) = design::property_row(
                ui,
                &mixed_label(&mixed, key, "Water level"),
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut volume.level)
                            .speed(0.1)
                            .suffix(" m")
                            .range(-10000.0..=10000.0),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_water_volume(volume);
            }
            // §6.3 Water explainer, verbatim.
            ui.label(
                RichText::new(
                    "Level is relative to entity/world origin; reflections need reflected \
                     content on screen (SSR).",
                )
                .weak()
                .small(),
            );
        });
    }

    // Terrain (chunked region storage): the directory the region files and
    // `terrain-meta.json` live in, addressed through `vela://`, plus the
    // draw flags. The heights themselves are edited by the terrain tools,
    // not in this panel.
    if let Some(mut terrain) = snapshot.terrain.clone()
        && properties::section_matches("Terrain", &query)
    {
        design::property_section(ui, "inspector-terrain", "Terrain", |ui| {
            let key = properties::PropertyKey::TerrainSource;
            let (changed, revert) = design::property_row(
                ui,
                "Region directory",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let changed = ui.text_edit_singleline(&mut terrain.source).changed();
                    if let Some(error) = key.validate(&terrain.source) {
                        ui.label(RichText::new(error).color(ERROR).small());
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_terrain(terrain.clone());
            }

            let key = properties::PropertyKey::TerrainVisible;
            let (changed, revert) = design::property_row(
                ui,
                "Show terrain",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut terrain.visible, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_terrain(terrain.clone());
            }

            let key = properties::PropertyKey::TerrainCastShadow;
            let (changed, revert) = design::property_row(
                ui,
                "Cast shadows",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut terrain.cast_shadow, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_terrain(terrain.clone());
            }

            // The brush selector: height sculpting or painting one of the
            // four material layers (region terrain only).
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Brush");
                let mut brush = state.terrain_paint_layer;
                egui::ComboBox::from_id_salt("terrain-brush")
                    .selected_text(match brush {
                        None => "Height".to_owned(),
                        Some(layer) => format!("Layer {}", layer + 1),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut brush, None, "Height");
                        for layer in 0..4 {
                            ui.selectable_value(
                                &mut brush,
                                Some(layer),
                                format!("Layer {}", layer + 1),
                            );
                        }
                    });
                state.terrain_paint_layer = brush;
            });
            ui.label(
                RichText::new(
                    "Height: drag raises, Shift lowers, Alt smooths. \
                     Layer: drag paints that material layer.",
                )
                .weak()
                .small(),
            );

            ui.label(
                RichText::new(
                    "Each region is one {x}_{z}.velaterrain file plus terrain-meta.json \
                     for the grid scale.",
                )
                .weak()
                .small(),
            );
        });
    }

    // Spline: the curve, its width and kind, its control points and the
    // action that turns it into terrain (a road flattens, a river carves).
    if let Some(mut spline) = snapshot.spline.clone()
        && properties::section_matches("Spline", &query)
    {
        design::property_section(ui, "inspector-spline", "Spline", |ui| {
            let key = properties::PropertyKey::SplineKind;
            let (changed, revert) = design::property_row(
                ui,
                "Kind",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("spline-kind")
                        .selected_text(format!("{:?}", spline.kind))
                        .show_ui(ui, |ui| {
                            for kind in
                                [vela_scene::SplineKind::Path, vela_scene::SplineKind::River]
                            {
                                if ui
                                    .selectable_label(spline.kind == kind, format!("{kind:?}"))
                                    .clicked()
                                {
                                    spline.kind = kind;
                                    changed = true;
                                }
                            }
                        });
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_spline(spline.clone());
            }

            let key = properties::PropertyKey::SplineWidth;
            let (changed, revert) = design::property_row(
                ui,
                "Width",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut spline.width)
                            .speed(0.1)
                            .range(0.0..=200.0)
                            .suffix(" m"),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_spline(spline.clone());
            }

            let key = properties::PropertyKey::SplineDepth;
            let (changed, revert) = design::property_row(
                ui,
                "Depth",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut spline.depth)
                            .speed(0.05)
                            .range(0.0..=50.0)
                            .suffix(" m"),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_spline(spline.clone());
            }

            let key = properties::PropertyKey::SplineVisible;
            let (changed, revert) = design::property_row(
                ui,
                "Visible",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut spline.visible, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_spline(spline.clone());
            }

            ui.separator();
            let mut points_changed = false;
            ui.horizontal(|ui| {
                ui.label("Points");
                if ui.small_button("+").clicked() {
                    let last = spline
                        .spline
                        .points
                        .last()
                        .copied()
                        .unwrap_or(glam::Vec3::ZERO);
                    spline.spline.points.push(last + glam::Vec3::Y);
                    points_changed = true;
                }
                points_changed |= ui.checkbox(&mut spline.spline.closed, "Closed").changed();
            });
            let mut removed = None;
            for (index, point) in spline.spline.points.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("{index}"));
                    for (label, value) in [
                        ("x", &mut point.x),
                        ("y", &mut point.y),
                        ("z", &mut point.z),
                    ] {
                        points_changed |= ui
                            .add(
                                egui::DragValue::new(value)
                                    .speed(0.1)
                                    .prefix(format!("{label} ")),
                            )
                            .changed();
                    }
                    if ui.small_button("x").clicked() {
                        removed = Some(index);
                    }
                });
            }
            if let Some(index) = removed {
                spline.spline.points.remove(index);
                points_changed = true;
            }
            if points_changed {
                state.update_spline(spline.clone());
            }

            ui.separator();
            if ui
                .button("Apply to terrain")
                .on_hover_text("Flatten a path or carve a river along the curve")
                .clicked()
            {
                match state.apply_spline_to_terrain() {
                    Ok(summary) => state.log(crate::state::LogLevel::Info, summary),
                    Err(error) => state.log(crate::state::LogLevel::Warning, error),
                }
            }
        });
    }

    // SkeletalAnimation: the clip choice, playback and loop mode of an
    // imported skinned mesh. The skeleton itself is authored by the asset.
    if let Some(mut skeletal) = snapshot.skeletal.clone()
        && properties::section_matches("Skeletal Animation", &query)
    {
        design::property_section(ui, "inspector-skeletal", "Skeletal Animation", |ui| {
            ui.label(
                RichText::new(format!(
                    "{} joints · {} clips",
                    skeletal.skeleton.len(),
                    skeletal.clips.len()
                ))
                .weak()
                .small(),
            );
            let duration = skeletal.active().map(|clip| clip.duration()).unwrap_or(0.0);
            let key = properties::PropertyKey::SkeletalClip;
            let (changed, revert) = design::property_row(
                ui,
                "Clip",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let selected = skeletal
                        .active()
                        .map(|clip| clip.name.clone())
                        .unwrap_or_else(|| "none".to_owned());
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("skeletal-clip")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(skeletal.active_clip.is_none(), "none")
                                .clicked()
                            {
                                skeletal.active_clip = None;
                                skeletal.playing = false;
                                changed = true;
                            }
                            for (index, clip) in skeletal.clips.iter().enumerate() {
                                if ui
                                    .selectable_label(
                                        skeletal.active_clip == Some(index),
                                        &clip.name,
                                    )
                                    .clicked()
                                {
                                    skeletal.active_clip = Some(index);
                                    skeletal.time = 0.0;
                                    changed = true;
                                }
                            }
                        });
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_skeletal_animation(skeletal.clone());
            }

            let key = properties::PropertyKey::SkeletalBlendClip;
            let (changed, revert) = design::property_row(
                ui,
                "Blend clip",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let selected = skeletal
                        .blend_clip
                        .and_then(|index| skeletal.clips.get(index))
                        .map(|clip| clip.name.clone())
                        .unwrap_or_else(|| "none".to_owned());
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("skeletal-blend-clip")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(skeletal.blend_clip.is_none(), "none")
                                .clicked()
                            {
                                skeletal.blend_clip = None;
                                changed = true;
                            }
                            for (index, clip) in skeletal.clips.iter().enumerate() {
                                if ui
                                    .selectable_label(
                                        skeletal.blend_clip == Some(index),
                                        &clip.name,
                                    )
                                    .clicked()
                                {
                                    skeletal.blend_clip = Some(index);
                                    changed = true;
                                }
                            }
                        });
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_skeletal_animation(skeletal.clone());
            }

            let key = properties::PropertyKey::SkeletalBlend;
            let (changed, revert) = design::property_row(
                ui,
                "Blend",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(egui::Slider::new(&mut skeletal.blend, 0.0..=1.0))
                        .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_skeletal_animation(skeletal.clone());
            }

            let key = properties::PropertyKey::SkeletalPlaying;
            let (changed, revert) = design::property_row(
                ui,
                "Playing",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut skeletal.playing, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_skeletal_animation(skeletal.clone());
            }

            let key = properties::PropertyKey::SkeletalTime;
            let (changed, revert) = design::property_row(
                ui,
                "Time",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::Slider::new(&mut skeletal.time, 0.0..=duration.max(0.001))
                            .suffix(" s"),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_skeletal_animation(skeletal.clone());
            }

            let key = properties::PropertyKey::SkeletalSpeed;
            let (changed, revert) = design::property_row(
                ui,
                "Speed",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut skeletal.speed)
                            .speed(0.01)
                            .range(0.0..=4.0),
                    )
                    .changed()
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_skeletal_animation(skeletal.clone());
            }

            let key = properties::PropertyKey::SkeletalLoop;
            let (changed, revert) = design::property_row(
                ui,
                "Loop",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("skeletal-loop")
                        .selected_text(format!("{:?}", skeletal.loop_mode))
                        .show_ui(ui, |ui| {
                            for mode in [
                                vela_scene::LoopMode::Once,
                                vela_scene::LoopMode::Loop,
                                vela_scene::LoopMode::PingPong,
                            ] {
                                if ui
                                    .selectable_label(
                                        skeletal.loop_mode == mode,
                                        format!("{mode:?}"),
                                    )
                                    .clicked()
                                {
                                    skeletal.loop_mode = mode;
                                    changed = true;
                                }
                            }
                        });
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.update_skeletal_animation(skeletal.clone());
            }

            // IK goals: a list of three-joint chains with a target, a pole
            // and a weight. Edited directly (not through the property
            // registry): each row is a set of numbers, applied as one undo
            // step when the list settles.
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("IK goals");
                if ui
                    .add_enabled(skeletal.skeleton.len() >= 3, egui::Button::new("Add"))
                    .clicked()
                {
                    skeletal.ik.push(vela_scene::IkGoal {
                        chain: [0, 1, 2],
                        target: glam::Vec3::new(0.0, 1.0, 1.0),
                        pole: glam::Vec3::Z,
                        weight: 1.0,
                    });
                    state.update_skeletal_animation(skeletal.clone());
                }
            });
            let mut ik_changed = false;
            let mut ik_removed: Option<usize> = None;
            let max_joint = skeletal.skeleton.len().saturating_sub(1);
            for (index, goal) in skeletal.ik.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("#{index}"));
                    for (label, slot) in [("up", 0_usize), ("lo", 1), ("end", 2)] {
                        ik_changed |= ui
                            .add(
                                egui::DragValue::new(&mut goal.chain[slot])
                                    .speed(1.0)
                                    .range(0..=max_joint)
                                    .prefix(format!("{label} ")),
                            )
                            .changed();
                    }
                    if ui.small_button("x").clicked() {
                        ik_removed = Some(index);
                    }
                });
                ui.horizontal(|ui| {
                    ik_changed |= ui
                        .add(
                            egui::DragValue::new(&mut goal.target.x)
                                .speed(0.05)
                                .prefix("tx "),
                        )
                        .changed();
                    ik_changed |= ui
                        .add(
                            egui::DragValue::new(&mut goal.target.y)
                                .speed(0.05)
                                .prefix("ty "),
                        )
                        .changed();
                    ik_changed |= ui
                        .add(
                            egui::DragValue::new(&mut goal.target.z)
                                .speed(0.05)
                                .prefix("tz "),
                        )
                        .changed();
                    ik_changed |= ui
                        .add(egui::Slider::new(&mut goal.weight, 0.0..=1.0).text("w"))
                        .changed();
                });
            }
            if let Some(index) = ik_removed {
                skeletal.ik.remove(index);
                ik_changed = true;
            }
            if ik_changed {
                state.update_skeletal_animation(skeletal.clone());
            }
        });
    }

    // MorphWeights: the blend-shape weights of the mesh, one slider each.
    if let Some(mut morph) = snapshot.morph_weights.clone()
        && properties::section_matches("Morph Weights", &query)
    {
        design::property_section(ui, "inspector-morph", "Morph Weights", |ui| {
            let mut changed = false;
            if morph.weights.is_empty() {
                ui.label(
                    RichText::new("No weights: the asset's defaults apply.")
                        .weak()
                        .small(),
                );
            }
            let mut removed = None;
            for (index, weight) in morph.weights.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("#{index}"));
                    changed |= ui.add(egui::Slider::new(weight, 0.0..=1.0)).changed();
                    if ui.small_button("x").clicked() {
                        removed = Some(index);
                    }
                });
            }
            if let Some(index) = removed {
                morph.weights.remove(index);
                changed = true;
            }
            if ui.small_button("Add weight").clicked() {
                morph.weights.push(0.0);
                changed = true;
            }
            if changed {
                state.update_morph_weights(morph.clone());
            }
        });
    }

    // UiElement: the screen-space UI of the game (panel, text, button,
    // bar) as data. The runtime draws it over the frame; scripts read and
    // write the same component.
    if let Some(mut element) = snapshot.ui_element.clone()
        && properties::section_matches("UI Element", &query)
    {
        design::property_section(ui, "inspector-ui-element", "UI Element", |ui| {
            macro_rules! ui_row {
                ($label:expr, $key:ident, $widget:expr) => {{
                    let key = properties::PropertyKey::$key;
                    let (changed, revert) = design::property_row(
                        ui,
                        $label,
                        &revert_tooltip(key),
                        state.property_is_modified(key),
                        $widget,
                    );
                    if revert {
                        state.revert_property(key);
                    }
                    if changed {
                        state.update_ui_element(element.clone());
                    }
                }};
            }

            ui_row!("Element", UiKind, |ui| {
                let mut changed = false;
                egui::ComboBox::from_id_salt("ui-element-kind")
                    .selected_text(format!("{:?}", element.kind))
                    .show_ui(ui, |ui| {
                        for kind in [
                            vela_scene::UiElementKind::Text,
                            vela_scene::UiElementKind::Button,
                            vela_scene::UiElementKind::Bar,
                            vela_scene::UiElementKind::Panel,
                            vela_scene::UiElementKind::Image,
                            vela_scene::UiElementKind::Checkbox,
                            vela_scene::UiElementKind::Slider,
                            vela_scene::UiElementKind::TextInput,
                        ] {
                            if ui
                                .selectable_label(element.kind == kind, format!("{kind:?}"))
                                .clicked()
                            {
                                element.kind = kind;
                                changed = true;
                            }
                        }
                    });
                changed
            });
            ui_row!("Anchor", UiAnchor, |ui| {
                let mut changed = false;
                egui::ComboBox::from_id_salt("ui-element-anchor")
                    .selected_text(properties::ui_anchor_name(element.anchor))
                    .show_ui(ui, |ui| {
                        for anchor in [
                            vela_scene::UiAnchor::TopLeft,
                            vela_scene::UiAnchor::TopCenter,
                            vela_scene::UiAnchor::TopRight,
                            vela_scene::UiAnchor::Center,
                            vela_scene::UiAnchor::BottomLeft,
                            vela_scene::UiAnchor::BottomCenter,
                            vela_scene::UiAnchor::BottomRight,
                        ] {
                            if ui
                                .selectable_label(
                                    element.anchor == anchor,
                                    properties::ui_anchor_name(anchor),
                                )
                                .clicked()
                            {
                                element.anchor = anchor;
                                changed = true;
                            }
                        }
                    });
                changed
            });
            ui_row!("Text", UiText, |ui| {
                ui.text_edit_singleline(&mut element.text).changed()
            });
            ui_row!("Image", UiTexture, |ui| {
                let mut texture = element.texture.clone().unwrap_or_default();
                let changed = ui.text_edit_singleline(&mut texture).changed();
                if changed {
                    element.texture = if texture.is_empty() {
                        None
                    } else {
                        Some(texture)
                    };
                }
                changed
            });
            ui_row!("Offset X", UiOffsetX, |ui| {
                ui.add(
                    egui::DragValue::new(&mut element.offset[0])
                        .speed(0.5)
                        .suffix(" pt"),
                )
                .changed()
            });
            ui_row!("Offset Y", UiOffsetY, |ui| {
                ui.add(
                    egui::DragValue::new(&mut element.offset[1])
                        .speed(0.5)
                        .suffix(" pt"),
                )
                .changed()
            });
            ui_row!("Width", UiWidth, |ui| {
                ui.add(
                    egui::DragValue::new(&mut element.size[0])
                        .speed(0.5)
                        .range(0.0..=16384.0)
                        .suffix(" pt"),
                )
                .changed()
            });
            ui_row!("Height", UiHeight, |ui| {
                ui.add(
                    egui::DragValue::new(&mut element.size[1])
                        .speed(0.5)
                        .range(0.0..=16384.0)
                        .suffix(" pt"),
                )
                .changed()
            });
            ui_row!("Value", UiValue, |ui| {
                ui.add(egui::Slider::new(&mut element.value, 0.0..=1.0))
                    .changed()
            });
            ui_row!("Layer", UiLayer, |ui| {
                ui.add(egui::DragValue::new(&mut element.layer).speed(1.0))
                    .changed()
            });
            ui_row!("Visible", UiVisible, |ui| {
                ui.checkbox(&mut element.visible, "").changed()
            });
            ui_row!("Colour", UiColor, |ui| {
                let mut color = egui::Color32::from_rgba_unmultiplied(
                    (element.color[0].clamp(0.0, 1.0) * 255.0) as u8,
                    (element.color[1].clamp(0.0, 1.0) * 255.0) as u8,
                    (element.color[2].clamp(0.0, 1.0) * 255.0) as u8,
                    (element.color[3].clamp(0.0, 1.0) * 255.0) as u8,
                );
                let changed = ui.color_edit_button_srgba(&mut color).changed();
                if changed {
                    element.color = color.to_array().map(|channel| channel as f32 / 255.0);
                }
                changed
            });
            ui_row!("Background", UiBackground, |ui| {
                let mut color = egui::Color32::from_rgba_unmultiplied(
                    (element.background[0].clamp(0.0, 1.0) * 255.0) as u8,
                    (element.background[1].clamp(0.0, 1.0) * 255.0) as u8,
                    (element.background[2].clamp(0.0, 1.0) * 255.0) as u8,
                    (element.background[3].clamp(0.0, 1.0) * 255.0) as u8,
                );
                let changed = ui.color_edit_button_srgba(&mut color).changed();
                if changed {
                    element.background = color.to_array().map(|channel| channel as f32 / 255.0);
                }
                changed
            });
            if element.pressed {
                ui.label(RichText::new("Pressed this frame").weak().small());
            }
        });
    }

    if let Some(mut particles) = snapshot.particles
        && properties::section_matches("Particles", &query)
    {
        // Beginner density (§10.1): Particles starts collapsed with its
        // explainer always on; a filter search reveals it (Advanced chip).
        let beginner = state.preferences.beginner_mode;
        let searching = !query.trim().is_empty();
        if beginner {
            ui.label(
                RichText::new("Particle emitters. Collapsed in Beginner mode — expand here or search the filter to edit.")
                    .weak()
                    .small(),
            );
        }
        let (default_open, force_open) = beginner_section_open(beginner, searching);
        let section_title = beginner_section_title(beginner, searching, "Particles");
        design::property_section_with_default(
            ui,
            "inspector-particles",
            &section_title,
            default_open,
            force_open,
            |ui| {
                let key = properties::PropertyKey::ParticleEnabled;
                let (changed, revert) = design::property_row(
                    ui,
                    "Emitting",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| ui.checkbox(&mut particles.enabled, "").changed(),
                );
                if revert {
                    state.revert_property(key);
                }
                if changed {
                    state.set_particles(particles);
                }

                let key = properties::PropertyKey::ParticleColor;
                let (changed, revert) = design::property_row(
                    ui,
                    "Color",
                    &revert_tooltip(key),
                    state.property_is_modified(key),
                    |ui| {
                        let mut color = Color32::from_rgba_unmultiplied(
                            (particles.color[0].clamp(0.0, 1.0) * 255.0) as u8,
                            (particles.color[1].clamp(0.0, 1.0) * 255.0) as u8,
                            (particles.color[2].clamp(0.0, 1.0) * 255.0) as u8,
                            255,
                        );
                        let changed = ui.color_edit_button_srgba(&mut color).changed();
                        if changed {
                            let rgba = color.to_srgba_unmultiplied();
                            particles.color = [
                                rgba[0] as f32 / 255.0,
                                rgba[1] as f32 / 255.0,
                                rgba[2] as f32 / 255.0,
                            ];
                        }
                        changed
                    },
                );
                if revert {
                    state.revert_property(key);
                }
                if changed {
                    state.set_particles(particles);
                }

                macro_rules! particle_float_row {
                    ($key:expr, $label:expr, $field:ident, $speed:expr, $min:expr, $max:expr) => {{
                        let key = $key;
                        let (changed, revert) = design::property_row(
                            ui,
                            $label,
                            &revert_tooltip(key),
                            state.property_is_modified(key),
                            |ui| {
                                ui.add(
                                    egui::DragValue::new(&mut particles.$field)
                                        .speed($speed)
                                        .range($min..=$max),
                                )
                                .changed()
                            },
                        );
                        if revert {
                            state.revert_property(key);
                        }
                        if changed {
                            state.set_particles(particles);
                        }
                    }};
                }
                particle_float_row!(
                    properties::PropertyKey::ParticleRate,
                    "Per second",
                    rate_per_second,
                    1.0,
                    0.0,
                    10000.0
                );
                particle_float_row!(
                    properties::PropertyKey::ParticleLifetime,
                    "Lifetime (s)",
                    lifetime_seconds,
                    0.05,
                    0.01,
                    3600.0
                );
                particle_float_row!(
                    properties::PropertyKey::ParticleSpeed,
                    "Speed (m/s)",
                    speed_mps,
                    0.1,
                    0.0,
                    1000.0
                );
                particle_float_row!(
                    properties::PropertyKey::ParticleSpread,
                    "Spread",
                    spread,
                    0.01,
                    0.0,
                    1.0
                );
                particle_float_row!(
                    properties::PropertyKey::ParticleGravity,
                    "Gravity scale",
                    gravity_scale,
                    0.05,
                    -4.0,
                    8.0
                );
                particle_float_row!(
                    properties::PropertyKey::ParticleSize,
                    "Size (m)",
                    size_m,
                    0.005,
                    0.001,
                    100.0
                );
            },
        );
    }

    // Script (§6.3, NEW section — was a label-only footer row): path
    // (validated like every other asset path) + enabled, with a jump
    // into the bottom Script tab that opens this entity's file.
    if let Some(mut script) = snapshot.script.clone()
        && properties::section_matches("Script", &query)
    {
        design::property_section(ui, "inspector-script", "Script", |ui| {
            let key = properties::PropertyKey::ScriptPath;
            let (changed, revert) = design::property_row(
                ui,
                "Script path",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let changed = ui.text_edit_singleline(&mut script.path).changed();
                    if let Some(error) = key.validate(&script.path) {
                        ui.label(RichText::new(error).color(ERROR).small());
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_script(script.clone());
            }

            let key = properties::PropertyKey::ScriptEnabled;
            let (changed, revert) = design::property_row(
                ui,
                "Enabled",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.checkbox(&mut script.enabled, "").changed(),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_script(script.clone());
            }

            let has_path = !script.path.trim().is_empty();
            if ui
                .add_enabled(has_path, egui::Button::new("Open in Script tab"))
                .on_hover_text("Open this script in the Script tab below")
                .clicked()
            {
                state.open_script(&script.path.clone());
                commands::execute(
                    CommandRequest::new(CommandId::SelectScriptTab),
                    state,
                    ui.ctx(),
                );
            }
            if !has_path {
                ui.label(
                    RichText::new("Set a script path to open it here.")
                        .weak()
                        .small(),
                );
            }
        });
    }

    // AudioSource (§6.3, NEW section): the fields the component actually
    // exposes (asset/volume/looping/spatial). There is no play-on-start
    // field in `AudioSourceComponent`, so none is invented here.
    if let Some(mut audio) = snapshot.audio.clone()
        && properties::section_matches("AudioSource", &query)
    {
        design::property_section(ui, "inspector-audio", "AudioSource", |ui| {
            let key = properties::PropertyKey::AudioAsset;
            let (changed, revert) = design::property_row(
                ui,
                "Audio asset",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| {
                    let asset = audio.asset.get_or_insert_with(String::new);
                    let changed = ui.text_edit_singleline(asset).changed();
                    if let Some(error) = key.validate(asset) {
                        ui.label(RichText::new(error).color(ERROR).small());
                    }
                    changed
                },
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                if audio.asset.as_deref() == Some("") {
                    audio.asset = None;
                }
                state.set_audio(audio.clone());
            }

            let key = properties::PropertyKey::AudioVolume;
            let response = design::slider_numeric_row(
                ui,
                "Volume",
                &mut audio.volume,
                0.0..=1.0,
                0.01,
                2,
                "",
                state.property_is_modified(key),
                &revert_tooltip(key),
            );
            if response.revert {
                state.revert_property(key);
            }
            if response.changed {
                state.set_audio(audio.clone());
            }

            macro_rules! audio_bool_row {
                ($key:expr, $label:expr, $field:ident) => {{
                    let key = $key;
                    let (changed, revert) = design::property_row(
                        ui,
                        $label,
                        &revert_tooltip(key),
                        state.property_is_modified(key),
                        |ui| ui.checkbox(&mut audio.$field, "").changed(),
                    );
                    if revert {
                        state.revert_property(key);
                    }
                    if changed {
                        state.set_audio(audio.clone());
                    }
                }};
            }
            audio_bool_row!(properties::PropertyKey::AudioLooping, "Looping", looping);
            audio_bool_row!(properties::PropertyKey::AudioSpatial, "Spatial", spatial);

            let key = properties::PropertyKey::AudioBus;
            let (changed, revert) = design::property_row(
                ui,
                "Mix bus",
                &revert_tooltip(key),
                state.property_is_modified(key),
                |ui| ui.text_edit_singleline(&mut audio.bus).changed(),
            );
            if revert {
                state.revert_property(key);
            }
            if changed {
                state.set_audio(audio.clone());
            }
        });
    }

    // Animation (§6.3 summary section): active clip name/duration/track
    // count plus a jump to the bottom Animation tab, where editing
    // lives (§9). No PropertyKeys by design — nothing here is a typed
    // scalar the registry could revert.
    if snapshot.component_kinds.contains(&ComponentKind::Animation)
        && properties::section_matches("Animation", &query)
    {
        design::property_section(ui, "inspector-animation", "Animation", |ui| {
            match state.animation_snapshot() {
                Some(component) => {
                    let summary = match component.active_clip() {
                        Some(clip) => format!(
                            "Clip: {} · {:.2} s · {} tracks",
                            clip.name,
                            clip.duration,
                            clip.tracks.len()
                        ),
                        None => "No clips".to_owned(),
                    };
                    ui.label(RichText::new(summary).weak().small());
                    if ui.button("Open Animation tab").clicked() {
                        commands::execute(
                            CommandRequest::new(CommandId::SelectAnimationTab),
                            state,
                            ui.ctx(),
                        );
                    }
                }
                None => {
                    ui.label(
                        RichText::new("No animation on the primary node.")
                            .weak()
                            .small(),
                    );
                }
            }
        });
    }

    ui.separator();
    ui.label("Components");
    for kind in snapshot.component_kinds.clone() {
        ui.horizontal(|ui| {
            ui.label(kind.as_str());
            // §6.3 footer: labelled Remove (icon+text, not a bare glyph);
            // Transform is the one non-removable kind, explained inline.
            if kind == ComponentKind::Transform {
                ui.label(RichText::new("(cannot be removed)").weak().small());
            } else if design::toolbar_icon_button(
                ui,
                "delete",
                "Remove",
                false,
                true,
                "Remove component",
            ) {
                state.remove_component(kind);
            }
        });
    }
    ui.horizontal(|ui| {
        ui.label("Add");
        egui::ComboBox::from_id_salt("add-component")
            .selected_text("Component")
            .show_ui(ui, |ui| {
                for kind in [
                    ComponentKind::Mesh,
                    ComponentKind::Material,
                    ComponentKind::Camera,
                    ComponentKind::Light,
                    ComponentKind::Physics,
                    ComponentKind::Script,
                    ComponentKind::AudioSource,
                    ComponentKind::WaterVolume,
                    ComponentKind::Animation,
                    ComponentKind::Particles,
                    ComponentKind::Terrain,
                    ComponentKind::SkeletalAnimation,
                    ComponentKind::UiElement,
                    ComponentKind::Joint,
                    ComponentKind::Spline,
                    ComponentKind::Ragdoll,
                ] {
                    if ui.selectable_label(false, kind.as_str()).clicked() {
                        state.add_component(kind);
                    }
                }
            });
    });
}

fn world_inspector(ui: &mut Ui, state: &mut EditorState) {
    design::panel_heading_with_icon(ui, Some("sky-sun"), "World Environment", Some("scene"));
    // §6.2 clause 2: the scene summary leads the World tab (adapted —
    // see `world_summary_lead_in` for which card parts carry over).
    world_summary_lead_in(ui, state);
    // Project output/quality settings live beside the summary, not at the
    // end of a long scroll.
    game_settings_section(ui, state);
    let mut environment = state.environment_snapshot();
    let mut discrete_changed = false;
    let mut continuous_changed = false;
    let mut gesture_started = false;
    let mut gesture_stopped = false;

    if state.uses_legacy_environment() {
        ui.label(
            RichText::new("Legacy compatibility sky")
                .color(WARNING)
                .small(),
        );
        ui.label(
            RichText::new("Edit this environment to create an explicit scene-owned world.")
                .weak()
                .small(),
        );
        ui.separator();
    }

    design::property_filter(ui, &mut state.inspector_search);
    let query = state.inspector_search.clone();
    if !properties::section_matches("World", &query) {
        return;
    }
    design::separator(ui);
    // Beginner World Lab guide (§10.1): numbered section subtitles over
    // the existing places (Terrain/Water/Scatter stay in their current
    // homes until the §6.3 World-tab rebuild), and the preset picker
    // moves first. Pro renders byte-for-byte as before this slice.
    macro_rules! artistic_presets_block {
        () => {{
            ui.separator();
            ui.label(RichText::new("Artistic presets").strong().small());
            ui.horizontal_wrapped(|ui| {
                for (name, preset) in vela_scene::artistic_presets() {
                    let active = environment == preset;
                    if design::pill_tab_button(ui, name, active) {
                        environment = preset;
                        discrete_changed = true;
                    }
                }
            });
        }};
    }
    if state.preferences.beginner_mode {
        ui.label(RichText::new("Beginner guide").strong().small());
        ui.label(
            RichText::new(
                "1 Terrain — select a terrain in the Scene tree · 2 Sky & Light — below · \
                 3 Water — select a Water entity · 4 Scatter — Terrain actions in the Inspector Mesh section",
            )
            .weak()
            .small(),
        );
        artistic_presets_block!();
    }
    design::property_section(ui, "inspector-world-environment", "Environment", |ui| {
        ui.label("Sky");
        egui::ComboBox::from_id_salt("world-sky-mode")
            .selected_text(format!("{:?}", environment.sky.mode))
            .show_ui(ui, |ui| {
                for mode in [
                    SkyMode::Solid,
                    SkyMode::Gradient,
                    SkyMode::Procedural,
                    SkyMode::Atmosphere,
                    SkyMode::Hdri,
                ] {
                    if ui
                        .selectable_label(environment.sky.mode == mode, format!("{mode:?}"))
                        .clicked()
                    {
                        environment.sky.mode = mode;
                        discrete_changed = true;
                    }
                }
            });

        if environment.sky.mode == SkyMode::Hdri {
            // The equirectangular image of the sky, project-relative (a
            // .hdr is tone-mapped on import). It lives on the scene, not the
            // Copy environment.
            let mut path = state.scene.sky_hdri.clone().unwrap_or_default();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut path)
                        .hint_text("assets/sky.hdr")
                        .desired_width(f32::INFINITY),
                )
                .on_hover_text("Equirectangular HDR image, project-relative")
                .changed()
            {
                state.checkpoint();
                state.scene.sky_hdri = if path.trim().is_empty() {
                    None
                } else {
                    Some(path)
                };
                state.dirty = true;
            }
        } else if environment.sky.mode == SkyMode::Solid {
            let (changed, started, stopped) =
                color_editor(ui, "Colour", &mut environment.sky.solid_color);
            continuous_changed |= changed;
            gesture_started |= started;
            gesture_stopped |= stopped;
        } else if environment.sky.mode != SkyMode::Atmosphere {
            let (changed, started, stopped) =
                color_editor(ui, "Zenith", &mut environment.sky.top_color);
            continuous_changed |= changed;
            gesture_started |= started;
            gesture_stopped |= stopped;
            let (changed, started, stopped) =
                color_editor(ui, "Horizon", &mut environment.sky.horizon_color);
            continuous_changed |= changed;
            gesture_started |= started;
            gesture_stopped |= stopped;
            let (changed, started, stopped) =
                color_editor(ui, "Ground", &mut environment.sky.bottom_color);
            continuous_changed |= changed;
            gesture_started |= started;
            gesture_stopped |= stopped;
        } else {
            // The atmosphere sky computes its own colours from the direction of the sun.
            // The ground colour is the only one that is still authored.
            let (changed, started, stopped) =
                color_editor(ui, "Ground", &mut environment.sky.bottom_color);
            continuous_changed |= changed;
            gesture_started |= started;
            gesture_stopped |= stopped;
            design::labelled_field(ui, "Cloud coverage", |ui| {
                ui.add(
                    egui::Slider::new(&mut environment.sky.cloud_coverage, 0.0..=1.0)
                        .show_value(true),
                )
            });
            ui.label(
                RichText::new("How much of the sky is covered by clouds.")
                    .weak()
                    .small(),
            );
            design::labelled_field(ui, "Scattering", |ui| {
                ui.add(
                    egui::Slider::new(&mut environment.sky.atmosphere_strength, 0.0..=40.0)
                        .show_value(true),
                )
            });
            ui.label(
                RichText::new("The strength of the scattering of the air.")
                    .weak()
                    .small(),
            );
            design::labelled_field(ui, "Cloud brightness", |ui| {
                ui.add(
                    egui::Slider::new(&mut environment.sky.cloud_brightness, 0.0..=2.0)
                        .show_value(true),
                )
            });
        }

        // The environment light of the sky. The sky is rendered into a cube map and
        // convolved into the maps of the image based lighting, so this number decides
        // how much of the sky reaches the surfaces.
        design::labelled_field(ui, "Environment light", |ui| {
            ui.add(
                egui::Slider::new(&mut environment.sky.ibl_intensity, 0.0..=1.0).show_value(true),
            )
        });
        ui.label(
            RichText::new("How much of the light of the sky reaches the surfaces.")
                .weak()
                .small(),
        );

        let response = ui.add(
            egui::Slider::new(&mut environment.sky.sun_disc_intensity, 0.0..=20.0).show_value(true),
        );
        continuous_changed |= response.changed();
        gesture_started |= response.drag_started();
        gesture_stopped |= response.drag_stopped();

        ui.separator();
        ui.label("Ambient");
        let (changed, started, stopped) =
            color_editor(ui, "Colour", &mut environment.ambient_color);
        continuous_changed |= changed;
        gesture_started |= started;
        gesture_stopped |= stopped;
        let response = ui
            .add(egui::Slider::new(&mut environment.ambient_intensity, 0.0..=2.0).show_value(true));
        continuous_changed |= response.changed();
        gesture_started |= response.drag_started();
        gesture_stopped |= response.drag_stopped();

        ui.separator();
        let key = properties::PropertyKey::Exposure;
        let (response, revert) = design::property_row(
            ui,
            "Exposure",
            &revert_tooltip(key),
            state.property_is_modified(key),
            |ui| ui.add(egui::Slider::new(&mut environment.exposure, 0.05..=4.0).show_value(true)),
        );
        if revert {
            state.revert_property(key);
            environment = state.scene.effective_environment();
        }
        continuous_changed |= response.changed();
        gesture_started |= response.drag_started();
        gesture_stopped |= response.drag_stopped();
        egui::ComboBox::from_id_salt("world-tone-mapping")
            .selected_text(format!("{:?}", environment.tone_mapping))
            .show_ui(ui, |ui| {
                for mode in [
                    ToneMappingMode::Linear,
                    ToneMappingMode::Reinhard,
                    ToneMappingMode::Aces,
                ] {
                    if ui
                        .selectable_label(environment.tone_mapping == mode, format!("{mode:?}"))
                        .clicked()
                    {
                        environment.tone_mapping = mode;
                        discrete_changed = true;
                    }
                }
            });

        ui.separator();
        ui.label("Fog");
        let (changed, started, stopped) = color_editor(ui, "Colour", &mut environment.fog_color);
        continuous_changed |= changed;
        gesture_started |= started;
        gesture_stopped |= stopped;
        let response =
            ui.add(egui::Slider::new(&mut environment.fog_density, 0.0..=0.1).show_value(true));
        continuous_changed |= response.changed();
        gesture_started |= response.drag_started();
        gesture_stopped |= response.drag_stopped();
        // Beginner density (§10.1): advanced fog fields (sky-blend,
        // falloff, base height) hide behind the filter search; Pro is
        // unchanged.
        if fog_advanced_visible(state.preferences.beginner_mode, &query) {
            let response = ui.add(
                egui::Slider::new(&mut environment.fog_sky_blend, 0.0..=1.0)
                    .suffix(" sky")
                    .show_value(true),
            );
            continuous_changed |= response.changed();
            gesture_started |= response.drag_started();
            gesture_stopped |= response.drag_stopped();
            let response = ui.add(
                egui::Slider::new(&mut environment.fog_height_falloff, 0.0..=0.2)
                    .suffix(" /m")
                    .show_value(true),
            );
            continuous_changed |= response.changed();
            gesture_started |= response.drag_started();
            gesture_stopped |= response.drag_stopped();
            let response = ui.add(
                egui::Slider::new(&mut environment.fog_base_height, -20.0..=200.0)
                    .suffix(" m")
                    .show_value(true),
            );
            continuous_changed |= response.changed();
            gesture_started |= response.drag_started();
            gesture_stopped |= response.drag_stopped();
        } else {
            ui.label(
                RichText::new(
                    "Advanced fog fields (sky blend, falloff, base height) are hidden in Beginner mode — search “fog” in the filter above to reveal them.",
                )
                .weak()
                .small(),
            );
        }
    });
    if !state.preferences.beginner_mode {
        artistic_presets_block!();
    }
    if ui
        .button("Render full scene (CPU)")
        .on_hover_text(
            "Queue a full-scene CPU render on a worker thread and save a timestamped PNG into assets/renders (no GPU)",
        )
        .clicked()
    {
        state.enqueue_scene_render();
    }
    if ui.button("Reset to daylight").clicked() {
        commands::execute(CommandRequest::new(CommandId::ResetWorld), state, ui.ctx());
        environment = state.scene.effective_environment();
        discrete_changed = true;
    }

    if gesture_started {
        state.begin_environment_edit();
    }
    if discrete_changed {
        state.set_environment(environment);
    } else if continuous_changed {
        state.update_environment(environment);
    }
    if gesture_stopped {
        state.end_environment_edit();
    }
}

/// The Game Settings card of the World tab: the project's output, quality
/// and runtime toggles (the same values as Settings -> Project, saved
/// through the same manifest path), and this window's fullscreen toggle.
fn game_settings_section(ui: &mut Ui, state: &mut EditorState) {
    let Some(project) = state.project.as_ref() else {
        return;
    };
    let mut render = project.manifest().render.clone();
    render.apply_preset();
    design::separator(ui);
    design::property_section(ui, "game-settings", "Game Settings", |ui| {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Output").weak());
            changed |= ui
                .add(
                    egui::DragValue::new(&mut render.width)
                        .range(1..=16384)
                        .suffix(" px"),
                )
                .changed();
            ui.label("x");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut render.height)
                        .range(1..=16384)
                        .suffix(" px"),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Window").weak());
            changed |= ui
                .add(
                    egui::DragValue::new(&mut render.window_width)
                        .range(320..=7680)
                        .suffix(" px"),
                )
                .changed();
            ui.label("x");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut render.window_height)
                        .range(240..=4320)
                        .suffix(" px"),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Fullscreen").weak());
            // Toggles this editor window; F11 does the same.
            if ui.checkbox(&mut state.editor_fullscreen, "on").changed() {
                state.fullscreen_request = Some(state.editor_fullscreen);
            }
        });
        if ui.checkbox(&mut render.vsync, "VSync").changed() {
            changed = true;
            render.preset = GraphicsPreset::Custom;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Quality").weak());
            egui::ComboBox::from_id_salt("game-settings-quality")
                .selected_text(render.preset.as_str())
                .show_ui(ui, |ui| {
                    for preset in [
                        GraphicsPreset::Low,
                        GraphicsPreset::Balanced,
                        GraphicsPreset::High,
                        GraphicsPreset::Ultra,
                        GraphicsPreset::Cinematic,
                    ] {
                        if ui
                            .selectable_label(render.preset == preset, preset.as_str())
                            .clicked()
                        {
                            render.preset = preset;
                            render.apply_preset();
                            changed = true;
                        }
                    }
                });
        });
        if ui
            .checkbox(&mut render.shadows_enabled, "Shadows")
            .changed()
        {
            changed = true;
            render.preset = GraphicsPreset::Custom;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Anti-aliasing").weak());
            egui::ComboBox::from_id_salt("game-settings-msaa")
                .selected_text(format!("{}x MSAA", render.msaa_samples))
                .show_ui(ui, |ui| {
                    for samples in [1_u32, 2, 4] {
                        if ui
                            .selectable_label(render.msaa_samples == samples, format!("{samples}x"))
                            .clicked()
                        {
                            render.msaa_samples = samples;
                            changed = true;
                        }
                    }
                });
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(changed, egui::Button::new("Apply"))
                .on_hover_text("Save these settings to the project manifest")
                .clicked()
            {
                state.apply_render_settings(render.clone());
            }
            ui.label(RichText::new("Saved to project.vela.json").weak().small());
        });
    });
}

fn color_editor(ui: &mut Ui, label: &str, value: &mut [f32; 3]) -> (bool, bool, bool) {
    let mut changed = false;
    let mut drag_started = false;
    let mut drag_stopped = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let mut color = Color32::from_rgb(
            (value[0].clamp(0.0, 1.0) * 255.0) as u8,
            (value[1].clamp(0.0, 1.0) * 255.0) as u8,
            (value[2].clamp(0.0, 1.0) * 255.0) as u8,
        );
        let response = ui.color_edit_button_srgba(&mut color);
        changed = response.changed();
        drag_started = response.drag_started();
        drag_stopped = response.drag_stopped();
        if changed {
            let color = color.to_srgba_unmultiplied();
            value[0] = color[0] as f32 / 255.0;
            value[1] = color[1] as f32 / 255.0;
            value[2] = color[2] as f32 / 255.0;
        }
    });
    (changed, drag_started, drag_stopped)
}

fn vector3_editor(ui: &mut Ui, label: &str, value: &mut [f32; 3]) -> (bool, bool) {
    if !label.is_empty() {
        ui.label(label);
    }
    let mut changed = false;
    let mut drag_started = false;
    // Three axes must fit in the inspector column even when the row also
    // carries a revert icon: compact padding/spacing and small axis glyphs
    // keep X/Y/Z fields inside the available width instead of widening the
    // panel by ~23pt per transform row.
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding = vec2(2.0, 2.0);
        ui.horizontal(|ui| {
            for (index, axis) in ["X", "Y", "Z"].iter().enumerate() {
                ui.label(RichText::new(*axis).weak().small());
                let response = ui.add(
                    egui::DragValue::new(&mut value[index])
                        .speed(0.05)
                        .max_decimals(2),
                );
                changed |= response.changed();
                drag_started |= response.drag_started();
            }
        });
    });
    (changed, drag_started)
}

fn bottom_panel(root: &mut Ui, state: &mut EditorState, effective: &EffectiveDockLayout) {
    // §2.2 height rule: below 480pt of window height the dock collapses
    // to its tab bar (the task fallback for the spec's "defaults
    // hidden"); the stored height/visibility are untouched.
    if effective.bottom_tab_bar_only {
        egui::Panel::bottom("assets_console")
            .exact_size(BOTTOM_TAB_BAR_HEIGHT_PT)
            .resizable(false)
            .frame(design::dock_host_frame(root.visuals().dark_mode))
            .show(root, |ui| {
                bottom_shell(ui, state, bottom_tabs_row);
            });
        return;
    }
    drive_panel_size(root, "assets_console", 1, true, effective.bottom_height);
    egui::Panel::bottom("assets_console")
        .resizable(true)
        .default_size(effective.bottom_height)
        .min_size(FixedDockLayout::MIN_BOTTOM_HEIGHT)
        .max_size(effective.bottom_max_height)
        .frame(design::dock_host_frame(root.visuals().dark_mode))
        .show(root, |ui| bottom_content(ui, state));
    // The per-frame drive above keeps the layout settled; only a real
    // separator drag records a new height (§2.2, the same rule as the side
    // panels: a plain click never bakes a clamped or content-pushed height in).
    finish_panel(
        root,
        "assets_console",
        1,
        true,
        effective.bottom_height,
        |state, height| state.record_bottom_height(height),
        state,
    );
}

/// One narrow-window toggle overlay (UI_SPEC §2.2 <640pt minimal mode
/// and the 640–900pt hierarchy rule): the panel's own content function
/// hosted in a tier-3 `Area` anchored to a viewport edge, sized to at
/// most 92% of the screen (§1.2 rule 4). The app-bar toggle that opened
/// it closes it; the × row is the in-overlay exit.
fn panel_overlay(
    root: &mut Ui,
    state: &mut EditorState,
    id: &str,
    anchor: egui::Align2,
    offset: egui::Vec2,
    size: egui::Vec2,
    content: impl FnOnce(&mut Ui, &mut EditorState),
) -> bool {
    let mut close_clicked = false;
    egui::Area::new(egui::Id::unique(id))
        .anchor(anchor, offset)
        .show(root.ctx(), |ui| {
            egui::Frame::window(ui.style()).show(ui, |ui| {
                ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Panel").weak().small());
                        if design::svg_icon_button(ui, "close", "Close panel", false, true) {
                            close_clicked = true;
                        }
                    });
                    design::separator(ui);
                    content(ui, state);
                });
            });
        });
    close_clicked
}

fn hierarchy_overlay(root: &mut Ui, state: &mut EditorState, effective: &EffectiveDockLayout) {
    if !effective.hierarchy_overlay_available || !state.hierarchy_overlay_open {
        return;
    }
    let screen = root.ctx().viewport_rect();
    let size = egui::vec2(
        320.0f32.min(screen.width() * 0.92),
        (screen.height() * 0.8).min(720.0),
    );
    if panel_overlay(
        root,
        state,
        "hierarchy-overlay",
        egui::Align2::LEFT_TOP,
        egui::vec2(8.0, APP_BAR_HEIGHT_PT + 8.0),
        size,
        hierarchy_content,
    ) {
        state.hierarchy_overlay_open = false;
    }
}

fn inspector_overlay(root: &mut Ui, state: &mut EditorState, effective: &EffectiveDockLayout) {
    if !effective.inspector_overlay_available || !state.inspector_overlay_open {
        return;
    }
    let screen = root.ctx().viewport_rect();
    let size = egui::vec2(
        340.0f32.min(screen.width() * 0.92),
        (screen.height() * 0.8).min(720.0),
    );
    if panel_overlay(
        root,
        state,
        "inspector-overlay",
        egui::Align2::RIGHT_TOP,
        egui::vec2(-8.0, APP_BAR_HEIGHT_PT + 8.0),
        size,
        inspector_content,
    ) {
        state.inspector_overlay_open = false;
    }
}

fn bottom_overlay(root: &mut Ui, state: &mut EditorState, effective: &EffectiveDockLayout) {
    if !effective.bottom_overlay_available || !state.bottom_overlay_open {
        return;
    }
    let screen = root.ctx().viewport_rect();
    let height = state
        .preferences
        .layout
        .bottom_height
        .min(screen.height() * 0.7)
        .max(120.0);
    let size = egui::vec2(720.0f32.min(screen.width() * 0.92), height);
    if panel_overlay(
        root,
        state,
        "bottom-overlay",
        egui::Align2::RIGHT_BOTTOM,
        egui::vec2(-8.0, -(STATUS_BAR_HEIGHT_PT + 8.0)),
        size,
        bottom_content,
    ) {
        state.bottom_overlay_open = false;
    }
}

/// How the bottom dock's tab strip fits into the available row width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BottomTabRowMode {
    /// Glyph chips on a single row.
    Icons,
    /// Text-only chips on a single row.
    TextOnly,
    /// Wrapped text-only chips (very narrow docks).
    Wrapped,
}

/// Pure fit decision for the bottom tab strip: icon chips if they fit, else
/// text-only chips, else wrapping. Keeping the strip inside the row width
/// matters because an overflowing row widens the dock's content rect and
/// breaks the width-dependent layout of the tab bodies.
fn bottom_tab_row_mode(available: f32, icon_row: f32, text_row: f32) -> BottomTabRowMode {
    if !available.is_finite() {
        return BottomTabRowMode::Icons;
    }
    if icon_row <= available {
        BottomTabRowMode::Icons
    } else if text_row <= available {
        BottomTabRowMode::TextOnly
    } else {
        BottomTabRowMode::Wrapped
    }
}

fn bottom_tabs_row(ui: &mut Ui, state: &mut EditorState) {
    let active = state.preferences.layout.bottom_tab;
    let tabs: [(BottomDockTab, &'static str, &'static str); 8] = [
        (BottomDockTab::Assets, "folder", "Assets"),
        (BottomDockTab::Console, "ai-activity", "Console"),
        (BottomDockTab::Profiler, "render-timer", "Profiler"),
        (BottomDockTab::Animation, "transport-loop", "Animation"),
        (BottomDockTab::Script, "entity-script", "Script"),
        (BottomDockTab::Debugger, "ai-power", "Debugger"),
        (BottomDockTab::Renders, "render-gallery", "Renders"),
        (BottomDockTab::Terrain, "entity-terrain", "Terrain"),
    ];
    // Fit decision made up front: icon chips on one row when everything
    // fits, then text-only chips on one row, then wrapped text-only chips in
    // a very narrow dock. An overflowing single row used to widen the dock's
    // content rect, which changed the width-dependent layout of the tab
    // bodies (and hid the last tabs and the close button).
    let close_reserve = 32.0;
    let gap = 3.0;
    let icon_row_width = tabs
        .iter()
        .map(|(_, icon, label)| design::dock_tab_width(ui, Some(icon), label))
        .sum::<f32>()
        + gap * (tabs.len() as f32 - 1.0);
    let text_row_width = tabs
        .iter()
        .map(|(_, _, label)| design::dock_tab_width_small(ui, None, label))
        .sum::<f32>()
        + gap * (tabs.len() as f32 - 1.0);
    let available = (ui.available_width() - close_reserve).max(60.0);
    let row_mode = bottom_tab_row_mode(available, icon_row_width, text_row_width);
    let show_icons = row_mode == BottomTabRowMode::Icons;
    let single_row = row_mode != BottomTabRowMode::Wrapped;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let mut selected_tab: Option<BottomDockTab> = None;
        {
            let mut draw_tabs = |ui: &mut Ui| {
                for (target, icon, label) in tabs {
                    let clicked = if show_icons {
                        design::dock_tab_button(ui, Some(icon), label, active == target)
                    } else {
                        design::dock_tab_button_small(ui, None, label, active == target)
                    };
                    if clicked {
                        selected_tab = Some(target);
                    }
                }
            };
            if single_row {
                draw_tabs(ui);
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    draw_tabs(ui);
                });
            }
        }
        if let Some(target) = selected_tab {
            match target {
                BottomDockTab::Assets => {
                    commands::execute(
                        CommandRequest::new(CommandId::SelectAssetsTab),
                        state,
                        ui.ctx(),
                    );
                }
                BottomDockTab::Console => {
                    commands::execute(
                        CommandRequest::new(CommandId::SelectConsoleTab),
                        state,
                        ui.ctx(),
                    );
                }
                BottomDockTab::Profiler => {
                    commands::execute(
                        CommandRequest::new(CommandId::SelectProfilerTab),
                        state,
                        ui.ctx(),
                    );
                }
                BottomDockTab::Animation => {
                    commands::execute(
                        CommandRequest::new(CommandId::SelectAnimationTab),
                        state,
                        ui.ctx(),
                    );
                }
                BottomDockTab::Script => {
                    commands::execute(
                        CommandRequest::new(CommandId::SelectScriptTab),
                        state,
                        ui.ctx(),
                    );
                }
                BottomDockTab::Renders => {
                    commands::execute(
                        CommandRequest::new(CommandId::SelectRendersTab),
                        state,
                        ui.ctx(),
                    );
                }
                BottomDockTab::Debugger => state.set_bottom_tab(BottomDockTab::Debugger),
                BottomDockTab::Terrain => state.set_bottom_tab(BottomDockTab::Terrain),
            }
        }
        // The dock's own close affordance, at the far right of the tab strip.
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if design::svg_icon_button(ui, "close", "Close the bottom dock", false, true) {
                state.set_bottom_panel_visible(false);
            }
        });
    });
}

fn bottom_body(ui: &mut Ui, state: &mut EditorState) {
    match state.preferences.layout.bottom_tab {
        BottomDockTab::Assets => asset_browser(ui, state),
        BottomDockTab::Console => console(ui, state),
        BottomDockTab::Profiler => profiler(ui, state),
        BottomDockTab::Animation => animation_timeline(ui, state),
        BottomDockTab::Script => script_editor(ui, state),
        BottomDockTab::Debugger => debugger_panel(ui, state),
        BottomDockTab::Renders => render_gallery(ui, state),
        BottomDockTab::Terrain => terrain_maker(ui, state),
    }
}

/// Paints the bottom dock's glass card inside the panel and runs `content`
/// in the card's padded content rect.
fn bottom_shell(
    ui: &mut Ui,
    state: &mut EditorState,
    content: impl FnOnce(&mut Ui, &mut EditorState),
) {
    let dark = ui.visuals().dark_mode;
    let inner = design::paint_bottom_glass_card(ui.max_rect(), ui.painter(), dark);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(Align::Min)),
        |ui| content(ui, state),
    );
}

fn bottom_content(ui: &mut Ui, state: &mut EditorState) {
    bottom_shell(ui, state, |ui, state| {
        fill_dock(ui);
        bottom_tabs_row(ui, state);
        design::separator(ui);
        bottom_body(ui, state);
    });
}

/// One rendered image found in the project's renders folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderFile {
    pub name: String,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

/// Lists the image files in a renders directory, sorted by name, with
/// dimensions read from each file's header (0 when unreadable).
pub fn list_render_files(dir: &std::path::Path) -> Vec<RenderFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<RenderFile> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let extension = path.extension()?.to_string_lossy().to_lowercase();
            if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                return None;
            }
            let (width, height) = image::ImageReader::open(&path)
                .ok()
                .and_then(|reader| reader.into_dimensions().ok())
                .unwrap_or((0, 0));
            Some(RenderFile {
                name: entry.file_name().to_string_lossy().into_owned(),
                path,
                width,
                height,
                bytes: entry.metadata().map(|meta| meta.len()).unwrap_or(0),
            })
        })
        .collect();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    files
}

/// Whether a gallery file is one of this editor's CPU terrain studies
/// (queued proofs are `proof-*.png`; the legacy synchronous proof wrote
/// `landscape-proof.png`). Anything else is treated as a real-time
/// `shot` for the kind chip (UI_SPEC §9).
fn is_cpu_proof_name(name: &str) -> bool {
    name.starts_with("proof-") || name == "landscape-proof.png"
}

/// Full-scene CPU renders written by the Render Lab queue (`scene-*.png`).
fn is_full_scene_render_name(name: &str) -> bool {
    name.starts_with("scene-")
}

/// The gallery kind chip for one file (UI_SPEC §9).
fn render_kind_label(name: &str) -> &'static str {
    if is_full_scene_render_name(name) {
        "full-scene render (CPU)"
    } else if is_cpu_proof_name(name) {
        "terrain study — CPU proof"
    } else {
        "shot"
    }
}

/// Opens a file in the OS viewer. Failures log to the console and never
/// panic (UI_SPEC §9 double-click behaviour).
fn open_render_in_os_viewer(state: &mut EditorState, path: &Path) {
    let result = open_os_command(path, false).and_then(|mut command| command.spawn().map(|_| ()));
    if let Err(error) = result {
        state.log(
            LogLevel::Error,
            format!("Could not open {}: {error}", path.display()),
        );
    }
}

/// Reveals a file in the OS file manager (UI_SPEC §9 context menu).
fn reveal_render_in_os(state: &mut EditorState, path: &Path) {
    let result = open_os_command(path, true).and_then(|mut command| command.spawn().map(|_| ()));
    if let Err(error) = result {
        state.log(
            LogLevel::Error,
            format!("Could not reveal {}: {error}", path.display()),
        );
    }
}

fn open_os_command(path: &Path, reveal: bool) -> std::io::Result<std::process::Command> {
    #[cfg(target_os = "windows")]
    {
        let mut command = if reveal {
            let mut command = std::process::Command::new("explorer");
            command.arg(format!("/select,{}", path.display()));
            command
        } else {
            let mut command = std::process::Command::new("cmd");
            command.args(["/C", "start", "", &path.to_string_lossy()]);
            command
        };
        command.stdout(std::process::Stdio::null());
        command.stderr(std::process::Stdio::null());
        Ok(command)
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        if reveal {
            command.arg("-R");
        }
        command.arg(path);
        Ok(command)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut command = std::process::Command::new("xdg-open");
        if reveal {
            if let Some(parent) = path.parent() {
                command.arg(parent);
            } else {
                command.arg(path);
            }
        } else {
            command.arg(path);
        }
        Ok(command)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (path, reveal);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "opening files is not supported on this platform",
        ))
    }
}

/// The queue strip at the top of the Renders dock (UI_SPEC §9): one row
/// per job with its real state and progress, Cancel wired to the
/// renderer's flag. Height zero (nothing drawn) when the queue is empty.
fn render_queue_strip(ui: &mut Ui, state: &mut EditorState) {
    if state.render_queue.is_empty() {
        return;
    }
    // Snapshot the rows first: Cancel / Clear mutate the state.
    let rows: Vec<(u64, String, RenderJobState, f32, u32, u32, bool)> = state
        .render_queue
        .jobs()
        .iter()
        .map(|job| {
            (
                job.id,
                job.label.clone(),
                job.state,
                job.progress,
                job.width,
                job.height,
                job.cancel_requested(),
            )
        })
        .collect();
    let any_terminal = rows
        .iter()
        .any(|(_, _, state, _, _, _, _)| state.is_terminal());
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Render queue ({})", state.render_queue.len()))
                .strong()
                .small(),
        );
        ui.label(RichText::new(CPU_PROOF_HONESTY).weak().small());
        if any_terminal && ui.small_button("Clear finished").clicked() {
            state.clear_finished_render_jobs();
        }
    });
    for (job_id, label, job_state, progress, width, height, cancelling) in &rows {
        ui.horizontal(|ui| {
            let color = match job_state {
                RenderJobState::Queued => None,
                RenderJobState::Rendering => Some(ACCENT),
                RenderJobState::Done => Some(SUCCESS),
                RenderJobState::Failed => Some(ERROR),
                RenderJobState::Cancelled => Some(WARNING),
            };
            let text = if *job_state == RenderJobState::Rendering && *cancelling {
                "Cancelling"
            } else {
                job_state.label()
            };
            let state_label = RichText::new(text).small().strong();
            let state_label = match color {
                Some(color) => state_label.color(color),
                None => state_label.weak(),
            };
            ui.label(state_label);
            ui.label(RichText::new(label.clone()).small());
            ui.label(RichText::new(format!("{width}×{height}")).weak().small());
            if matches!(
                job_state,
                RenderJobState::Rendering | RenderJobState::Queued
            ) {
                ui.add(
                    egui::ProgressBar::new(*progress)
                        .desired_width(170.0)
                        .text(format!("{:.0}%", progress * 100.0)),
                );
            }
            if let Some(job) = state.render_queue.get(*job_id)
                && let Some(error) = &job.error
            {
                ui.label(RichText::new(error.clone()).color(ERROR).small());
            }
            if matches!(
                job_state,
                RenderJobState::Queued | RenderJobState::Rendering
            ) && ui
                .small_button("Cancel")
                .on_hover_text("Sets the renderer's cancel flag; stops at the next row band")
                .clicked()
            {
                state.cancel_render_job(*job_id);
            }
        });
    }
    design::separator(ui);
}

/// The preview strip under the gallery grid (UI_SPEC §9: click selects,
/// the strip shows the larger image and full metadata including the
/// path, with Open / Reveal / Copy path / Delete actions).
fn render_preview_strip(ui: &mut Ui, state: &mut EditorState, files: &[RenderFile]) {
    design::separator(ui);
    let Some(selected) = state.selected_render_path.clone() else {
        ui.label(
            RichText::new("Select a render to preview it here.")
                .weak()
                .small(),
        );
        return;
    };
    let Some(file) = files.iter().find(|file| file.path == selected) else {
        ui.label(
            RichText::new("Select a render to preview it here.")
                .weak()
                .small(),
        );
        return;
    };
    let file = file.clone();
    ui.horizontal(|ui| {
        match state.gallery_texture(&file.path, ui.ctx()) {
            Some(texture) => {
                ui.image((texture.id(), egui::vec2(256.0, 144.0)));
            }
            None => {
                design::draw_svg_icon(ui, "folder", 16.0, ACCENT);
            }
        }
        ui.vertical(|ui| {
            ui.label(RichText::new(&file.name).strong());
            ui.label(RichText::new(render_kind_label(&file.name)).weak().small());
            if file.width > 0 {
                ui.label(
                    RichText::new(format!(
                        "{}×{} · {:.1} KiB",
                        file.width,
                        file.height,
                        file.bytes as f64 / 1024.0
                    ))
                    .weak()
                    .small(),
                );
            } else {
                ui.label(
                    RichText::new(format!("{:.1} KiB", file.bytes as f64 / 1024.0))
                        .weak()
                        .small(),
                );
            }
            ui.label(
                RichText::new(file.path.display().to_string())
                    .weak()
                    .font(design::fira_monospace(design::FONT_CAPTION)),
            );
            ui.horizontal_wrapped(|ui| {
                if design::svg_icon_text_button(ui, "render-open-external", "Open", true, "") {
                    open_render_in_os_viewer(state, &file.path);
                }
                if design::svg_icon_text_button(ui, "render-reveal", "Reveal in folder", true, "") {
                    reveal_render_in_os(state, &file.path);
                }
                if ui.button("Copy path").clicked() {
                    ui.ctx().copy_text(file.path.display().to_string());
                }
                if ui
                    .button(RichText::new("Delete").color(ERROR))
                    .on_hover_text("Asks first: the generic confirm modal deletes the PNG")
                    .clicked()
                {
                    state.request_delete_render(file.path.clone());
                }
            });
        });
    });
}

fn render_gallery(ui: &mut Ui, state: &mut EditorState) {
    render_queue_strip(ui, state);
    let Some(project) = &state.project else {
        design::empty_state(
            ui,
            "No project open",
            "Open a project to browse and queue rendered landscapes.",
        );
        return;
    };
    let dir = project.paths().root().join("assets").join("renders");
    let files = list_render_files(&dir);
    if files.is_empty() {
        design::empty_state(
            ui,
            "No renders yet",
            "Queue a full-scene CPU render to create one.",
        );
        ui.vertical_centered(|ui| {
            let can_queue = state.can_queue_scene_render();
            if design::primary_button(ui, "Render full scene", can_queue) {
                state.enqueue_scene_render();
            }
            if !can_queue {
                ui.label(
                    RichText::new("Needs an open project and a scene camera.")
                        .weak()
                        .small(),
                );
            }
        });
        return;
    }
    // A stale selection (file deleted outside the editor) clears itself.
    if let Some(selected) = &state.selected_render_path
        && !files.iter().any(|file| &file.path == selected)
    {
        state.selected_render_path = None;
    }
    let mut clicked_path: Option<PathBuf> = None;
    let mut opened_path: Option<PathBuf> = None;
    egui::ScrollArea::vertical()
        .id_salt("render-gallery-scroll")
        .show(ui, |ui| {
            ui.label(RichText::new(CPU_PROOF_HONESTY).weak().small());
            ui.horizontal_wrapped(|ui| {
                for file in &files {
                    let texture = state.gallery_texture(&file.path, ui.ctx());
                    let selected =
                        state.selected_render_path.as_deref() == Some(file.path.as_path());
                    ui.vertical(|ui| {
                        ui.set_width(168.0);
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(160.0, 90.0), egui::Sense::click());
                        match &texture {
                            Some(texture) => {
                                ui.put(
                                    rect,
                                    egui::Image::new((texture.id(), egui::vec2(160.0, 90.0))),
                                );
                            }
                            None => {
                                let painter = ui.painter_at(rect);
                                painter.rect_filled(
                                    rect,
                                    design::SURFACE_RADIUS as f32,
                                    ui.visuals().widgets.noninteractive.bg_fill,
                                );
                                painter.text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    "No preview",
                                    egui::FontId::proportional(design::FONT_SMALL),
                                    ui.visuals().weak_text_color(),
                                );
                            }
                        }
                        if selected {
                            ui.painter_at(rect).rect_stroke(
                                rect,
                                design::SURFACE_RADIUS as f32,
                                Stroke::new(2.0, ACCENT),
                                egui::StrokeKind::Inside,
                            );
                        } else if response.hovered() {
                            ui.painter_at(rect).rect_stroke(
                                rect,
                                design::SURFACE_RADIUS as f32,
                                Stroke::new(design::HAIRLINE_PT, ACCENT),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if response.clicked() {
                            clicked_path = Some(file.path.clone());
                        }
                        if response.double_clicked() {
                            opened_path = Some(file.path.clone());
                        }
                        let menu_path = file.path.clone();
                        response.context_menu(|ui| {
                            if design::svg_icon_text_button(
                                ui,
                                "render-open-external",
                                "Open",
                                true,
                                "",
                            ) {
                                ui.close();
                                open_render_in_os_viewer(state, &menu_path);
                            }
                            if design::svg_icon_text_button(
                                ui,
                                "render-reveal",
                                "Reveal in folder",
                                true,
                                "",
                            ) {
                                ui.close();
                                reveal_render_in_os(state, &menu_path);
                            }
                            if ui.button("Copy path").clicked() {
                                ui.close();
                                ui.ctx().copy_text(menu_path.display().to_string());
                            }
                            if design::svg_icon_text_button(ui, "delete", "Delete", true, "") {
                                ui.close();
                                state.request_delete_render(menu_path.clone());
                            }
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&file.name).strong().small()).truncate(),
                        );
                        if file.width > 0 {
                            ui.label(
                                RichText::new(format!(
                                    "{}×{} · {:.1} KiB",
                                    file.width,
                                    file.height,
                                    file.bytes as f64 / 1024.0
                                ))
                                .weak()
                                .small(),
                            );
                        } else {
                            ui.label(
                                RichText::new(format!("{:.1} KiB", file.bytes as f64 / 1024.0))
                                    .weak()
                                    .small(),
                            );
                        }
                        ui.label(RichText::new(render_kind_label(&file.name)).weak().small());
                    });
                }
            });
        });
    if let Some(path) = clicked_path {
        state.select_render(path);
    }
    if let Some(path) = opened_path {
        state.select_render(path.clone());
        open_render_in_os_viewer(state, &path);
    }
    render_preview_strip(ui, state, &files);
}

/// The Terrain Maker: the brush of the region terrain and a summary of the
/// terrain being edited. The stroke itself is the viewport's Sculpt tool.
fn terrain_maker(ui: &mut Ui, state: &mut EditorState) {
    fill_dock(ui);
    design::panel_heading_with_icon(
        ui,
        Some("entity-terrain"),
        "Terrain Maker",
        Some("region terrain"),
    );
    let source =
        state.selected.and_then(
            |id| match state.scene.component(id, ComponentKind::Terrain) {
                Ok(Component::Terrain(terrain)) => Some(terrain.source.clone()),
                _ => None,
            },
        );
    match &source {
        Some(source) => ui.label(RichText::new(source.as_str()).monospace().small()),
        None => ui.label(
            RichText::new(
                "Select an entity with a Terrain component, or add one from the Add menu.",
            )
            .weak()
            .small(),
        ),
    };
    ui.horizontal(|ui| {
        ui.label("Brush");
        let mut brush = state.terrain_paint_layer;
        egui::ComboBox::from_id_salt("terrain-maker-brush")
            .selected_text(match brush {
                None => "Height".to_owned(),
                Some(layer) => format!("Layer {}", layer + 1),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut brush, None, "Height");
                for layer in 0..4 {
                    ui.selectable_value(&mut brush, Some(layer), format!("Layer {}", layer + 1));
                }
            });
        state.terrain_paint_layer = brush;
    });
    ui.add(egui::Slider::new(&mut state.terrain_brush_radius, 1.0..=64.0).text("Radius (m)"));
    ui.add(egui::Slider::new(&mut state.terrain_brush_strength, 0.1..=4.0).text("Strength"));
    ui.label(
        RichText::new(
            "Sculpt tool: drag raises, Shift lowers, Alt smooths. \
             A layer brush paints its material weights.",
        )
        .weak()
        .small(),
    );
    design::separator(ui);
    let Some(source) = source else {
        return;
    };
    let regions = state
        .terrain_storages
        .get(&source)
        .map(|storage| storage.region_count());
    let revision = state.terrain_revision(&source);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{} regions · revision {revision}",
                regions
                    .map(|count| count.to_string())
                    .unwrap_or_else(|| "not loaded".to_owned()),
            ))
            .small(),
        );
        if ui
            .small_button("Reload")
            .on_hover_text("Forget the cached regions and read them from disk again")
            .clicked()
        {
            state.terrain_storages.remove(&source);
            state.terrain_revisions.remove(&source);
            let _ = state.terrain_storage(&source);
        }
        if ui
            .small_button("Apply spline")
            .on_hover_text("Flatten a path or carve a river along the selected spline")
            .clicked()
        {
            match state.apply_spline_to_terrain() {
                Ok(summary) => state.log(crate::state::LogLevel::Info, summary),
                Err(error) => state.log(crate::state::LogLevel::Warning, error),
            }
        }
    });
    // The material layers the brush paints into, assigned where they are
    // painted instead of in a distant Material section.
    let material =
        state.selected.and_then(
            |id| match state.scene.component(id, ComponentKind::Material) {
                Ok(Component::Material(material)) => Some(material.clone()),
                _ => None,
            },
        );
    if let Some(mut material) = material {
        design::separator(ui);
        ui.label(RichText::new("Paint layers").strong().small());
        let mut changed = false;
        for (label, slot) in [
            ("Base colour", 0_usize),
            ("Layer 1", 1),
            ("Layer 2", 2),
            ("Layer 3", 3),
        ] {
            let field = match slot {
                0 => &mut material.base_color_texture,
                1 => &mut material.layer1_texture,
                2 => &mut material.layer2_texture,
                _ => &mut material.layer3_texture,
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).weak().small());
                let mut value = field.clone().unwrap_or_default();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut value)
                            .hint_text("texture path")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    *field = if value.trim().is_empty() {
                        None
                    } else {
                        Some(value)
                    };
                    changed = true;
                }
            });
        }
        if changed {
            state.set_material(material);
        }
    }
}

// ---------------------------------------------------------------------------
// Asset browser
// ---------------------------------------------------------------------------

/// Height reserved for the import / selection footer row of the browser.
const ASSET_FOOTER_HEIGHT: f32 = 30.0;
/// Width of the folder sidebar when the dock is wide enough to show it.
const ASSET_SIDEBAR_WIDTH: f32 = 168.0;
/// Fixed widths of the asset-browser toolbar controls. The search field takes
/// the leftover; reserving the real widths (rather than label text estimates)
/// keeps every control inside the dock.
const ASSET_SORT_COMBO_WIDTH: f32 = 136.0;
const ASSET_KIND_COMBO_WIDTH: f32 = 96.0;
const ASSET_VIEW_BUTTON_WIDTH: f32 = 44.0;
const ASSET_TOOLBAR_ICON_WIDTH: f32 = 26.0;
const ASSET_TOOLBAR_SPACING: f32 = 6.0;
/// Below this browser width (540pt: the sidebar plus three grid columns)
/// the sidebar is hidden and the breadcrumb is the only navigation, so the
/// grid keeps a usable number of columns.
const ASSET_SIDEBAR_MIN_WIDTH: f32 = 540.0;

/// One entry shown by the asset browser (folder first, then files).
#[derive(Clone, Debug)]
enum AssetEntry {
    Folder {
        path: String,
        name: String,
        items: usize,
    },
    File(AssetFileEntry),
}

/// The light-weight copy of a `FileCache` the browser sorts and draws (no
/// checksums or dependency lists cloned every frame).
#[derive(Clone, Debug)]
struct AssetFileEntry {
    path: String,
    name: String,
    kind: vela_assets::AssetKind,
    size: u64,
    modified_time: u64,
}

/// Folder shortcuts at the top of the sidebar; only those that exist in the
/// open project are shown.
const ASSET_FAVORITES: [(&str, &str); 9] = [
    ("res://", ""),
    ("scenes", "scenes"),
    ("assets", "assets"),
    ("textures", "assets/textures"),
    ("models", "assets/models"),
    ("materials", "assets/materials"),
    ("audio", "assets/audio"),
    ("sounds", "assets/sounds"),
    ("scripts", "scripts"),
];

/// Deferred browser actions. Rendering borrows the scanned cache out of the
/// editor state (`state.assets.take()`), so every state mutation is collected
/// here and applied once the cache is restored.
#[derive(Clone, Debug)]
enum AssetAction {
    Select {
        path: String,
        modifiers: Modifiers,
        ordered: Vec<String>,
    },
    ClearSelection,
    Navigate(String),
    Open(String),
    Locate {
        path: String,
        file: bool,
    },
    Rescan,
    Import,
}

/// The sorted, filtered content of one browser frame.
struct AssetView {
    entries: Vec<AssetEntry>,
    /// File paths in display order (Shift-click ranges).
    ordered_files: Vec<String>,
    total_files: usize,
    /// Files in the current scope that pass the type filter.
    scoped_files: usize,
    searching: bool,
}

fn asset_file_entry(file: &vela_assets::FileCache) -> AssetFileEntry {
    AssetFileEntry {
        path: file.path.clone(),
        name: file
            .path
            .rsplit('/')
            .next()
            .unwrap_or(file.path.as_str())
            .to_owned(),
        kind: file.kind,
        size: file.size,
        modified_time: file.modified_time,
    }
}

fn count_directory_items(directory: &vela_assets::DirectoryCache) -> usize {
    directory.files.len()
        + directory
            .dirs
            .values()
            .map(|child| 1 + count_directory_items(child))
            .sum::<usize>()
}

fn asset_kind_rank(kind: vela_assets::AssetKind) -> u8 {
    use vela_assets::AssetKind;
    match kind {
        AssetKind::Texture => 0,
        AssetKind::Model => 1,
        AssetKind::Audio => 2,
        AssetKind::Scene => 3,
        AssetKind::Script => 4,
    }
}

fn asset_kind_label(kind: vela_assets::AssetKind) -> &'static str {
    use vela_assets::AssetKind;
    match kind {
        AssetKind::Texture => "Texture",
        AssetKind::Model => "Model",
        AssetKind::Audio => "Audio",
        AssetKind::Scene => "Scene",
        AssetKind::Script => "Script",
    }
}

fn asset_kind_color(t: &design::tokens::Tokens, kind: vela_assets::AssetKind) -> Color32 {
    use vela_assets::AssetKind;
    if t.dark {
        match kind {
            AssetKind::Texture => Color32::from_rgb(126, 204, 240),
            AssetKind::Model => Color32::from_rgb(150, 220, 176),
            AssetKind::Audio => Color32::from_rgb(240, 190, 124),
            AssetKind::Scene => Color32::from_rgb(196, 172, 244),
            AssetKind::Script => Color32::from_rgb(238, 214, 132),
        }
    } else {
        match kind {
            AssetKind::Texture => Color32::from_rgb(20, 120, 170),
            AssetKind::Model => Color32::from_rgb(34, 130, 86),
            AssetKind::Audio => Color32::from_rgb(170, 104, 24),
            AssetKind::Scene => Color32::from_rgb(104, 78, 180),
            AssetKind::Script => Color32::from_rgb(140, 100, 20),
        }
    }
}

fn compare_asset_files(
    a: &AssetFileEntry,
    b: &AssetFileEntry,
    sort: AssetSort,
) -> std::cmp::Ordering {
    let by_name = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    };
    match sort {
        AssetSort::NameAsc => by_name(),
        AssetSort::NameDesc => b
            .name
            .to_ascii_lowercase()
            .cmp(&a.name.to_ascii_lowercase())
            .then_with(|| b.path.cmp(&a.path)),
        AssetSort::SizeDesc => b.size.cmp(&a.size).then_with(by_name),
        AssetSort::SizeAsc => a.size.cmp(&b.size).then_with(by_name),
        AssetSort::Kind => asset_kind_rank(a.kind)
            .cmp(&asset_kind_rank(b.kind))
            .then_with(by_name),
    }
}

/// Collects the entries the browser shows for the current folder, search
/// text, type filter and sort order. A search covers the whole project; an
/// empty search lists the current folder (sub-folders first, then files).
/// Resolves a project-relative folder (`""` for the root) through the nested
/// directory tree the scanner stores. `FileSystemCache::scan` keeps only the
/// root in `directories` and nests every child under `DirectoryCache::dirs`,
/// so looking a folder path up directly in `directories` always missed and
/// the browser fell back to showing the project root for every folder.
fn find_asset_directory<'a>(
    cache: &'a vela_assets::FileSystemCache,
    path: &str,
) -> Option<&'a vela_assets::DirectoryCache> {
    let mut directory = cache.directories.get("")?;
    for part in path.split('/').filter(|part| !part.is_empty()) {
        directory = directory.dirs.get(part)?;
    }
    Some(directory)
}

fn collect_asset_entries(
    cache: &vela_assets::FileSystemCache,
    grid_dir: &str,
    query: &str,
    kind_filter: AssetKindFilter,
    sort: AssetSort,
) -> AssetView {
    let root = cache.directories.get("");
    let total_files = root.map(count_directory_items).unwrap_or(0);
    let query = query.trim().to_ascii_lowercase();
    let searching = !query.is_empty();
    let mut entries = Vec::new();
    let mut ordered_files = Vec::new();
    let mut scoped_files = 0;

    if searching {
        if let Some(root) = root {
            let mut files = Vec::new();
            collect_matching_files(root, &query, kind_filter, &mut files);
            files.sort_by(|a, b| compare_asset_files(a, b, sort));
            ordered_files = files.iter().map(|file| file.path.clone()).collect();
            scoped_files = files.len();
            entries = files.into_iter().map(AssetEntry::File).collect();
        }
    } else if let Some(directory) = find_asset_directory(cache, grid_dir).or(root) {
        let mut folders: Vec<AssetEntry> = directory
            .dirs
            .values()
            .map(|child| {
                let name = child
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or(child.path.as_str())
                    .to_owned();
                AssetEntry::Folder {
                    path: child.path.clone(),
                    name,
                    items: count_directory_items(child),
                }
            })
            .collect();
        folders.sort_by(|a, b| match (a, b) {
            (AssetEntry::Folder { name: a, .. }, AssetEntry::Folder { name: b, .. }) => {
                match sort {
                    AssetSort::NameDesc => b.to_ascii_lowercase().cmp(&a.to_ascii_lowercase()),
                    _ => a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()),
                }
            }
            _ => std::cmp::Ordering::Equal,
        });
        let mut files: Vec<AssetFileEntry> = directory
            .files
            .values()
            .filter(|file| kind_filter.matches(file.kind))
            .map(asset_file_entry)
            .collect();
        scoped_files = files.len();
        files.sort_by(|a, b| compare_asset_files(a, b, sort));
        ordered_files = files.iter().map(|file| file.path.clone()).collect();
        entries = folders;
        entries.extend(files.into_iter().map(AssetEntry::File));
    }
    AssetView {
        entries,
        ordered_files,
        total_files,
        scoped_files,
        searching,
    }
}

/// The asset browser: a searchable, sortable, filterable glass browser with
/// a responsive grid (or a compact list), breadcrumbs, a collapsible folder
/// sidebar, lazy bounded thumbnails, multi-selection, context menus, drag
/// payloads and explicit empty / loading / error states.
fn asset_browser(ui: &mut Ui, state: &mut EditorState) {
    let mut actions: Vec<AssetAction> = Vec::new();

    // ---- toolbar: search, sort, type filter, view mode, rescan ----
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ASSET_TOOLBAR_SPACING;
        // Reserve the real outer widths of the controls that follow the
        // search field (two combo boxes, Grid/List buttons, the rescan icon
        // and the gaps between them) so the search field takes exactly the
        // leftover room. Estimating combo widths from their label text was
        // ~58pt too small and pushed List/rescan past the dock's right edge.
        let controls = ASSET_SORT_COMBO_WIDTH
            + ASSET_KIND_COMBO_WIDTH
            + 2.0 * ASSET_VIEW_BUTTON_WIDTH
            + ASSET_TOOLBAR_ICON_WIDTH
            + 5.0 * ASSET_TOOLBAR_SPACING
            + 2.0;
        let clear_extra = if state.asset_search.is_empty() {
            0.0
        } else {
            ASSET_TOOLBAR_ICON_WIDTH + ASSET_TOOLBAR_SPACING
        };
        let search_width = (ui.available_width() - controls - clear_extra).clamp(72.0, 360.0);
        let search = ui.add(
            egui::TextEdit::singleline(&mut state.asset_search)
                .hint_text("Search project files…")
                .desired_width(search_width),
        );
        if search.has_focus()
            && ui.input(|input| input.key_pressed(Key::Escape))
            && !state.asset_search.is_empty()
        {
            state.asset_search.clear();
        }
        if !state.asset_search.is_empty()
            && design::svg_icon_button(ui, "close", "Clear search", false, true)
        {
            state.asset_search.clear();
        }
        let mut sort = state.asset_sort;
        egui::ComboBox::from_id_salt("asset-sort")
            .selected_text(RichText::new(sort.label()).small())
            .width(ASSET_SORT_COMBO_WIDTH)
            .show_ui(ui, |ui| {
                for option in AssetSort::ALL {
                    ui.selectable_value(&mut sort, option, option.label());
                }
            });
        state.set_asset_sort(sort);
        let mut kind_filter = state.asset_kind_filter;
        egui::ComboBox::from_id_salt("asset-kind-filter")
            .selected_text(RichText::new(kind_filter.label()).small())
            .width(ASSET_KIND_COMBO_WIDTH)
            .show_ui(ui, |ui| {
                for option in AssetKindFilter::ALL {
                    ui.selectable_value(&mut kind_filter, option, option.label());
                }
            });
        state.set_asset_kind_filter(kind_filter);
        for (mode, label, tip) in [
            (
                AssetViewMode::Grid,
                "Grid",
                "Show assets as a grid of cards",
            ),
            (AssetViewMode::List, "List", "Show assets as a compact list"),
        ] {
            if design::toolbar_button(ui, label, state.asset_view_mode == mode, true, tip) {
                state.set_asset_view_mode(mode);
            }
        }
        if design::svg_icon_button(ui, "asset-rescan", "Rescan project files", false, true) {
            actions.push(AssetAction::Rescan);
        }
    });
    ui.add_space(2.0);

    // ---- no cache yet: error / indexing / no project states ----
    let Some(cache) = state.assets.take() else {
        ui.add_space(4.0);
        if let Some(error) = state.asset_scan_error.clone() {
            design::state_card(
                ui,
                "ai-power",
                "Project files could not be scanned",
                &error,
                Some(ERROR),
            );
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                if ui.button("Retry scan").clicked() {
                    actions.push(AssetAction::Rescan);
                }
            });
        } else if state.project.is_some() {
            ui.vertical_centered(|ui| {
                ui.spinner();
            });
            design::state_card(
                ui,
                "asset-rescan",
                "Indexing project files…",
                "The asset database is being built. This only takes a moment.",
                None,
            );
            ui.ctx().request_repaint();
        } else {
            design::state_card(
                ui,
                "folder-open",
                "No project open",
                "Open a project to browse its scenes, textures, models and scripts here.",
                None,
            );
        }
        apply_asset_actions(state, actions, ui.ctx());
        return;
    };

    let view = collect_asset_entries(
        &cache,
        &state.asset_grid_dir,
        &state.asset_search,
        state.asset_kind_filter,
        state.asset_sort,
    );

    // ---- body: optional folder sidebar + breadcrumb and grid/list ----
    let body_height = (ui.available_height() - ASSET_FOOTER_HEIGHT - 4.0).max(64.0);
    let available_width = ui.available_width();
    let show_sidebar =
        available_width >= ASSET_SIDEBAR_MIN_WIDTH && cache.directories.contains_key("");
    let t = design::tokens::of(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        if show_sidebar && let Some(root) = cache.directories.get("") {
            ui.allocate_ui_with_layout(
                vec2(ASSET_SIDEBAR_WIDTH, body_height),
                egui::Layout::top_down(Align::Min),
                |ui| {
                    ui.set_min_width(ASSET_SIDEBAR_WIDTH);
                    ui.set_max_width(ASSET_SIDEBAR_WIDTH);
                    ui.set_min_height(body_height);
                    asset_sidebar(ui, state, &cache, root, &mut actions);
                },
            );
            let (line, _) = ui.allocate_exact_size(vec2(1.0, body_height), Sense::hover());
            ui.painter().vline(
                line.center().x,
                line.y_range(),
                Stroke::new(design::HAIRLINE_PT, t.border),
            );
            ui.add_space(4.0);
        }
        let grid_width = ui.available_width().max(96.0);
        ui.allocate_ui_with_layout(
            vec2(grid_width, body_height),
            egui::Layout::top_down(Align::Min),
            |ui| {
                ui.set_min_width(grid_width);
                ui.set_max_width(grid_width);
                ui.set_min_height(body_height);
                asset_breadcrumb(ui, state, &view, &mut actions);
                ui.add_space(2.0);
                if view.entries.is_empty() {
                    asset_empty_view(ui, state, &view, &mut actions);
                } else {
                    match state.asset_view_mode {
                        AssetViewMode::Grid => asset_grid_view(ui, state, &view, &mut actions),
                        AssetViewMode::List => asset_list_view(ui, state, &view, &mut actions),
                    }
                }
            },
        );
    });
    ui.add_space(2.0);
    asset_footer(ui, state, &view, &mut actions);

    state.assets = Some(cache);
    apply_asset_actions(state, actions, ui.ctx());
}

/// Applies the browser actions collected during rendering, after the scanned
/// cache has been put back into the editor state.
fn apply_asset_actions(state: &mut EditorState, actions: Vec<AssetAction>, ctx: &egui::Context) {
    for action in actions {
        match action {
            AssetAction::Select {
                path,
                modifiers,
                ordered,
            } => state.click_asset(&path, modifiers, &ordered),
            AssetAction::ClearSelection => state.clear_asset_selection(),
            AssetAction::Navigate(path) => {
                state.asset_grid_dir = path.clone();
                state.reveal_asset_dir(&path);
                state.expanded_asset_dirs.insert(path);
            }
            AssetAction::Open(path) => {
                state.select_asset(&path);
                if let CommandOutcome::Failed(message) = commands::execute(
                    CommandRequest::new(CommandId::OpenSelectedAsset),
                    state,
                    ctx,
                ) {
                    state.log(LogLevel::Warning, message);
                }
            }
            AssetAction::Locate { path, file } => {
                if let Some(root) = state
                    .project
                    .as_ref()
                    .map(|project| project.paths().root().to_path_buf())
                {
                    let absolute = root.join(&path);
                    if file {
                        reveal_render_in_os(state, &absolute);
                    } else {
                        open_render_in_os_viewer(state, &absolute);
                    }
                }
            }
            AssetAction::Rescan => {
                if let CommandOutcome::Failed(message) = commands::execute(
                    CommandRequest::new(CommandId::RescanAssetDatabase),
                    state,
                    ctx,
                ) {
                    state.log(LogLevel::Warning, message);
                }
            }
            AssetAction::Import => {
                if let CommandOutcome::Failed(message) =
                    commands::execute(CommandRequest::new(CommandId::ImportAsset), state, ctx)
                {
                    state.log(LogLevel::Warning, message);
                }
            }
        }
    }
}

/// A single-line text galley that truncates with `…` at `max_width`.
fn truncated_galley(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = max_width.max(8.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ui.ctx().fonts_mut(|fonts| fonts.layout_job(job))
}

fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// The uppercase file-type badge of a file name ("PNG", "JPG", "GLB", …).
fn asset_extension_label(name: &str) -> String {
    let extension = Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_uppercase();
    if extension.is_empty() {
        "FILE".to_owned()
    } else if extension == "JPEG" {
        "JPG".to_owned()
    } else if extension.len() > 4 {
        extension[..4].to_owned()
    } else {
        extension
    }
}

/// Formats a Unix timestamp as `YYYY-MM-DD` (UTC) without a date crate.
fn format_modified_date(unix_seconds: u64) -> String {
    if unix_seconds == 0 {
        return "—".to_owned();
    }
    let days = (unix_seconds / 86_400) as i64;
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

fn breadcrumb_button(ui: &mut Ui, label: &str, current: bool) -> bool {
    let t = design::tokens::of(ui.visuals().dark_mode);
    let text = if current {
        RichText::new(label)
            .font(design::fira_bold(design::FONT_SMALL))
            .color(t.text)
    } else {
        RichText::new(label)
            .font(FontId::proportional(design::FONT_SMALL))
            .color(t.accent_text)
    };
    ui.add(
        Button::new(text)
            .fill(if current {
                t.card
            } else {
                Color32::TRANSPARENT
            })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(design::tokens::RADIUS_SM))
            .min_size(vec2(0.0, 22.0)),
    )
    .on_hover_text(label)
    .clicked()
}

/// Breadcrumb of the shown folder (`res://` + one chip per segment), the
/// current item count and, while searching, a hint that the search covers
/// the whole project.
fn asset_breadcrumb(
    ui: &mut Ui,
    state: &EditorState,
    view: &AssetView,
    actions: &mut Vec<AssetAction>,
) {
    let t = design::tokens::of(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if breadcrumb_button(ui, "res://", state.asset_grid_dir.is_empty()) {
            actions.push(AssetAction::Navigate(String::new()));
        }
        let parts: Vec<&str> = state
            .asset_grid_dir
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        let mut prefix = String::new();
        for (index, part) in parts.iter().enumerate() {
            prefix.push_str(part);
            if index + 1 < parts.len() {
                prefix.push('/');
            }
            ui.label(RichText::new("/").color(t.text_faint).small());
            let target = prefix.clone();
            if breadcrumb_button(ui, part, index + 1 == parts.len()) {
                actions.push(AssetAction::Navigate(target));
            }
        }
        if view.searching {
            ui.add_space(4.0);
            ui.label(
                RichText::new("· whole-project search")
                    .color(t.text_faint)
                    .small(),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let count = if view.searching {
                format!(
                    "{} match{}",
                    view.entries.len(),
                    if view.entries.len() == 1 { "" } else { "es" }
                )
            } else {
                let items = view.entries.len();
                format!("{items} item{}", if items == 1 { "" } else { "s" })
            };
            ui.label(RichText::new(count).color(t.text_muted).small());
        });
    });
}

/// Empty / filtered-out states of the browser body with the action that
/// resolves them.
fn asset_empty_view(
    ui: &mut Ui,
    state: &mut EditorState,
    view: &AssetView,
    actions: &mut Vec<AssetAction>,
) {
    ui.add_space((ui.available_height() * 0.18).clamp(6.0, 40.0));
    if view.total_files == 0 {
        design::state_card(
            ui,
            "folder-open",
            "No project files yet",
            "Drop files onto the editor or import a file from the bar below to add the first asset.",
            None,
        );
    } else if view.searching {
        design::state_card(
            ui,
            "search",
            "No matching files",
            &format!(
                "Nothing matches “{}” with the {} filter. Try a shorter search or another type.",
                state.asset_search.trim(),
                state.asset_kind_filter.label().to_ascii_lowercase()
            ),
            None,
        );
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            if ui.button("Clear search").clicked() {
                state.asset_search.clear();
            }
            if state.asset_kind_filter != AssetKindFilter::All
                && ui.button("Show all types").clicked()
            {
                state.set_asset_kind_filter(AssetKindFilter::All);
            }
        });
    } else if state.asset_kind_filter != AssetKindFilter::All {
        let label = state.asset_kind_filter.label().to_ascii_lowercase();
        design::state_card(
            ui,
            "filter",
            &format!(
                "No {} assets in this folder",
                state.asset_kind_filter.label()
            ),
            &format!(
                "The folder “res://{}” has no {label} files. Show all types or pick another folder.",
                state.asset_grid_dir
            ),
            None,
        );
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            if ui.button("Show all types").clicked() {
                state.set_asset_kind_filter(AssetKindFilter::All);
            }
        });
    } else {
        design::state_card(
            ui,
            "folder-open",
            "This folder is empty",
            "Pick another folder from the sidebar or breadcrumb, drop files here, or import from the bar below.",
            None,
        );
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            if !state.asset_grid_dir.is_empty() && ui.button("Go to project root").clicked() {
                actions.push(AssetAction::Navigate(String::new()));
            }
        });
    }
}

/// Thumbnail lookup of one card: cached hits are instant; cache misses are
/// only decoded when the card intersects the visible clip rect and the
/// per-frame decode budget still has room.
fn asset_card_thumbnail(
    state: &mut EditorState,
    ctx: &egui::Context,
    path: &str,
    card_rect: Rect,
    clip: Rect,
    decode_budget: &mut usize,
) -> Option<egui::TextureHandle> {
    let extension = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !crate::state::asset_thumbnail_supported(extension) {
        return None;
    }
    if let Some(cached) = state.asset_thumbnails.get(path) {
        let cached = cached.clone();
        if cached.is_some() && clip.intersects(card_rect) {
            state.asset_thumbnail_cache.touch(Path::new(path));
        }
        return cached;
    }
    if *decode_budget == 0 || !clip.intersects(card_rect) {
        return None;
    }
    *decode_budget -= 1;
    state.asset_thumbnail(ctx, path)
}

/// Number of cards that fit on one grid row: `available` width, fixed cell
/// width and gap. Never zero, so a very narrow dock still shows one column.
fn asset_grid_columns(available: f32, cell_width: f32, gap: f32) -> usize {
    if !available.is_finite() || !cell_width.is_finite() || !gap.is_finite() {
        return 1;
    }
    let pitch = cell_width.max(1.0) + gap.max(0.0);
    (((available.max(0.0) + gap.max(0.0)) / pitch).floor() as usize).max(1)
}

/// Responsive card grid: the column count is derived from the measured
/// available width (`ASSET_CELL_WIDTH` + `ASSET_GAP`); every row is an
/// explicit horizontal run of at most `cols` fixed-width cards, so entries
/// always wrap left-to-right and never stack in a single column.
fn asset_grid_view(
    ui: &mut Ui,
    state: &mut EditorState,
    view: &AssetView,
    actions: &mut Vec<AssetAction>,
) {
    let gap = design::tokens::ASSET_GAP;
    let available = ui.available_width().max(1.0);
    let cell_width = design::tokens::ASSET_CELL_WIDTH.min(available);
    let columns = asset_grid_columns(available, cell_width, gap);
    let mut decode_budget = crate::state::ASSET_THUMBNAIL_DECODES_PER_FRAME;
    egui::ScrollArea::vertical()
        .id_salt("asset-grid-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            ui.set_min_width(available);
            let clip = ui.clip_rect();
            for row in view.entries.chunks(columns) {
                ui.horizontal(|ui| {
                    for entry in row {
                        match entry {
                            AssetEntry::Folder { path, name, items } => {
                                asset_folder_card(ui, path, name, *items, cell_width, actions);
                            }
                            AssetEntry::File(file) => {
                                asset_file_card(
                                    ui,
                                    state,
                                    file,
                                    cell_width,
                                    &view.ordered_files,
                                    &mut decode_budget,
                                    clip,
                                    actions,
                                );
                            }
                        }
                    }
                });
            }
            // Clicking the empty space below the cards clears the selection.
            let rest = ui.available_size_before_wrap();
            let (_, background) = ui.allocate_exact_size(
                vec2(rest.x.max(1.0), rest.y.clamp(24.0, 400.0)),
                Sense::click(),
            );
            if background.clicked() {
                actions.push(AssetAction::ClearSelection);
            }
        });
}

/// One folder card of the grid: soft preview well, folder glyph, name and
/// item count; double-click (or context menu) enters the folder.
fn asset_folder_card(
    ui: &mut Ui,
    path: &str,
    name: &str,
    items: usize,
    width: f32,
    actions: &mut Vec<AssetAction>,
) {
    let t = design::tokens::of(ui.visuals().dark_mode);
    let (rect, response) =
        asset_card_slot(ui, vec2(width, design::tokens::ASSET_CELL_HEIGHT), path);
    let hovered = response.hovered();
    let painter = ui.painter_at(rect);
    let radius = CornerRadius::same(design::tokens::RADIUS_MD);
    if hovered {
        painter.rect_filled(
            rect.translate(vec2(0.0, 1.5)).shrink2(vec2(2.0, 1.0)),
            radius,
            t.shadow_color(if t.dark { 80 } else { 36 }),
        );
    }
    painter.rect_filled(rect, radius, if hovered { t.card_hover } else { t.card });
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(
            design::tokens::STROKE_HAIRLINE,
            if hovered {
                t.accent_alpha(150)
            } else {
                t.border
            },
        ),
        StrokeKind::Inside,
    );
    painter.hline(
        (rect.left() + 10.0)..=(rect.right() - 10.0),
        rect.top() + 1.5,
        Stroke::new(1.0, t.highlight),
    );
    let preview = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 8.0 + 27.0),
        vec2(62.0, 54.0),
    );
    painter.rect_filled(
        preview,
        CornerRadius::same(design::tokens::RADIUS_SM),
        t.accent_alpha(if t.dark { 24 } else { 18 }),
    );
    painter.circle_filled(
        preview.center(),
        20.0,
        t.accent_alpha(if t.dark { 30 } else { 26 }),
    );
    design::paint_svg_icon_at(
        ui,
        Rect::from_center_size(preview.center(), vec2(30.0, 30.0)),
        if hovered { "folder-open" } else { "folder" },
        t.accent_text,
    );
    let name_galley = truncated_galley(
        ui,
        name,
        FontId::proportional(design::FONT_SMALL),
        t.text,
        width - 12.0,
    );
    painter.galley(
        pos2(
            rect.center().x - name_galley.size().x * 0.5,
            rect.top() + 67.0,
        ),
        name_galley,
        t.text,
    );
    let subtitle = format!("{items} item{}", if items == 1 { "" } else { "s" });
    let sub_galley = truncated_galley(
        ui,
        &subtitle,
        FontId::proportional(10.5),
        t.text_faint,
        width - 12.0,
    );
    painter.galley(
        pos2(
            rect.center().x - sub_galley.size().x * 0.5,
            rect.top() + 82.0,
        ),
        sub_galley,
        t.text_faint,
    );
    let tooltip = format!(
        "res://{path}\n{items} item{} · double-click to open",
        if items == 1 { "" } else { "s" }
    );
    asset_card_interactions(ui, &response, path, false, &[], actions, &tooltip);
}

/// One file card of the grid: recessed preview well with a lazily decoded
/// thumbnail (or the kind glyph), an extension badge and the elided name.
#[allow(clippy::too_many_arguments)]
fn asset_file_card(
    ui: &mut Ui,
    state: &mut EditorState,
    file: &AssetFileEntry,
    width: f32,
    ordered_files: &[String],
    decode_budget: &mut usize,
    clip: Rect,
    actions: &mut Vec<AssetAction>,
) {
    let t = design::tokens::of(ui.visuals().dark_mode);
    let selected = state.asset_is_selected(&file.path);
    let (rect, response) = asset_card_slot(
        ui,
        vec2(width, design::tokens::ASSET_CELL_HEIGHT),
        &file.path,
    );
    let hovered = response.hovered();
    let painter = ui.painter_at(rect);
    let radius = CornerRadius::same(design::tokens::RADIUS_MD);
    if selected || hovered {
        painter.rect_filled(
            rect.translate(vec2(0.0, 1.5)).shrink2(vec2(2.0, 1.0)),
            radius,
            t.shadow_color(if t.dark { 90 } else { 40 }),
        );
    }
    let fill = if selected {
        t.accent_alpha(if t.dark { 54 } else { 40 })
    } else if hovered {
        t.card_hover
    } else {
        t.card
    };
    painter.rect_filled(rect, radius, fill);
    let stroke = if selected {
        Stroke::new(design::tokens::STROKE_ACCENT, t.accent)
    } else if hovered {
        Stroke::new(design::tokens::STROKE_HAIRLINE, t.accent_alpha(150))
    } else {
        Stroke::new(design::tokens::STROKE_HAIRLINE, t.border)
    };
    painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    painter.hline(
        (rect.left() + 10.0)..=(rect.right() - 10.0),
        rect.top() + 1.5,
        Stroke::new(1.0, t.highlight),
    );
    let preview = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 8.0 + 27.0),
        vec2(62.0, 54.0),
    );
    painter.rect_filled(
        preview,
        CornerRadius::same(design::tokens::RADIUS_SM),
        if t.dark {
            Color32::from_rgba_unmultiplied(4, 11, 16, 150)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 160)
        },
    );
    painter.rect_stroke(
        preview,
        CornerRadius::same(design::tokens::RADIUS_SM),
        Stroke::new(design::tokens::STROKE_HAIRLINE, t.border),
        StrokeKind::Inside,
    );
    match asset_card_thumbnail(state, ui.ctx(), &file.path, rect, clip, decode_budget) {
        Some(texture) => {
            let inner = preview.shrink(3.0);
            let size = texture.size_vec2();
            let scale = (inner.width() / size.x.max(1.0))
                .min(inner.height() / size.y.max(1.0))
                .min(1.0);
            let fitted = Rect::from_center_size(inner.center(), size * scale);
            painter.image(
                texture.id(),
                fitted,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            design::paint_svg_icon_at(
                ui,
                Rect::from_center_size(preview.center(), vec2(28.0, 28.0)),
                asset_icon(&file.name),
                asset_kind_color(&t, file.kind),
            );
        }
    }
    // File-type badge on the preview's bottom-right corner.
    let extension = asset_extension_label(&file.name);
    let badge_font = design::fira_bold(9.0);
    let text_width = measured_text_width(ui, &extension, badge_font.clone());
    let badge = Rect::from_min_size(
        pos2(preview.right() - text_width - 11.0, preview.bottom() - 16.0),
        vec2(text_width + 8.0, 12.5),
    );
    painter.rect_filled(
        badge,
        CornerRadius::same(design::tokens::RADIUS_XS),
        Color32::from_rgba_unmultiplied(8, 20, 28, 220),
    );
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        &extension,
        badge_font,
        Color32::from_rgb(206, 230, 240),
    );
    // Elided file name under the preview.
    let name_galley = truncated_galley(
        ui,
        &file.name,
        FontId::proportional(design::FONT_SMALL),
        t.text,
        width - 10.0,
    );
    painter.galley(
        pos2(
            rect.center().x - name_galley.size().x * 0.5,
            rect.top() + 69.0,
        ),
        name_galley,
        t.text,
    );
    let tooltip = format!(
        "res://{}\n{} · {}\nDouble-click to open · drag to move between panels",
        file.path,
        asset_kind_label(file.kind),
        format_file_size(file.size)
    );
    asset_card_interactions(
        ui,
        &response,
        &file.path,
        true,
        ordered_files,
        actions,
        &tooltip,
    );
}

/// Stable widget id of one asset card or list row. Hit-testing and the
/// in-process event tests address the exact painted card through this id
/// instead of guessing pixel positions.
pub(crate) fn asset_card_id(path: &str) -> Id {
    Id::unique(("asset_card", path))
}

/// Reserves one asset card's slot and registers its interaction.
///
/// Cards must sense drags as well as clicks: `Response::dnd_set_drag_payload`
/// only publishes a payload when the widget's drag starts, and a click-only
/// widget never reports `drag_started()`. With `Sense::click()` the payload
/// was never set, so dragging an asset onto the viewport silently did nothing.
fn asset_card_slot(ui: &mut Ui, size: egui::Vec2, path: &str) -> (Rect, egui::Response) {
    let (_, rect) = ui.allocate_space(size);
    let response = ui.interact(rect, asset_card_id(path), Sense::click_and_drag());
    (rect, response)
}

/// Shared pointer semantics of grid cards and list rows: selection with
/// standard modifiers, double-click open/enter, drag payload (the
/// project-relative path) and the context menu.
#[allow(clippy::too_many_arguments)]
fn asset_card_interactions(
    ui: &mut Ui,
    response: &egui::Response,
    path: &str,
    is_file: bool,
    ordered_files: &[String],
    actions: &mut Vec<AssetAction>,
    tooltip: &str,
) {
    let response = response.clone().on_hover_text(tooltip);
    response.dnd_set_drag_payload(path.to_owned());
    if response.clicked() {
        if is_file {
            let modifiers = ui.input(|input| input.modifiers);
            actions.push(AssetAction::Select {
                path: path.to_owned(),
                modifiers,
                ordered: ordered_files.to_vec(),
            });
        } else {
            actions.push(AssetAction::ClearSelection);
        }
    }
    if response.double_clicked() {
        if is_file {
            actions.push(AssetAction::Open(path.to_owned()));
        } else {
            actions.push(AssetAction::Navigate(path.to_owned()));
        }
    }
    response.context_menu(|ui| {
        let name = path.rsplit('/').next().unwrap_or(path);
        if is_file {
            if ui.button("Open").clicked() {
                actions.push(AssetAction::Open(path.to_owned()));
                ui.close();
            }
            if ui.button("Locate in file manager").clicked() {
                actions.push(AssetAction::Locate {
                    path: path.to_owned(),
                    file: true,
                });
                ui.close();
            }
            ui.separator();
            if ui.button("Copy res:// path").clicked() {
                ui.ctx().copy_text(format!("res://{path}"));
                ui.close();
            }
            if ui.button("Copy file name").clicked() {
                ui.ctx().copy_text(name.to_owned());
                ui.close();
            }
            let parent = path
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_owned())
                .unwrap_or_default();
            if ui.button("Show in folder").clicked() {
                actions.push(AssetAction::Navigate(parent));
                ui.close();
            }
        } else {
            if ui.button("Open folder").clicked() {
                actions.push(AssetAction::Navigate(path.to_owned()));
                ui.close();
            }
            if ui.button("Locate in file manager").clicked() {
                actions.push(AssetAction::Locate {
                    path: path.to_owned(),
                    file: false,
                });
                ui.close();
            }
            ui.separator();
            if ui.button("Copy res:// path").clicked() {
                ui.ctx().copy_text(format!("res://{path}"));
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Refresh").clicked() {
            actions.push(AssetAction::Rescan);
            ui.close();
        }
    });
}

/// Column geometry of the compact asset list.
struct AssetListColumns {
    name_width: f32,
    kind_x: Option<f32>,
    size_right: Option<f32>,
    modified_right: Option<f32>,
}

impl AssetListColumns {
    fn for_width(available: f32) -> Self {
        let mut right = available - 10.0;
        let modified_right = if available >= 600.0 {
            let x = right;
            right -= 84.0;
            Some(x)
        } else {
            None
        };
        let size_right = if available >= 430.0 {
            let x = right;
            right -= 72.0;
            Some(x)
        } else {
            None
        };
        let kind_x = if available >= 330.0 {
            let x = right - 92.0;
            right -= 92.0;
            Some(x)
        } else {
            None
        };
        Self {
            name_width: (right - 28.0 - 8.0).max(48.0),
            kind_x,
            size_right,
            modified_right,
        }
    }
}

/// Compact list presentation: one row per entry with columns that drop out
/// as the dock narrows.
fn asset_list_view(
    ui: &mut Ui,
    state: &mut EditorState,
    view: &AssetView,
    actions: &mut Vec<AssetAction>,
) {
    let t = design::tokens::of(ui.visuals().dark_mode);
    let available = ui.available_width().max(160.0);
    egui::ScrollArea::vertical()
        .id_salt("asset-list-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_width(available);
            ui.spacing_mut().item_spacing.y = 1.0;
            let columns = AssetListColumns::for_width(available);
            let header_font = FontId::proportional(design::FONT_CAPTION);
            let (header, _) = ui.allocate_exact_size(vec2(available, 18.0), Sense::hover());
            let hp = ui.painter_at(header);
            hp.text(
                pos2(header.left() + 28.0, header.center().y),
                Align2::LEFT_CENTER,
                "Name",
                header_font.clone(),
                t.text_faint,
            );
            if let Some(x) = columns.kind_x {
                hp.text(
                    pos2(x, header.center().y),
                    Align2::LEFT_CENTER,
                    "Type",
                    header_font.clone(),
                    t.text_faint,
                );
            }
            if let Some(x) = columns.size_right {
                hp.text(
                    pos2(x, header.center().y),
                    Align2::RIGHT_CENTER,
                    "Size",
                    header_font.clone(),
                    t.text_faint,
                );
            }
            if let Some(x) = columns.modified_right {
                hp.text(
                    pos2(x, header.center().y),
                    Align2::RIGHT_CENTER,
                    "Modified",
                    header_font.clone(),
                    t.text_faint,
                );
            }
            let small = FontId::proportional(design::FONT_SMALL);
            for entry in &view.entries {
                let entry_path = match entry {
                    AssetEntry::Folder { path, .. } => path.as_str(),
                    AssetEntry::File(file) => file.path.as_str(),
                };
                let (rect, response) = asset_card_slot(
                    ui,
                    vec2(available, design::tokens::ASSET_LIST_ROW_HEIGHT),
                    entry_path,
                );
                let hovered = response.hovered();
                let painter = ui.painter_at(rect);
                let row_radius = CornerRadius::same(design::tokens::RADIUS_XS);
                match entry {
                    AssetEntry::Folder { path, name, items } => {
                        if hovered {
                            painter.rect_filled(rect, row_radius, t.card_hover);
                        }
                        design::paint_svg_icon_at(
                            ui,
                            Rect::from_center_size(
                                pos2(rect.left() + 16.0, rect.center().y),
                                vec2(14.0, 14.0),
                            ),
                            if hovered { "folder-open" } else { "folder" },
                            t.accent_text,
                        );
                        let galley =
                            truncated_galley(ui, name, small.clone(), t.text, columns.name_width);
                        painter.galley(
                            pos2(rect.left() + 28.0, rect.center().y - galley.size().y * 0.5),
                            galley,
                            t.text,
                        );
                        if let Some(x) = columns.kind_x {
                            painter.text(
                                pos2(x, rect.center().y),
                                Align2::LEFT_CENTER,
                                format!("Folder · {items} items"),
                                small.clone(),
                                t.text_faint,
                            );
                        }
                        let tooltip = format!("res://{path}\n{items} items · double-click to open");
                        asset_card_interactions(ui, &response, path, false, &[], actions, &tooltip);
                    }
                    AssetEntry::File(file) => {
                        let selected = state.asset_is_selected(&file.path);
                        if selected {
                            painter.rect_filled(
                                rect,
                                row_radius,
                                t.accent_alpha(if t.dark { 52 } else { 36 }),
                            );
                            painter.rect_stroke(
                                rect,
                                row_radius,
                                Stroke::new(design::tokens::STROKE_HAIRLINE, t.accent_alpha(160)),
                                StrokeKind::Inside,
                            );
                        } else if hovered {
                            painter.rect_filled(rect, row_radius, t.card_hover);
                        }
                        design::paint_svg_icon_at(
                            ui,
                            Rect::from_center_size(
                                pos2(rect.left() + 16.0, rect.center().y),
                                vec2(14.0, 14.0),
                            ),
                            asset_icon(&file.name),
                            asset_kind_color(&t, file.kind),
                        );
                        let galley = truncated_galley(
                            ui,
                            &file.name,
                            small.clone(),
                            t.text,
                            columns.name_width,
                        );
                        painter.galley(
                            pos2(rect.left() + 28.0, rect.center().y - galley.size().y * 0.5),
                            galley,
                            t.text,
                        );
                        if let Some(x) = columns.kind_x {
                            let extension = asset_extension_label(&file.name);
                            painter.text(
                                pos2(x, rect.center().y),
                                Align2::LEFT_CENTER,
                                format!("{} · {extension}", asset_kind_label(file.kind)),
                                small.clone(),
                                t.text_muted,
                            );
                        }
                        if let Some(x) = columns.size_right {
                            painter.text(
                                pos2(x, rect.center().y),
                                Align2::RIGHT_CENTER,
                                format_file_size(file.size),
                                small.clone(),
                                t.text_muted,
                            );
                        }
                        if let Some(x) = columns.modified_right {
                            painter.text(
                                pos2(x, rect.center().y),
                                Align2::RIGHT_CENTER,
                                format_modified_date(file.modified_time),
                                small.clone(),
                                t.text_muted,
                            );
                        }
                        let tooltip = format!(
                            "res://{}\n{} · {} · modified {}",
                            file.path,
                            asset_kind_label(file.kind),
                            format_file_size(file.size),
                            format_modified_date(file.modified_time)
                        );
                        asset_card_interactions(
                            ui,
                            &response,
                            &file.path,
                            true,
                            &view.ordered_files,
                            actions,
                            &tooltip,
                        );
                    }
                }
            }
            let rest = ui.available_size_before_wrap();
            let (_, background) = ui.allocate_exact_size(
                vec2(rest.x.max(1.0), rest.y.clamp(24.0, 400.0)),
                Sense::click(),
            );
            if background.clicked() {
                actions.push(AssetAction::ClearSelection);
            }
        });
}

/// A small glass chip of the sidebar (favourite folder shortcut).
fn asset_chip(ui: &mut Ui, label: &str, selected: bool, tooltip: &str) -> bool {
    let t = design::tokens::of(ui.visuals().dark_mode);
    let text = if selected {
        RichText::new(label)
            .font(design::fira_bold(design::FONT_CAPTION))
            .color(t.text)
    } else {
        RichText::new(label)
            .font(FontId::proportional(design::FONT_CAPTION))
            .color(t.text_muted)
    };
    ui.add(
        Button::new(text)
            .fill(if selected { t.accent_alpha(52) } else { t.card })
            .stroke(Stroke::new(
                design::tokens::STROKE_HAIRLINE,
                if selected {
                    t.accent_alpha(150)
                } else {
                    t.border
                },
            ))
            .corner_radius(CornerRadius::same(design::tokens::RADIUS_PILL))
            .min_size(vec2(0.0, 20.0)),
    )
    .on_hover_text(tooltip)
    .clicked()
}

/// Folder sidebar: favourite chips that exist in the project, then the
/// folder tree (chevron expands, row navigates).
fn asset_sidebar(
    ui: &mut Ui,
    state: &mut EditorState,
    cache: &vela_assets::FileSystemCache,
    root: &vela_assets::DirectoryCache,
    actions: &mut Vec<AssetAction>,
) {
    let t = design::tokens::of(ui.visuals().dark_mode);
    // One scroll region for favourites + folder tree. A fixed favourites
    // header over a minimum-height tree ScrollArea exceeded the body height
    // in the 1280x720 dock, pushed the footer and panel frame past the bottom
    // of the screen and shrank the visible dock.
    egui::ScrollArea::vertical()
        .id_salt("asset-tree-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new("FAVORITES")
                    .font(design::fira_bold(design::FONT_CAPTION))
                    .color(t.text_faint),
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (label, path) in ASSET_FAVORITES {
                    if !path.is_empty() && find_asset_directory(cache, path).is_none() {
                        continue;
                    }
                    let selected = state.asset_grid_dir == path;
                    let tooltip = if path.is_empty() {
                        "res:// (project root)"
                    } else {
                        path
                    };
                    if asset_chip(ui, label, selected, tooltip) {
                        actions.push(AssetAction::Navigate(path.to_owned()));
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new("FOLDERS")
                    .font(design::fira_bold(design::FONT_CAPTION))
                    .color(t.text_faint),
            );
            ui.add_space(2.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            let root_selected = state.asset_grid_dir.is_empty();
            if asset_tree_row(ui, "res://", 0, root_selected, true, false) {
                actions.push(AssetAction::Navigate(String::new()));
            }
            draw_asset_tree(ui, state, root, 1, actions);
        });
}

/// One row of the folder tree: optional chevron (returns `None` when the row
/// has no sub-folders), folder glyph + elided name, selected / hover glass.
fn asset_tree_row_impl(
    ui: &mut Ui,
    name: &str,
    depth: usize,
    selected: bool,
    has_children: bool,
    expanded: bool,
) -> (bool, bool) {
    let t = design::tokens::of(ui.visuals().dark_mode);
    let mut toggle = false;
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(depth as f32 * 11.0);
        let (chevron_rect, chevron) = ui.allocate_exact_size(vec2(12.0, 22.0), Sense::click());
        if has_children {
            design::paint_svg_icon_at(
                ui,
                Rect::from_center_size(chevron_rect.center(), vec2(10.0, 10.0)),
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                t.text_muted,
            );
            toggle = chevron.clicked();
        }
        let row_width = ui.available_width().max(40.0);
        let (rect, response) = ui.allocate_exact_size(vec2(row_width, 22.0), Sense::click());
        let hovered = response.hovered();
        let painter = ui.painter_at(rect);
        if selected {
            painter.rect_filled(
                rect,
                CornerRadius::same(design::tokens::RADIUS_SM),
                t.accent_alpha(if t.dark { 52 } else { 38 }),
            );
        } else if hovered {
            painter.rect_filled(
                rect,
                CornerRadius::same(design::tokens::RADIUS_SM),
                t.card_hover,
            );
        }
        design::paint_svg_icon_at(
            ui,
            Rect::from_center_size(pos2(rect.left() + 11.0, rect.center().y), vec2(13.0, 13.0)),
            if selected { "folder-open" } else { "folder" },
            if selected {
                t.accent_text
            } else {
                t.text_muted
            },
        );
        let color = if selected { t.text } else { t.text_muted };
        let galley = truncated_galley(
            ui,
            name,
            FontId::proportional(design::FONT_SMALL),
            color,
            (rect.width() - 26.0).max(16.0),
        );
        painter.galley(
            pos2(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
        clicked = response.clicked();
    });
    (toggle, clicked)
}

/// Root row of the folder tree (no chevron).
fn asset_tree_row(
    ui: &mut Ui,
    name: &str,
    depth: usize,
    selected: bool,
    has_children: bool,
    expanded: bool,
) -> bool {
    asset_tree_row_impl(ui, name, depth, selected, has_children, expanded).1
}

/// The folder tree of the sidebar: directories only; the chevron expands
/// (mutating `expanded_asset_dirs`), a click navigates, a double-click
/// toggles.
fn draw_asset_tree(
    ui: &mut Ui,
    state: &mut EditorState,
    directory: &vela_assets::DirectoryCache,
    depth: usize,
    actions: &mut Vec<AssetAction>,
) {
    let mut directories = directory.dirs.values().collect::<Vec<_>>();
    directories.sort_by(|a, b| a.path.cmp(&b.path));
    for child in directories {
        let path = child.path.clone();
        let expanded = state.expanded_asset_dirs.contains(&path);
        let selected = state.asset_grid_dir == path;
        let has_children = !child.dirs.is_empty();
        let name = path.rsplit('/').next().unwrap_or(path.as_str()).to_owned();
        let (toggle, clicked) =
            asset_tree_row_impl(ui, &name, depth, selected, has_children, expanded);
        if toggle {
            state.toggle_asset_dir(&path);
        } else if clicked {
            actions.push(AssetAction::Navigate(path.clone()));
        }
        if expanded && has_children {
            draw_asset_tree(ui, state, child, depth + 1, actions);
        }
    }
}

/// Footer bar of the browser: the Import path field + button on the left,
/// and the selection summary + Open action on the right. All existing import
/// behaviour (typed path + ImportAsset command) is preserved.
fn asset_footer(
    ui: &mut Ui,
    state: &mut EditorState,
    view: &AssetView,
    actions: &mut Vec<AssetAction>,
) {
    let t = design::tokens::of(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new("Import").small().color(t.text_muted));
        // Leave room for the label, the Import button, the selection summary
        // and the Open button; the path field takes what remains.
        let field_width = (ui.available_width() - 300.0).clamp(96.0, 340.0);
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.asset_import_path)
                .hint_text("Path to a file to import into the project…")
                .desired_width(field_width),
        );
        let submitted = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        let can_import = state.project.is_some() && !state.asset_import_path.trim().is_empty();
        if ui
            .add_enabled(can_import, Button::new("Import"))
            .on_hover_text("Import the file at this path into the project's assets folder")
            .clicked()
            || (submitted && can_import)
        {
            actions.push(AssetAction::Import);
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let selected = state.selected_asset.clone();
            if selected.is_some()
                && ui
                    .button("Open")
                    .on_hover_text("Open the selected asset (double-click)")
                    .clicked()
                && let Some(path) = selected.clone()
            {
                actions.push(AssetAction::Open(path));
            }
            let selected_count = state.asset_selection.len();
            if selected_count > 1 {
                ui.label(
                    RichText::new(format!("{selected_count} selected"))
                        .small()
                        .color(t.accent_text),
                );
            } else if let Some(path) = selected {
                let name = path.rsplit('/').next().unwrap_or(path.as_str()).to_owned();
                ui.add(
                    egui::Label::new(RichText::new(name).small().color(t.text_muted)).truncate(),
                )
                .on_hover_text(path);
            } else if view.scoped_files > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} of {} files in view",
                        view.scoped_files, view.total_files
                    ))
                    .small()
                    .color(t.text_faint),
                );
            } else {
                ui.label(
                    RichText::new(format!("{} files in project", view.total_files))
                        .small()
                        .color(t.text_faint),
                );
            }
        });
    });
}

/// The folder tree of the legacy Files dock is gone; the remaining helpers
/// below are the search collector, the kind glyph table and the console.
fn collect_matching_files(
    directory: &vela_assets::DirectoryCache,
    query: &str,
    kind_filter: AssetKindFilter,
    out: &mut Vec<AssetFileEntry>,
) {
    for file in directory.files.values() {
        if kind_filter.matches(file.kind) && file.path.to_ascii_lowercase().contains(query) {
            out.push(asset_file_entry(file));
        }
    }
    for child in directory.dirs.values() {
        collect_matching_files(child, query, kind_filter, out);
    }
}

/// The §4.2 glyph for an asset row (ART_DIRECTION D9: images, audio,
/// scripts and scenes each get their own glyph instead of one shape for
/// everything).
fn asset_icon(name: &str) -> &'static str {
    let extension = Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "gltf" | "glb" | "obj" | "fbx" => "entity-cube",
        "png" | "jpg" | "jpeg" | "webp" | "ktx2" | "bmp" | "tga" => "render-snapshot",
        "wav" | "ogg" | "mp3" | "flac" => "entity-audio",
        "lua" | "gd" | "rs" => "entity-script",
        "velascene" | "tscn" => "prefab-box",
        _ => "entity-empty",
    }
}

fn console(ui: &mut Ui, state: &mut EditorState) {
    let (infos, warnings, errors) = state.logs.iter().fold((0, 0, 0), |mut counts, entry| {
        match entry.level {
            LogLevel::Info => counts.0 += 1,
            LogLevel::Warning => counts.1 += 1,
            LogLevel::Error => counts.2 += 1,
        }
        counts
    });
    let query = state.console_search.to_ascii_lowercase();
    ui.horizontal(|ui| {
        ui.toggle_value(&mut state.console_show_info, format!("Info {infos}"));
        ui.toggle_value(
            &mut state.console_show_warning,
            format!("Warning {warnings}"),
        );
        ui.toggle_value(&mut state.console_show_error, format!("Error {errors}"));
        let remaining = ui.available_width() - 120.0;
        ui.add(
            egui::TextEdit::singleline(&mut state.console_search)
                .hint_text("Search output...")
                .desired_width(remaining.max(80.0)),
        );
        if ui
            .button("Copy")
            .on_hover_text("Copy the visible output to the clipboard")
            .clicked()
        {
            let text: String = state
                .logs
                .iter()
                .filter(|entry| match entry.level {
                    LogLevel::Info => state.console_show_info,
                    LogLevel::Warning => state.console_show_warning,
                    LogLevel::Error => state.console_show_error,
                })
                .filter(|entry| {
                    query.is_empty() || entry.message.to_ascii_lowercase().contains(&query)
                })
                .map(|entry| {
                    format!(
                        "{} {:?} {}\n",
                        log_time(entry.timestamp),
                        entry.level,
                        entry.message
                    )
                })
                .collect();
            ui.ctx().copy_text(text);
        }
        if ui
            .button("Clear")
            .on_hover_text("Clear the Output dock")
            .clicked()
        {
            state.clear_console();
        }
    });
    design::separator(ui);
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .show(ui, |ui| {
            let mut visible = 0;
            for entry in &state.logs {
                let enabled = match entry.level {
                    LogLevel::Info => state.console_show_info,
                    LogLevel::Warning => state.console_show_warning,
                    LogLevel::Error => state.console_show_error,
                };
                if !enabled
                    || (!query.is_empty() && !entry.message.to_ascii_lowercase().contains(&query))
                {
                    continue;
                }
                visible += 1;
                let color = match entry.level {
                    LogLevel::Info => ui.visuals().text_color(),
                    LogLevel::Warning => WARNING,
                    LogLevel::Error => ERROR,
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(log_time(entry.timestamp)).weak().small());
                    ui.label(
                        RichText::new(format!("{:?}", entry.level))
                            .small()
                            .color(color),
                    );
                    ui.label(RichText::new(entry.message.clone()).color(color));
                    if entry.count > 1 {
                        ui.label(RichText::new(format!("x{}", entry.count)).weak().small());
                    }
                });
            }
            if visible == 0 {
                design::empty_state(
                    ui,
                    "No matching messages",
                    "Adjust the type filters or search term.",
                );
            }
        });
}

fn yes_no(value: bool) -> &'static str {
    if value { "supported" } else { "unavailable" }
}

/// The debugger dock: the problems of the open script, the errors it raised when it
/// was run, and the errors of the editor itself.
fn debugger_panel(ui: &mut Ui, state: &mut EditorState) {
    let script_errors = state.script_runtime_errors.len();
    let script_problems = state.script_diagnostics.len();
    let console_errors = state
        .logs
        .iter()
        .filter(|entry| matches!(entry.level, LogLevel::Error))
        .count();

    ui.horizontal(|ui| {
        ui.label(RichText::new("Script").strong());
        ui.label(
            RichText::new(format!("{script_errors} runtime error(s)"))
                .color(if script_errors == 0 { SUCCESS } else { ERROR })
                .small(),
        );
        ui.label(
            RichText::new(format!("{script_problems} problem(s)"))
                .color(if script_problems == 0 {
                    SUCCESS
                } else {
                    WARNING
                })
                .small(),
        );
        ui.label(
            RichText::new(format!("{console_errors} editor error(s)"))
                .color(if console_errors == 0 { SUCCESS } else { ERROR })
                .small(),
        );
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("Run script")
                .on_hover_text("Run the open script in a sandbox and report its errors")
                .clicked()
            {
                state.run_script();
            }
            if ui
                .button("Check script")
                .on_hover_text("Compile the open script and report the problems")
                .clicked()
            {
                state.check_script();
            }
        });
    });
    design::separator(ui);

    let mut open_script = false;
    egui::ScrollArea::vertical().show(ui, |ui| {
        if state.script_runtime_errors.is_empty()
            && state.script_diagnostics.is_empty()
            && console_errors == 0
        {
            design::empty_state(
                ui,
                "No errors",
                "Run the script or trigger an error to see it here.",
            );
            return;
        }

        if !state.script_runtime_errors.is_empty() {
            design::category_header(ui, "Runtime errors");
            for diagnostic in &state.script_runtime_errors {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("line {}", diagnostic.line))
                            .color(ERROR)
                            .strong(),
                    );
                    ui.label(diagnostic.message.clone());
                    if ui.small_button("Open script").clicked() {
                        open_script = true;
                    }
                });
                // The offending source line, so the panel reads like a
                // debugger entry instead of a bare message.
                if let Some(source) =
                    crate::state::source_line(&state.script_source, diagnostic.line)
                {
                    ui.label(
                        RichText::new(format!("    {source}"))
                            .monospace()
                            .weak()
                            .small(),
                    );
                }
            }
            ui.add_space(design::SPACING_SM);
        }

        if !state.script_diagnostics.is_empty() {
            design::category_header(ui, "Problems");
            for diagnostic in &state.script_diagnostics {
                ui.horizontal(|ui| {
                    let color = match diagnostic.severity {
                        vela_scripting::DiagnosticSeverity::Error => ERROR,
                        vela_scripting::DiagnosticSeverity::Warning => WARNING,
                    };
                    ui.label(
                        RichText::new(format!("line {}", diagnostic.line))
                            .color(color)
                            .strong(),
                    );
                    ui.label(diagnostic.message.clone());
                    if ui.small_button("Open script").clicked() {
                        open_script = true;
                    }
                });
                if let Some(source) =
                    crate::state::source_line(&state.script_source, diagnostic.line)
                {
                    ui.label(
                        RichText::new(format!("    {source}"))
                            .monospace()
                            .weak()
                            .small(),
                    );
                }
            }
            ui.add_space(design::SPACING_SM);
        }

        let errors: Vec<&LogEntry> = state
            .logs
            .iter()
            .filter(|entry| matches!(entry.level, LogLevel::Error))
            .collect();
        if !errors.is_empty() {
            design::category_header(ui, "Editor errors");
            for entry in errors {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(log_time(entry.timestamp)).weak().small());
                    ui.label(RichText::new(entry.message.clone()).color(ERROR));
                });
            }
        }
    });

    if open_script {
        commands::execute(
            CommandRequest::new(CommandId::SelectScriptTab),
            state,
            ui.ctx(),
        );
    }
}

/// Formats a Unix timestamp as UTC `HH:MM:SS` for the Output dock.
fn log_time(timestamp: f64) -> String {
    let seconds = (timestamp as u64) % 86_400;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

fn profiler(ui: &mut Ui, state: &EditorState) {
    let stats = state.performance;
    let history: Vec<f32> = state
        .frame_history
        .iter()
        .map(|frame| frame.frame_time_milliseconds)
        .filter(|value| *value > 0.0)
        .collect();
    if history.len() > 1 {
        let max = history.iter().copied().fold(0.0_f32, f32::max).max(1.0);
        let available = ui.available_width();
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(available.min(640.0), 54.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, ui.visuals().code_bg_color);
        let points: Vec<Pos2> = history
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let x = rect.left() + index as f32 / (history.len() - 1) as f32 * rect.width();
                let y = rect.bottom() - (value / max * rect.height()).clamp(0.0, rect.height());
                Pos2::new(x, y)
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(1.5, ACCENT)));
        ui.label(
            RichText::new(format!(
                "frame time history: {:.2} ms avg · {:.2} ms peak · {} samples",
                history.iter().sum::<f32>() / history.len() as f32,
                max,
                history.len()
            ))
            .weak()
            .small(),
        );
    }
    egui::Grid::new("profiler-grid")
        .num_columns(2)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            ui.strong("Frame rate");
            ui.label(format!("{:.1} FPS", stats.frames_per_second));
            ui.end_row();
            ui.strong("Frame time");
            ui.label(format!("{:.2} ms", stats.frame_time_milliseconds));
            ui.end_row();
            ui.strong("UI CPU time");
            ui.label(format!("{:.2} ms", stats.ui_time_milliseconds));
            ui.end_row();
            ui.strong("3D render CPU time");
            ui.label(format!("{:.2} ms", stats.render_time_milliseconds));
            ui.end_row();
            ui.strong("Overlay CPU time");
            ui.label(format!("{:.2} ms", stats.overlay_time_milliseconds));
            ui.end_row();
            ui.strong("Draw calls");
            ui.label(stats.draw_calls.to_string());
            ui.end_row();
            ui.strong("Shadow draw calls");
            ui.label(stats.shadow_draw_calls.to_string());
            ui.end_row();
            ui.strong("Triangles");
            ui.label(stats.triangles.to_string());
            ui.end_row();
            ui.strong("Instances");
            ui.label(stats.instances.to_string());
            ui.end_row();
            ui.strong("Graphics adapter");
            ui.label(state.graphics.adapter.clone());
            ui.end_row();
        });
}

/// The animation timeline: clips, a scrubber and the keyframes of every track.
fn animation_timeline(ui: &mut Ui, state: &mut EditorState) {
    let Some(component) = state.animation_snapshot() else {
        if state.selected.is_none() {
            design::empty_state(
                ui,
                "No node selected",
                "Select a node in the scene tree to animate it.",
            );
            return;
        }
        design::empty_state(
            ui,
            "This node has no animation",
            "Add an Animation component to animate it.",
        );
        if ui.button("Add Animation component").clicked() {
            state.add_component(ComponentKind::Animation);
        }
        return;
    };

    let clip = component
        .active_clip()
        .expect("the animation has an active clip");
    let duration = clip.duration.max(0.001);

    ui.horizontal(|ui| {
        let names: Vec<String> = component
            .clips
            .iter()
            .map(|clip| clip.name.clone())
            .collect();
        let mut selected = state.animation_clip.min(names.len().saturating_sub(1));
        egui::ComboBox::from_id_salt("animation-clip")
            .selected_text(names.get(selected).cloned().unwrap_or_default())
            .show_ui(ui, |ui| {
                for (index, name) in names.iter().enumerate() {
                    ui.selectable_value(&mut selected, index, name.clone());
                }
            });
        if selected != state.animation_clip {
            state.select_animation_clip(selected);
        }
        if design::svg_icon_button(ui, "plus", "Add a clip", false, true) {
            state.add_animation_clip();
        }
        if design::svg_icon_button(ui, "delete", "Remove the clip", false, true) {
            state.remove_animation_clip();
        }
        let play = if state.animation_playing {
            "Pause"
        } else {
            "Play"
        };
        if ui.button(play).clicked() {
            state.set_animation_playing(!state.animation_playing);
        }
        ui.label(
            RichText::new(format!(
                "{:.2} s / {:.2} s",
                component.time.min(duration),
                duration
            ))
            .weak(),
        );
    });

    design::separator(ui);
    timeline_ruler(ui, state, &component, duration);

    design::separator(ui);
    let mut remove_requested = None;
    for (index, track) in clip.tracks.iter().enumerate() {
        let selected = state.animation_track == index;
        ui.horizontal(|ui| {
            if ui
                .selectable_label(selected, track.property.as_str())
                .clicked()
            {
                state.select_animation_track(index);
            }
            let mut interpolation = track
                .keyframes
                .first()
                .map(|keyframe| keyframe.interpolation)
                .unwrap_or_default();
            egui::ComboBox::from_id_salt(("animation-interpolation", index))
                .selected_text(interpolation.as_str())
                .show_ui(ui, |ui| {
                    for option in [
                        Interpolation::Step,
                        Interpolation::Linear,
                        Interpolation::Smooth,
                    ] {
                        ui.selectable_value(&mut interpolation, option, option.as_str());
                    }
                });
            if interpolation
                != track
                    .keyframes
                    .first()
                    .map(|keyframe| keyframe.interpolation)
                    .unwrap_or_default()
            {
                state.set_animation_interpolation(index, interpolation);
            }
            ui.label(
                RichText::new(format!("{} keys", track.keyframes.len()))
                    .weak()
                    .small(),
            );
        });
        for (keyframe_index, keyframe) in track.keyframes.iter().enumerate() {
            ui.horizontal(|ui| {
                let label = format!("{:.2} s", keyframe.time);
                if ui
                    .selectable_label(
                        selected && state.animation_keyframe == keyframe_index,
                        label,
                    )
                    .clicked()
                {
                    state.select_animation_keyframe(keyframe_index);
                    state.set_animation_time(keyframe.time);
                }
                if selected && state.animation_keyframe == keyframe_index {
                    ui.label(
                        RichText::new(format!(
                            "[{:.2}, {:.2}, {:.2}]",
                            keyframe.value[0], keyframe.value[1], keyframe.value[2]
                        ))
                        .weak()
                        .small(),
                    );
                    if ui.button("Delete").clicked() {
                        remove_requested = Some((index, keyframe_index));
                    }
                }
            });
        }
    }

    if let Some((track, keyframe)) = remove_requested {
        state.select_animation_track(track);
        state.select_animation_keyframe(keyframe);
        state.remove_animation_keyframe();
    }

    design::separator(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Add key at the playhead:").weak());
        for property in [
            AnimationProperty::Position,
            AnimationProperty::Rotation,
            AnimationProperty::Scale,
        ] {
            if ui.button(property.as_str()).clicked() {
                state.add_animation_keyframe(property);
            }
        }
    });
}

/// Draws the scrubber and the keyframe markers.
fn timeline_ruler(
    ui: &mut Ui,
    state: &mut EditorState,
    component: &vela_scene::AnimationComponent,
    duration: f32,
) {
    let height = 44.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width().max(80.0), height),
        Sense::click_and_drag(),
    );
    let painter = ui.painter();
    let background = ui.visuals().extreme_bg_color;
    painter.rect_filled(rect, 3.0, background);
    painter.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
        egui::StrokeKind::Middle,
    );

    let time_to_x = |time: f32| rect.left() + (time / duration).clamp(0.0, 1.0) * rect.width();

    // The seconds.
    let mut tick = 0.0;
    while tick <= duration {
        let x = time_to_x(tick);
        painter.line_segment(
            [
                Pos2::new(x, rect.bottom() - 8.0),
                Pos2::new(x, rect.bottom()),
            ],
            Stroke::new(1.0, ui.visuals().weak_text_color()),
        );
        painter.text(
            Pos2::new(x + 2.0, rect.top() + 2.0),
            egui::Align2::LEFT_TOP,
            format!("{tick:.1}"),
            egui::FontId::proportional(9.0),
            ui.visuals().weak_text_color(),
        );
        tick += if duration > 4.0 { 1.0 } else { 0.5 };
    }

    // One row of markers per track.
    let clip = component
        .active_clip()
        .expect("the animation has an active clip");
    let rows = clip.tracks.len().max(1);
    let row_height = (rect.height() - 16.0) / rows as f32;
    for (track_index, track) in clip.tracks.iter().enumerate() {
        let y = rect.top() + 14.0 + row_height * track_index as f32 + row_height * 0.5;
        for keyframe in &track.keyframes {
            let x = time_to_x(keyframe.time);
            let color = if track_index == state.animation_track {
                ACCENT
            } else {
                ui.visuals().text_color()
            };
            painter.circle_filled(Pos2::new(x, y), 3.5, color);
        }
    }

    // The playhead.
    let playhead_x = time_to_x(component.time);
    painter.line_segment(
        [
            Pos2::new(playhead_x, rect.top()),
            Pos2::new(playhead_x, rect.bottom()),
        ],
        Stroke::new(1.5, ACCENT),
    );

    if (response.dragged() || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let factor = ((pointer.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        state.set_animation_time(factor * duration);
    }
}

/// The script editor: a source view, the diagnostics and the project scripts.
fn script_editor(ui: &mut Ui, state: &mut EditorState) {
    ui.horizontal(|ui| {
        let path = state
            .script_path
            .clone()
            .unwrap_or_else(|| "no script open".to_owned());
        ui.label(RichText::new(path).strong());
        if state.script_has_changes() {
            ui.label(RichText::new("modified").weak().small());
        }
        if ui
            .button("Check")
            .on_hover_text("Compile and report problems")
            .clicked()
        {
            state.check_script();
        }
        if ui.button("Save").clicked() {
            state.save_script();
        }
    });

    ui.horizontal(|ui| {
        let mut scripts: Vec<String> = state
            .assets
            .as_ref()
            .map(|assets| {
                assets
                    .files()
                    .iter()
                    .filter(|file| file.path.ends_with(".lua"))
                    .map(|file| file.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        scripts.sort();
        if scripts.is_empty() {
            ui.label(RichText::new("no .lua files in the project").weak());
        } else {
            let mut selected = state.script_path.clone();
            egui::ComboBox::from_id_salt("script-file")
                .selected_text(
                    selected
                        .clone()
                        .unwrap_or_else(|| "open a script...".to_owned()),
                )
                .show_ui(ui, |ui| {
                    for script in scripts {
                        ui.selectable_value(&mut selected, Some(script.clone()), script);
                    }
                });
            state.script_path = selected;
            if ui.button("Open").clicked()
                && let Some(path) = state.script_path.clone()
            {
                state.open_script(&path);
            }
        }
    });

    design::separator(ui);

    let height = (ui.available_height() - 90.0).max(80.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut source = state.script_source.clone();
            let edit = egui::TextEdit::multiline(&mut source)
                .font(egui::TextStyle::Monospace)
                .desired_width(ui.available_width())
                .desired_rows((height / 16.0).floor() as usize)
                .hint_text("function on_start()\n    print(\"hello\")\nend");
            if ui.add(edit).changed() {
                state.script_source = source;
            }
        });

    design::separator(ui);
    if state.script_diagnostics.is_empty() {
        ui.label(RichText::new("No problems found.").weak());
    } else {
        for diagnostic in &state.script_diagnostics {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("line {}", diagnostic.line))
                        .color(ERROR)
                        .strong(),
                );
                ui.label(diagnostic.message.clone());
            });
        }
    }
}

fn play_mode_viewport(root: &mut Ui, state: &mut EditorState) {
    egui::CentralPanel::no_frame().show(root, |ui| {
        // The tab strip sits at the top of the viewport, like the reference.
        viewport_toolbar(ui, state);
        state.viewport_rect = ui.available_rect_before_wrap();
    });

    let controls = egui::Area::new(egui::Id::unique("play-mode-controls"))
        // Below the collapsed play-mode app bar (UI_SPEC §3 item 7).
        .fixed_pos(egui::pos2(12.0, state.viewport_rect.top() + 12.0))
        .order(egui::Order::Middle)
        .show(root, |ui| {
            Frame::new()
                .fill(ui.visuals().window_fill)
                .stroke(ui.visuals().window_stroke())
                .corner_radius(6.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(match state.play_mode {
                                PlayMode::Playing => "Playing",
                                PlayMode::Paused => "Paused",
                                PlayMode::Editing => "Editing",
                            })
                            .strong(),
                        );
                        let (play_label, play_command) = match state.play_mode {
                            PlayMode::Playing => ("Pause", CommandId::PlayPause),
                            PlayMode::Paused => ("Resume", CommandId::PlayResume),
                            PlayMode::Editing => ("Play", CommandId::PlayStart),
                        };
                        if ui.button(play_label).clicked() {
                            commands::execute(CommandRequest::new(play_command), state, ui.ctx());
                        }
                        if ui.button("Stop").clicked() {
                            commands::execute(
                                CommandRequest::new(CommandId::PlayStop),
                                state,
                                ui.ctx(),
                            );
                        }
                    });
                });
        });
    // The play controls must stay clickable while the mouse is captured, so the
    // capture logic knows where they are and never grabs the mouse over them.
    state.play_controls_rect = Some(controls.response.rect);
    if state.play_mode == PlayMode::Playing {
        let hint = egui::Area::new(egui::Id::unique("play-mode-hint"))
            .fixed_pos(egui::pos2(12.0, state.viewport_rect.top() + 56.0))
            .order(egui::Order::Middle)
            .show(root, |ui| {
                Frame::new()
                    .fill(ui.visuals().window_fill)
                    .stroke(ui.visuals().window_stroke())
                    .corner_radius(6.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "WASD to move · mouse to look · Space to jump · Shift to run · Esc to release the mouse",
                            )
                            .small()
                            .weak(),
                        );
                    });
            });
        state.play_controls_rect = Some(
            state
                .play_controls_rect
                .unwrap_or(hint.response.rect)
                .union(hint.response.rect),
        );
    }
}

fn viewport_panel(root: &mut Ui, state: &mut EditorState) {
    egui::CentralPanel::no_frame().show(root, |ui| {
        // The tab strip sits at the top of the viewport, like the reference.
        viewport_toolbar(ui, state);
        let rect = ui.available_rect_before_wrap();
        state.viewport_rect = rect;

        // Hover-only drop target: consumes asset paths dragged out of the
        // asset browser without interfering with viewport picking or orbiting.
        let drop_zone = ui.interact(
            rect,
            ui.scope_id().with("viewport_asset_drop"),
            egui::Sense::hover(),
        );
        if let Some(path) = drop_zone.dnd_release_payload::<String>()
            && let Err(message) = state.drop_asset_onto_viewport(&path)
        {
            state.log(LogLevel::Warning, message);
        }

        let context = ui.ctx().clone();
        let camera = state.editor_camera();
        let aspect = rect.width() / rect.height().max(1.0);
        let pointer = context.input(|input| input.pointer.latest_pos());
        let pointer_in_viewport = pointer.is_some_and(|position| rect.contains(position));
        // A press only belongs to the viewport when the pointer is both
        // inside its rectangle and not covered by a floating window
        // (Settings, palette, welcome...). Without the layer check a click
        // on a panel or window could begin a viewport press and pick or
        // clear the selection on release.
        let pointer_on_viewport = pointer.is_some_and(|position| {
            rect.contains(position) && context.layer_id_at(position) == Some(ui.layer_id())
        });
        let now = context.input(|input| input.raw.time);
        let frame_dt = now
            .and_then(|now| state.last_input_time.map(|last| (now - last) as f32))
            .unwrap_or(1.0 / 60.0)
            .clamp(0.0, 0.1);
        if let Some(now) = now {
            state.last_input_time = Some(now);
        }
        if state.viewport_press_active()
            || state.gizmo_drag.is_some()
            || state.viewport_navigation_active()
            || (!context.egui_wants_pointer_input() && pointer_in_viewport)
        {
            let (
                delta,
                zoom,
                primary_pressed,
                primary_released,
                primary_down,
                right_down,
                right_pressed,
                right_released,
                middle_down,
                middle_pressed,
                middle_released,
            ) = context.input(|input| {
                (
                    input.pointer.delta(),
                    input.smooth_scroll_delta().y,
                    input.pointer.button_pressed(PointerButton::Primary),
                    input.pointer.button_released(PointerButton::Primary),
                    input.pointer.button_down(PointerButton::Primary),
                    input.pointer.secondary_down(),
                    input.pointer.button_pressed(PointerButton::Secondary),
                    input.pointer.button_released(PointerButton::Secondary),
                    input.pointer.button_down(PointerButton::Middle),
                    input.pointer.button_pressed(PointerButton::Middle),
                    input.pointer.button_released(PointerButton::Middle),
                )
            });
            let pointer = pointer
                .or_else(|| state.viewport_pointer())
                .unwrap_or_default();

            // Right/middle presses inside the viewport claim the mouse for camera navigation so
            // a drag that leaves the viewport keeps working instead of snapping back.
            if (right_pressed || middle_pressed) && pointer_in_viewport {
                state.begin_viewport_navigation();
            }
            if (right_released || middle_released) && !right_down && !middle_down {
                state.end_viewport_navigation();
            }

            // Sculpt strokes: plain drag raises, Shift lowers, Alt smooths.
            // The amount is in local sheet metres per frame while held.
            let sculpt_stroke = |ui: &Ui| {
                let modifiers = ui.input(|input| input.modifiers);
                if modifiers.alt {
                    (0.0, true)
                } else if modifiers.shift {
                    (-0.0025, false)
                } else {
                    (0.0025, false)
                }
            };
            if primary_pressed && pointer_on_viewport && state.gizmo_drag.is_none() {
                state.begin_viewport_press(pointer);
                let (amount, smooth) = sculpt_stroke(ui);
                let sculpting = state.transform_tool == TransformTool::Sculpt
                    && state.sculpt_begin(pointer, rect, amount, smooth);
                if !sculpting
                    && let Some(axis) = gizmo_handle_near(state, &camera, rect, aspect, pointer)
                {
                    state.checkpoint();
                    state.gizmo_axis = Some(axis);
                    state.gizmo_drag = Some(GizmoDrag {
                        tool: state.transform_tool,
                        axis,
                        start_transform: state.selected_transform_snapshot().unwrap_or(
                            TransformSnapshot {
                                translation: [0.0; 3],
                                rotation_degrees: [0.0; 3],
                                scale: [1.0; 3],
                            },
                        ),
                        start_transforms: state.selection_transform_snapshots(),
                        start_pointer: pointer,
                    });
                }
            }
            if primary_down || primary_released {
                state.update_viewport_pointer(pointer);
            }
            if primary_released {
                let gizmo_was_active = state.gizmo_drag.is_some() || state.sculpt_active();
                state.sculpt_end();
                let press = state.finish_viewport_press();
                state.gizmo_axis = None;
                state.gizmo_drag = None;
                if let Some(press_origin) = viewport_selection_target(press, gizmo_was_active) {
                    let (additive, extend) = ui.input(|input| {
                        (
                            input.modifiers.ctrl || input.modifiers.command,
                            input.modifiers.shift,
                        )
                    });
                    state.pick_entity_with_modifiers(press_origin, rect, additive, extend);
                }
            }

            let (sculpt_amount, sculpt_smooth) = sculpt_stroke(ui);
            if let Some(drag) = state.gizmo_drag.clone() {
                if let Some(origin) = state.gizmo_origin() {
                    let center = world_to_screen(origin, &camera, rect, aspect);
                    if drag.tool == TransformTool::Rotate {
                        if let Some(center) = center {
                            let start_angle = pointer_angle(drag.start_pointer, center);
                            let angle = pointer_angle(pointer, center);
                            state.apply_gizmo_drag(drag, 0.0, angle_delta(start_angle, angle));
                        }
                    } else if let (Some(start), Some(end)) = (
                        center,
                        world_to_screen(origin + drag.axis.vector(), &camera, rect, aspect),
                    ) {
                        let screen_axis = end - start;
                        let pixels_per_unit = screen_axis.length();
                        if pixels_per_unit > 0.0 {
                            let direction = screen_axis / pixels_per_unit;
                            let world_delta =
                                (pointer - drag.start_pointer).dot(direction) / pixels_per_unit;
                            state.apply_gizmo_drag(drag, world_delta, 0.0);
                        }
                    }
                }
            } else if state.transform_tool == TransformTool::Sculpt
                && state.sculpt_drag_to(pointer, rect, sculpt_amount, sculpt_smooth)
            {
                // Stroke in progress: the camera stays put while the brush works.
            } else {
                // Godot-style navigation: right-drag orbits, middle-drag pans, wheel zooms in.
                if right_down {
                    state.camera.orbit(delta.x * 0.008, delta.y * 0.008, 0.0);
                }
                if middle_down {
                    let mut target = state.camera_target;
                    state.camera.pan(&mut target, delta.x, delta.y);
                    state.camera_target = target;
                }
                if zoom.abs() > 0.001 {
                    state.camera.zoom(zoom);
                }
            }
        }

        // Godot-style fly keys: hovering the viewport is enough, no mouse button required.
        // They stay out of the way while a text field owns the keyboard or a gizmo is dragging.
        if pointer_in_viewport && state.gizmo_drag.is_none() && !context.egui_wants_keyboard_input()
        {
            let (forward, right, up, fast) = context.input(|input| {
                (
                    (input.key_down(Key::W) as i32 - input.key_down(Key::S) as i32) as f32,
                    (input.key_down(Key::D) as i32 - input.key_down(Key::A) as i32) as f32,
                    (input.key_down(Key::E) as i32 - input.key_down(Key::Q) as i32) as f32,
                    input.modifiers.shift,
                )
            });
            if forward != 0.0 || right != 0.0 || up != 0.0 {
                let mut target = state.camera_target;
                state
                    .camera
                    .fly(&mut target, forward, right, up, frame_dt, fast);
                state.camera_target = target;
            }
        }

        if let Some(origin) = state.gizmo_origin() {
            let size = 0.6 + (camera.position - camera.target).length() * 0.04;
            let center = world_to_screen(origin, &camera, rect, aspect);
            let colors = [
                (GizmoAxis::X, Color32::from_rgb(232, 86, 96)),
                (GizmoAxis::Y, Color32::from_rgb(104, 214, 112)),
                (GizmoAxis::Z, Color32::from_rgb(86, 150, 240)),
            ];
            if state.transform_tool == TransformTool::Rotate {
                if let Some(center) = center {
                    let screen_unit =
                        world_to_screen(origin + Vec3::Y * size, &camera, rect, aspect)
                            .map(|point| point.distance(center))
                            .unwrap_or(60.0);
                    for (index, (axis, color)) in colors.into_iter().enumerate() {
                        let active = state.gizmo_axis == Some(axis);
                        ui.painter().circle_stroke(
                            center,
                            ring_radius(screen_unit, index),
                            Stroke::new(if active { 4.0 } else { 2.5 }, color),
                        );
                    }
                    ui.painter().circle_filled(center, 3.0, Color32::WHITE);
                }
            } else {
                for (axis, color) in colors {
                    let target = origin + axis.vector() * size;
                    if let (Some(start), Some(end)) =
                        (center, world_to_screen(target, &camera, rect, aspect))
                    {
                        let active = state.gizmo_axis == Some(axis);
                        ui.painter().line_segment(
                            [start, end],
                            Stroke::new(if active { 4.0 } else { 2.5 }, color),
                        );
                        if state.transform_tool == TransformTool::Scale {
                            ui.painter().rect_filled(
                                Rect::from_center_size(end, vec2(9.0, 9.0)),
                                0.0,
                                color,
                            );
                        } else {
                            ui.painter()
                                .circle_filled(end, if active { 6.0 } else { 4.0 }, color);
                        }
                    }
                }
            }
        }

        // The corner orientation widget: the world axes as the camera sees
        // them (the reference's viewport compass).
        orientation_widget(ui, &camera, rect);
    });
}

/// The small axis compass in the viewport's top-right corner: the three
/// world axes projected through the camera's view, labelled and coloured.
fn orientation_widget(ui: &Ui, camera: &Camera, rect: Rect) {
    let center = egui::pos2(rect.right() - 52.0, rect.top() + 60.0);
    let forward = (camera.target - camera.position).normalize_or_zero();
    if forward == Vec3::ZERO {
        return;
    }
    let right = forward.cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(forward).normalize_or_zero();
    let painter = ui.painter_at(rect);
    painter.circle_filled(
        center,
        25.0,
        Color32::from_rgba_unmultiplied(10, 14, 20, 140),
    );
    painter.circle_stroke(
        center,
        25.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 210, 228, 70)),
    );
    let radius = 17.0;
    let mut axes = [
        (Vec3::X, Color32::from_rgb(232, 86, 96), "X"),
        (Vec3::Y, Color32::from_rgb(104, 214, 112), "Y"),
        (Vec3::Z, Color32::from_rgb(86, 150, 240), "Z"),
    ];
    // The axes pointing away from the camera first, so the near ones
    // overlap them.
    axes.sort_by(|a, b| a.0.dot(forward).total_cmp(&b.0.dot(forward)));
    for (axis, color, label) in axes {
        let screen = egui::vec2(axis.dot(right), -axis.dot(up));
        if screen.length() < 1e-3 {
            // Pointing straight at the camera: a dot.
            painter.circle_filled(center, 4.0, color);
            continue;
        }
        // Foreshortened by how much of the axis the view holds.
        let end = center + screen.normalized() * radius * (0.5 + 0.5 * screen.length());
        painter.line_segment([center, end], Stroke::new(2.0, color));
        painter.circle_filled(end, 6.5, color);
        painter.text(
            end,
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(9.0),
            Color32::from_rgb(12, 16, 22),
        );
    }
}

/// The viewport's tab strip: display modes, gizmo tools and actions.
fn viewport_toolbar(ui: &mut Ui, state: &mut EditorState) {
    // Two compact glass chips instead of one wide strip: view-mode toggles
    // on the left; gizmo tools, selection and Focus on the right. The single
    // strip overflowed a 1280x720 viewport and clipped the selection name.
    let chip_fill = design::chip_fill();
    let chip_stroke = Stroke::new(
        design::HAIRLINE_PT,
        Color32::from_rgba_unmultiplied(140, 210, 235, 50),
    );
    let chip_radius = CornerRadius::same(design::tokens::RADIUS_MD);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        egui::Frame::new()
            .fill(chip_fill)
            .stroke(chip_stroke)
            .corner_radius(chip_radius)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding = vec2(6.0, 2.0);
                ui.style_mut().text_styles.insert(
                    egui::TextStyle::Button,
                    FontId::proportional(design::FONT_SMALL),
                );
                ui.label(
                    RichText::new("Perspective")
                        .font(design::fira_bold(design::FONT_SMALL))
                        .color(Color32::from_rgb(210, 232, 242)),
                );
                ui.add_space(3.0);
                if design::tab_button(ui, "Lit", state.viewport_lit) {
                    state.viewport_lit = !state.viewport_lit;
                }
                if design::tab_button(ui, "Shadows", state.viewport_shadows) {
                    state.viewport_shadows = !state.viewport_shadows;
                }
                if design::tab_button(ui, "GI", state.viewport_gi) {
                    state.viewport_gi = !state.viewport_gi;
                }
                if design::tab_button(ui, "Snap", state.transform_snap) {
                    state.transform_snap = !state.transform_snap;
                }
                if design::tab_button(ui, "Grid", state.viewport_grid) {
                    state.viewport_grid = !state.viewport_grid;
                }
            });
        // Right chip: right-to-left, so Focus is rightmost, then the
        // selection name, then the gizmo tools in Move/Rotate/Scale order.
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            egui::Frame::new()
                .fill(chip_fill)
                .stroke(chip_stroke)
                .corner_radius(chip_radius)
                .inner_margin(egui::Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.spacing_mut().button_padding = vec2(6.0, 2.0);
                    ui.style_mut().text_styles.insert(
                        egui::TextStyle::Button,
                        FontId::proportional(design::FONT_SMALL),
                    );
                    if design::toolbar_button(
                        ui,
                        "Focus",
                        false,
                        commands::is_enabled(CommandId::FocusSelected, state),
                        "Frame the selection in the viewport",
                    ) {
                        commands::execute(
                            CommandRequest::new(CommandId::FocusSelected),
                            state,
                            ui.ctx(),
                        );
                    }
                    if ui.available_width() > 96.0 {
                        ui.add_space(4.0);
                        if let Some(id) = state.selected {
                            let name = state
                                .scene
                                .entities
                                .get(&id)
                                .map(|entity| entity.name.as_str())
                                .unwrap_or("Missing entity");
                            ui.add(
                                egui::Label::new(
                                    RichText::new(name)
                                        .font(design::fira_bold(design::FONT_SMALL))
                                        .color(Color32::from_rgb(226, 240, 247)),
                                )
                                .truncate(),
                            )
                            .on_hover_text(name);
                        } else {
                            ui.label(
                                RichText::new("Nothing selected")
                                    .small()
                                    .color(Color32::from_rgb(150, 176, 190)),
                            );
                        }
                        ui.separator();
                    }
                    for (icon, tool, command, tooltip) in [
                        (
                            "tool-scale",
                            TransformTool::Scale,
                            CommandId::TransformScale,
                            "Scale tool (R)",
                        ),
                        (
                            "tool-rotate",
                            TransformTool::Rotate,
                            CommandId::TransformRotate,
                            "Rotate tool (E)",
                        ),
                        (
                            "tool-move",
                            TransformTool::Translate,
                            CommandId::TransformMove,
                            "Move tool (W)",
                        ),
                    ] {
                        if design::svg_icon_button(
                            ui,
                            icon,
                            tooltip,
                            state.transform_tool == tool,
                            commands::is_enabled(command, state),
                        ) {
                            commands::execute(CommandRequest::new(command), state, ui.ctx());
                        }
                    }
                });
        });
    });
}

fn world_to_screen(point: Vec3, camera: &Camera, rect: Rect, aspect: f32) -> Option<Pos2> {
    let clip = camera.view_projection(aspect) * point.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.xyz() / clip.w;
    Some(Pos2::new(
        rect.min.x + (ndc.x + 1.0) * 0.5 * rect.width(),
        rect.min.y + (1.0 - ndc.y) * 0.5 * rect.height(),
    ))
}

fn gizmo_handle_near(
    state: &EditorState,
    camera: &Camera,
    rect: Rect,
    aspect: f32,
    pointer: Pos2,
) -> Option<GizmoAxis> {
    let origin = state.gizmo_origin()?;
    let size = 0.6 + (camera.position - camera.target).length() * 0.04;
    let center = world_to_screen(origin, camera, rect, aspect)?;
    let mut nearest = None;
    for (index, axis) in [GizmoAxis::X, GizmoAxis::Y, GizmoAxis::Z]
        .into_iter()
        .enumerate()
    {
        let distance = if state.transform_tool == TransformTool::Rotate {
            let screen_unit = world_to_screen(origin + Vec3::Y * size, camera, rect, aspect)
                .map(|point| point.distance(center))
                .unwrap_or(60.0);
            (pointer.distance(center) - ring_radius(screen_unit, index)).abs()
        } else {
            let end = world_to_screen(origin + axis.vector() * size, camera, rect, aspect)?;
            distance_to_segment(pointer, center, end)
        };
        if distance <= 8.0 && nearest.is_none_or(|(current, _)| distance < current) {
            nearest = Some((distance, axis));
        }
    }
    nearest.map(|(_, axis)| axis)
}

fn ring_radius(screen_unit: f32, index: usize) -> f32 {
    screen_unit * 0.45 + index as f32 * 12.0
}

fn pointer_angle(pointer: Pos2, center: Pos2) -> f32 {
    (pointer.y - center.y).atan2(pointer.x - center.x)
}

fn angle_delta(start: f32, current: f32) -> f32 {
    let full = std::f32::consts::TAU;
    let mut delta = (current - start) % full;
    if delta > std::f32::consts::PI {
        delta -= full;
    }
    if delta < -std::f32::consts::PI {
        delta += full;
    }
    delta
}

fn distance_to_segment(point: Pos2, start: Pos2, end: Pos2) -> f32 {
    let segment = end - start;
    let length_squared = segment.length_sq();
    if length_squared <= 0.0 {
        return point.distance(start);
    }
    let t = ((point - start).dot(segment) / length_squared).clamp(0.0, 1.0);
    point.distance(start + segment * t)
}

fn viewport_selection_target(press: Option<(Pos2, bool)>, gizmo_was_active: bool) -> Option<Pos2> {
    if gizmo_was_active {
        return None;
    }
    press.and_then(|(origin, dragging)| (!dragging).then_some(origin))
}

/// AI/MCP status for the app-bar indicator dot (UI_SPEC §3 item 6),
/// resolved only from applied server configs and live session statuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum McpIndicator {
    /// At least one server is connected.
    Connected,
    /// A session is in error and none is connected.
    Error,
    /// At least one trusted+enabled server exists, but none is connected.
    ConfiguredNotConnected,
    /// No server can connect (none configured, or none trusted+enabled).
    None,
}

impl McpIndicator {
    fn tooltip(self) -> &'static str {
        match self {
            McpIndicator::Connected => "AI servers connected — open AI & Automation Settings",
            McpIndicator::Error => "AI server error — open AI & Automation Settings",
            McpIndicator::ConfiguredNotConnected => {
                "AI server configured — not connected. Open AI & Automation Settings"
            }
            McpIndicator::None => "No AI server connected — open AI & Automation Settings",
        }
    }
}

fn mcp_indicator(
    servers: &[McpServerConfig],
    statuses: &HashMap<String, McpStatus>,
) -> McpIndicator {
    let mut configured = false;
    let mut error = false;
    for server in servers {
        match statuses.get(&server.id) {
            Some(McpStatus::Connected) => return McpIndicator::Connected,
            Some(McpStatus::Error) => error = true,
            _ => {}
        }
        if server.enabled && server.trusted {
            configured = true;
        }
    }
    if error {
        McpIndicator::Error
    } else if configured {
        McpIndicator::ConfiguredNotConnected
    } else {
        McpIndicator::None
    }
}

/// Display label for a graphics quality preset (the capitalised forms the
/// Settings combo uses; `GraphicsPreset::as_str` stays the serde form).
fn preset_label(preset: GraphicsPreset) -> &'static str {
    match preset {
        GraphicsPreset::Legacy => "Legacy",
        GraphicsPreset::Low => "Low",
        GraphicsPreset::Balanced => "Balanced",
        GraphicsPreset::Medium => "Medium",
        GraphicsPreset::High => "High",
        GraphicsPreset::Ultra => "Ultra",
        GraphicsPreset::Cinematic => "Cinematic",
        GraphicsPreset::Custom => "Custom",
    }
}

/// `{preset} · {backend}` for the status bar (UI_SPEC §3.1), from the open
/// project's render preset and the live graphics backend. Either part is
/// omitted when its source is absent; `None` when both are.
fn quality_profile_label(
    preset: Option<GraphicsPreset>,
    backend: &str,
    is_software: bool,
) -> Option<String> {
    let backend = if backend.is_empty() {
        None
    } else if is_software {
        Some(format!("{backend} (software)"))
    } else {
        Some(backend.to_owned())
    };
    match (preset, backend) {
        (Some(preset), Some(backend)) => Some(format!("{} · {}", preset_label(preset), backend)),
        (Some(preset), None) => Some(preset_label(preset).to_owned()),
        (None, Some(backend)) => Some(backend),
        (None, None) => None,
    }
}

/// FPS pill colour (UI_SPEC §3.1 thresholds, unchanged from the former
/// inline logic: ≥55 SUCCESS, ≥30 WARNING, else ERROR).
fn fps_status_color(fps: f32) -> Color32 {
    if fps >= 55.0 {
        SUCCESS
    } else if fps >= 30.0 {
        WARNING
    } else {
        ERROR
    }
}

fn status_bar(root: &mut Ui, state: &mut EditorState) {
    let t = design::tokens::of(root.visuals().dark_mode);
    egui::Panel::bottom("status_bar")
        .exact_size(design::tokens::STATUS_BAR_HEIGHT)
        .frame(
            egui::Frame::new()
                .fill(t.chrome_bottom)
                .inner_margin(egui::Margin::symmetric(12, 2)),
        )
        .show(root, |ui| {
            ui.horizontal(|ui| {
                // Left segment (UI_SPEC §3.1): mode pill → tool → selection
                // → dirty pill. The project name is not repeated here; the
                // app bar owns it (D1). A lost graphics device overrides
                // the whole left segment.
                if state.device_lost {
                    // The device is gone: there is nothing to draw any more. The
                    // editor says so instead of pretending that everything is fine.
                    let reason = state
                        .device_lost_reason
                        .clone()
                        .unwrap_or_else(|| "the graphics device was lost".to_owned());
                    ui.label(
                        RichText::new("graphics device lost")
                            .color(design::ERROR)
                            .strong()
                            .small(),
                    )
                    .on_hover_text(reason);
                } else {
                    design::status_pill(
                        ui,
                        match state.play_mode {
                            PlayMode::Editing => "Editing",
                            PlayMode::Playing => "Playing",
                            PlayMode::Paused => "Paused",
                        },
                        ACCENT,
                    );
                    ui.label(RichText::new(state.transform_tool.as_str()).small());
                    if state.selected_count() > 1 {
                        ui.label(
                            RichText::new(format!("{} nodes selected", state.selected_count()))
                                .color(ACCENT)
                                .small(),
                        );
                    } else if let Some(id) = state.selected {
                        let name = state
                            .scene
                            .entities
                            .get(&id)
                            .map(|entity| entity.name.as_str())
                            .unwrap_or("Missing entity");
                        ui.add(
                            egui::Label::new(RichText::new(name).color(ACCENT).small()).truncate(),
                        );
                    } else {
                        ui.label(RichText::new("Nothing selected").weak().small());
                    }
                    if state.dirty {
                        design::status_pill(ui, "modified", WARNING);
                    }
                }
                // Centre: the render-queue indicator (UI_SPEC §3.1/§9).
                // Shown only while a CPU proof actually runs, with the
                // worker's real row-band progress and a working Cancel.
                // Memory is likewise omitted: `PerformanceStats` has no
                // memory source yet (§3.1).
                if let Some((job_id, progress)) =
                    state.running_render_job().map(|job| (job.id, job.progress))
                {
                    ui.label(
                        RichText::new(format!("Rendering proof… {:.0}%", progress * 100.0))
                            .weak()
                            .small(),
                    );
                    ui.add(egui::ProgressBar::new(progress).desired_width(90.0));
                    if ui.small_button("Cancel").clicked() {
                        state.cancel_render_job(job_id);
                    }
                    ui.ctx().request_repaint();
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let fps = state.performance.frames_per_second;
                    design::status_pill(ui, &format!("{fps:.0} FPS"), fps_status_color(fps));
                    let preset = state
                        .project
                        .as_ref()
                        .map(|project| project.manifest().render.preset);
                    if let Some(label) = quality_profile_label(
                        preset,
                        &state.graphics.backend,
                        state.graphics.is_software,
                    ) {
                        design::separator(ui);
                        let response = ui
                            .add(egui::Label::new(RichText::new(label).weak().small()).truncate());
                        if !state.graphics.adapter.is_empty() {
                            response.on_hover_text(&state.graphics.adapter);
                        }
                    }
                });
            });
        });
}

/// Persistence key for the Settings window's saved geometry (UI_SPEC §1.3:
/// `windowGeometry.editorSettings`).
const SETTINGS_GEOMETRY_KEY: &str = "editorSettings";
/// Title-bar strip, in points, that must stay on-screen after clamping a
/// restored window rectangle (UI_SPEC §1.3 clamp rule).
const TITLE_BAR_VISIBLE_PT: f32 = 48.0;

/// Clamps a floating-window rectangle for restore/recording (UI_SPEC
/// §1.2 rule 4 and §1.3): size into `[min, 92%×86% of screen]` (the max
/// wins where the screen is smaller than the minimum, so the window still
/// fits), position keeps at least `TITLE_BAR_VISIBLE_PT` of the title bar
/// on-screen. A non-finite or empty screen rect (headless test input)
/// keeps the requested size (floored at the minimum) and a zero position.
fn clamp_window_geometry(
    pos: Pos2,
    size: egui::Vec2,
    screen: Rect,
    min_size: egui::Vec2,
) -> (Pos2, egui::Vec2) {
    let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
    if !screen.is_finite() || screen.width() <= 0.0 || screen.height() <= 0.0 {
        return (
            Pos2::ZERO,
            egui::Vec2::new(
                finite(size.x, min_size.x).max(min_size.x),
                finite(size.y, min_size.y).max(min_size.y),
            ),
        );
    }
    let max_size = egui::Vec2::new(
        screen.width() * design::DIALOG_MAX_WIDTH_FRACTION,
        screen.height() * design::DIALOG_MAX_HEIGHT_FRACTION,
    );
    let effective_min = egui::Vec2::new(min_size.x.min(max_size.x), min_size.y.min(max_size.y));
    let size = egui::Vec2::new(
        finite(size.x, effective_min.x).clamp(effective_min.x, max_size.x),
        finite(size.y, effective_min.y).clamp(effective_min.y, max_size.y),
    );
    let clamp_pos = |value: f32, low: f32, high: f32, fallback: f32| {
        if !value.is_finite() || low > high {
            fallback
        } else {
            value.clamp(low, high)
        }
    };
    let x = clamp_pos(
        pos.x,
        screen.min.x - size.x + TITLE_BAR_VISIBLE_PT,
        screen.max.x - TITLE_BAR_VISIBLE_PT,
        screen.min.x,
    );
    let y = clamp_pos(
        pos.y,
        screen.min.y,
        screen.max.y - TITLE_BAR_VISIBLE_PT,
        screen.min.y,
    );
    (Pos2::new(x, y), size)
}

/// Where a floating window opens: its persisted geometry clamped to the
/// current screen, or the default size centred on screen when the window
/// has never been moved (UI_SPEC §1.3).
fn floating_window_placement(
    preferences: &EditorPreferences,
    key: &str,
    default_size: egui::Vec2,
    min_size: egui::Vec2,
    screen: Rect,
) -> (Pos2, egui::Vec2) {
    if let Some(stored) = preferences.window_geometry.get(key) {
        return clamp_window_geometry(
            Pos2::new(stored.pos[0], stored.pos[1]),
            vec2(stored.size[0], stored.size[1]),
            screen,
            min_size,
        );
    }
    centred_window_placement(default_size, min_size, screen)
}

/// Centred default placement for a window with no persisted geometry
/// (first open, and every modal open — modals are never persisted):
/// the clamped default size centred on screen (UI_SPEC §1.3).
fn centred_window_placement(
    default_size: egui::Vec2,
    min_size: egui::Vec2,
    screen: Rect,
) -> (Pos2, egui::Vec2) {
    let (_, size) = clamp_window_geometry(Pos2::ZERO, default_size, screen, min_size);
    let centred = Pos2::new(
        screen.center().x - size.x / 2.0,
        screen.center().y - size.y / 2.0,
    );
    clamp_window_geometry(centred, size, screen, min_size)
}

/// Records a window rectangle, ignoring sub-point jitter from egui frame
/// layout so settled windows do not churn the preferences file. Returns
/// true when the stored rectangle actually changed.
fn store_window_geometry(
    geometry: &mut BTreeMap<String, WindowGeometry>,
    key: &str,
    pos: Pos2,
    size: egui::Vec2,
) -> bool {
    if let Some(existing) = geometry.get(key)
        && (existing.pos[0] - pos.x).abs() < 0.5
        && (existing.pos[1] - pos.y).abs() < 0.5
        && (existing.size[0] - size.x).abs() < 0.5
        && (existing.size[1] - size.y).abs() < 0.5
    {
        return false;
    }
    geometry.insert(
        key.to_owned(),
        WindowGeometry {
            pos: [pos.x, pos.y],
            size: [size.x, size.y],
        },
    );
    true
}

/// One floating editor window (UI_SPEC §1.2): movable by its title bar
/// (never anchored — the command palette is the sole anchored exception),
/// resizable with a minimum size, capped at 92%×86% of the screen, with a
/// title-bar × via `open`. The caller owns `open` and the close semantics:
/// Settings passes a fresh `true` each frame keyed off its draft, so ×,
/// Esc and Cancel all funnel into discarding the draft exactly once.
/// Geometry persistence stays with the caller because close semantics
/// (discard vs keep) differ per window.
fn floating_window<R>(
    context: &Context,
    title: &str,
    open: &mut bool,
    placement: (Pos2, egui::Vec2),
    min_size: egui::Vec2,
    screen: Rect,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<Option<R>>> {
    floating_window_inner(
        context,
        title,
        open,
        FloatingWindowSpec {
            placement,
            min_size,
            screen,
            resizable: true,
            order: egui::Order::Middle,
        },
        add_contents,
    )
}

/// The geometry and behaviour knobs every floating window shares, so
/// the Settings-pilot signature (`floating_window`) and the modal
/// path agree on one window contract: `resizable` (content-sized
/// micro-dialogs such as the generic confirm stay fixed-size,
/// UI_SPEC §1.2 rule 2) and the layer `order` (true modals ride
/// `Order::Foreground`, above their backdrop).
#[derive(Clone, Copy)]
struct FloatingWindowSpec {
    placement: (Pos2, egui::Vec2),
    min_size: egui::Vec2,
    screen: Rect,
    resizable: bool,
    order: egui::Order,
}

fn floating_window_inner<R>(
    context: &Context,
    title: &str,
    open: &mut bool,
    spec: FloatingWindowSpec,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<Option<R>>> {
    let (pos, size) = spec.placement;
    let screen = spec.screen;
    let max_size = if screen.width() > 0.0 && screen.height() > 0.0 {
        vec2(
            screen.width() * design::DIALOG_MAX_WIDTH_FRACTION,
            screen.height() * design::DIALOG_MAX_HEIGHT_FRACTION,
        )
    } else {
        egui::Vec2::INFINITY
    };
    egui::Window::new(title)
        .open(open)
        .order(spec.order)
        .collapsible(false)
        .resizable(spec.resizable)
        .movable(true)
        // Motion tokens: no animation on window open/close in v1.
        .fade_out(false)
        .default_pos(pos)
        .default_size(size)
        .min_size(spec.min_size)
        .max_size(max_size)
        .show(context, add_contents)
}

/// Draws the modal backdrop (UI_SPEC §1.2 rule 7, tokens.json
/// `backdrop`): a full-screen dim on a Foreground area that also
/// registers itself as egui's modal layer, so layers beneath it stop
/// accepting interaction and the backdrop widget itself swallows
/// clicks/drags aimed at the editor. Clicking the backdrop does not
/// dismiss — Cancel, × and Esc are the modal exits. Must be shown
/// before the modal window itself, which rides the same Foreground
/// order and therefore lands on top.
fn modal_backdrop(context: &Context, screen: Rect) {
    if screen.width() <= 0.0 || screen.height() <= 0.0 {
        return;
    }
    let area = egui::Area::new(Id::unique("cubes-modal-backdrop"))
        .kind(egui::UiKind::Modal)
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true);
    let layer = area.layer();
    area.show(context, |ui| {
        let (rect, _response) =
            ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
        ui.painter()
            .rect_filled(rect, 0.0, design::modal_backdrop_color());
    });
    context.memory_mut(|memory| memory.set_modal_layer(layer));
}

/// A true modal window (UI_SPEC §1.2 rule 7): the shared floating
/// window at a centred default placement (never persisted, never
/// anchored — it is movable like every window), over the modal
/// backdrop, on the Foreground layer. The caller owns `open` and maps
/// ×/Esc/Cancel onto its cancel semantics.
/// A modal's size inputs (see `modal_window`).
#[derive(Clone, Copy)]
struct ModalWindowSpec {
    default_size: egui::Vec2,
    min_size: egui::Vec2,
    screen: Rect,
    resizable: bool,
}

fn modal_window<R>(
    context: &Context,
    title: &str,
    open: &mut bool,
    spec: ModalWindowSpec,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<Option<R>>> {
    modal_backdrop(context, spec.screen);
    floating_window_inner(
        context,
        title,
        open,
        FloatingWindowSpec {
            placement: centred_window_placement(spec.default_size, spec.min_size, spec.screen),
            min_size: spec.min_size,
            screen: spec.screen,
            resizable: spec.resizable,
            order: egui::Order::Foreground,
        },
        add_contents,
    )
}

/// Consumes one Esc press for the calling layer, if that layer is the
/// innermost dismissal target (UI_SPEC §1.6): egui's native context
/// menus first, then inline rename, then the command palette, then
/// modals, then Settings, then the simple windows. `higher_open`
/// reports any layer above the caller (the caller supplies its own
/// peer guards); the palette and rename checks are shared by every
/// layer below them. Exactly one layer consumes per press because
/// `consume_key` removes the event for later renderers in the frame.
fn consume_escape(context: &Context, state: &EditorState, higher_open: bool) -> bool {
    if higher_open
        || state.rename_target.is_some()
        || state.command_palette_open
        || egui::Popup::is_any_open(context)
    {
        return false;
    }
    context.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
}

/// Whether any layer above the simple non-modal windows is open:
/// a project modal, a generic confirm, or Settings (UI_SPEC §1.6).
fn window_above_simple_open(state: &EditorState) -> bool {
    state.modal != EditorModal::None
        || state.pending_confirm.is_some()
        || state.settings_draft.is_some()
}

/// Records a non-modal floating window's settled rectangle into the
/// applied preferences (and any open Settings draft, so Apply cannot
/// resurrect a stale map), saving the preferences file once the
/// drag/resize pointer is released — the Settings pilot's pattern,
/// factored out for the simple windows. Modals never record.
fn record_floating_window_geometry<R>(
    context: &Context,
    state: &mut EditorState,
    key: &str,
    response: &Option<egui::InnerResponse<Option<R>>>,
    min_size: egui::Vec2,
    screen: Rect,
) {
    let pointer_down = context.input(|input| input.pointer.any_down());
    let latch_id = Id::unique(("cubes-floating-window-pointer", key));
    let pointer_was_down = pointer_down
        || context
            .data(|data| data.get_temp::<bool>(latch_id))
            .unwrap_or(false);
    context.data_mut(|data| {
        data.insert_temp(latch_id, pointer_down);
    });
    let Some(inner) = response else {
        return;
    };
    let rect = inner.response.rect;
    let (pos, size) = clamp_window_geometry(rect.min, rect.size(), screen, min_size);
    let changed = store_window_geometry(&mut state.preferences.window_geometry, key, pos, size);
    if changed {
        if let Some(draft) = state.settings_draft.as_mut() {
            draft.window_geometry.insert(
                key.to_owned(),
                WindowGeometry {
                    pos: [pos.x, pos.y],
                    size: [size.x, size.y],
                },
            );
        }
        if pointer_was_down && !pointer_down {
            save_window_geometry_preferences(state);
        }
    }
}

/// Whether the Settings draft differs from what is applied, for the
/// "Unsaved changes" indicator and the Apply enable state (UI_SPEC §4).
/// Window geometry is placement, not a setting edit, so it never counts:
/// dragging the window must not light the indicator. Render/input drafts
/// compare against the open project's manifest values when both exist.
fn settings_draft_is_dirty(
    draft: &EditorPreferences,
    applied: &EditorPreferences,
    render_draft: &Option<RenderSettings>,
    project_render: &Option<RenderSettings>,
    input_draft: &Option<InputMap>,
    project_input: &Option<InputMap>,
) -> bool {
    let mut draft_cmp = draft.clone();
    draft_cmp.window_geometry.clear();
    let mut applied_cmp = applied.clone();
    applied_cmp.window_geometry.clear();
    draft_cmp != applied_cmp
        || matches!((render_draft, project_render), (Some(d), Some(p)) if d != p)
        || matches!((input_draft, project_input), (Some(d), Some(p)) if d != p)
}

/// Saves the applied preferences (now carrying fresh window geometry) after
/// a drag/resize settles.
///
/// shortcut: `EditorState::preferences_path` and its dirty flag are private
/// to `state.rs`, which is outside this slice's owned files, so the public
/// `record_*_width` setters cannot schedule this save. The path choice
/// replicates `EditorState::default` exactly, and Apply already persists
/// the same geometry through the draft, so this only covers the
/// move-then-Cancel path. Upgrade path: a `record_window_geometry` setter
/// in `state.rs` on the existing dirty-flag/scheduled-save pattern.
fn save_window_geometry_preferences(state: &mut EditorState) {
    let path =
        EditorPreferences::path().unwrap_or_else(|_| PathBuf::from("editor-preferences.json"));
    if let Err(error) = state.preferences.save_to(&path) {
        state.log(
            LogLevel::Error,
            format!("Editor window position could not be saved: {error:#}"),
        );
    }
}

fn settings_window(context: &Context, state: &mut EditorState) {
    let Some(mut draft) = state.settings_draft.clone() else {
        return;
    };
    let mut render = state.render_draft.clone();
    let mut search = state.settings_search.clone();
    let mut tab = state.settings_tab;
    let mut apply = false;
    let mut cancel = false;
    let mut reset = false;
    let mut reset_layout = false;

    // Esc stack (UI_SPEC §1.6): context menus, inline rename, the
    // command palette (rendered after this window) and any modal
    // confirm consume Escape first, so Settings only takes it when no
    // layer above it is active. Esc = Cancel (discard draft).
    if consume_escape(
        context,
        state,
        state.modal != EditorModal::None || state.pending_confirm.is_some(),
    ) {
        cancel = true;
    }

    let project_render = state
        .project
        .as_ref()
        .map(|project| project.manifest().render.clone());
    let project_input = state
        .project
        .as_ref()
        .map(|project| project.manifest().input_map.clone());
    let dirty = settings_draft_is_dirty(
        &draft,
        &state.preferences,
        &render,
        &project_render,
        &state.input_map_draft,
        &project_input,
    );

    let screen = context.viewport_rect();
    let min_size = vec2(design::SETTINGS_MIN_SIZE[0], design::SETTINGS_MIN_SIZE[1]);
    let placement = floating_window_placement(
        &state.preferences,
        SETTINGS_GEOMETRY_KEY,
        vec2(
            design::SETTINGS_DEFAULT_SIZE[0],
            design::SETTINGS_DEFAULT_SIZE[1],
        ),
        min_size,
        screen,
    );
    let mut window_open = true;
    // Two-step Reset confirmation (UI_SPEC §4 footer), kept in egui temp
    // data so it survives frames without an EditorState field.
    let reset_armed_id = Id::unique("settings-reset-armed");
    let mut reset_armed = context
        .data(|data| data.get_temp::<bool>(reset_armed_id))
        .unwrap_or(false);
    // Latch set while the pointer is down over a drag/resize, so geometry
    // is saved once on release and never from pointer-less frames.
    let pointer_was_down_id = Id::unique("settings-window-pointer-was-down");

    let response = floating_window(
        context,
        "Editor Settings",
        &mut window_open,
        placement,
        min_size,
        screen,
        |ui| {
            // Header (UI_SPEC §4): title left; unsaved indicator + search
            // right. No nested frame.
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Editor settings")
                            .strong()
                            .size(design::FONT_PANEL_TITLE),
                    );
                    ui.label(
                        RichText::new("Personal preferences and project configuration")
                            .weak()
                            .small(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut search)
                            .hint_text("Search settings...")
                            .desired_width(design::SETTINGS_SEARCH_WIDTH),
                    );
                    design::draw_svg_icon(ui, "search", 16.0, ui.visuals().weak_text_color())
                        .on_hover_text("Search settings");
                    if dirty {
                        ui.label(RichText::new("●").color(WARNING).size(design::FONT_CAPTION))
                            .on_hover_text("Discard with Cancel, keep with Apply");
                        ui.label(
                            RichText::new("Unsaved changes")
                                .color(WARNING)
                                .size(design::FONT_CAPTION),
                        );
                    }
                });
            });
            design::separator(ui);
            // The body follows.

            // Body: fixed 200pt flat sidebar, hairline, flat content.
            // The footer is a bottom `Panel`, which reserves exactly its
            // own height. A bottom-up layout was measured (headless egui
            // test) to overshoot the window by 4pt every frame - egui
            // keeps growing the resize area by the leftover spacing - so
            // Settings crept to the screen cap. A panel reserves cleanly.
            egui::Panel::bottom("settings_footer")
                .resizable(false)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    design::separator(ui);
                    ui.horizontal(|ui| {
                    // Reset sits bottom-left, visually separated (UI_SPEC §4):
                    // first click arms, second click resets the draft only.
                    let reset_label = if reset_armed {
                        "Reset? Click again"
                    } else {
                        "Reset preferences"
                    };
                    if ui
                        .button(reset_label)
                        .on_hover_text(
                            "Reset the draft to editor defaults. Nothing is saved until you press Apply.",
                        )
                        .clicked()
                    {
                        if reset_armed {
                            reset = true;
                            reset_armed = false;
                        } else {
                            reset_armed = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if design::primary_button(ui, "Apply", dirty) {
                            apply = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                    });
                });
            // The body takes exactly the rest: the footer panel already
            // reserved its own height, no hand-tuned reserve constant.
            let body_height = ui.available_height();

            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(design::SETTINGS_SIDEBAR_WIDTH, body_height),
                    egui::Layout::top_down(Align::LEFT),
                    |ui| {
                        // Filled nav rows (never underline tabs here), each
                        // led by its SVG icon (§4.2 IDs): Appearance
                        // settings-display, Interface settings-layout,
                        // Project render-quality, Input settings-input,
                        // AI ai-plug (UI_SPEC §4 mapping). The AI status
                        // dot from §4 lands with the MCP settings slice.
                        for (value, label, icon) in [
                            (SettingsTab::Appearance, "Appearance", "settings-display"),
                            (SettingsTab::Interface, "Interface", "settings-layout"),
                            (SettingsTab::Project, "Project", "render-quality"),
                            (SettingsTab::Input, "Input Map", "settings-input"),
                            (SettingsTab::Mcp, "AI & Automation", "ai-plug"),
                        ] {
                            ui.horizontal(|ui| {
                                let color = if tab == value {
                                    ACCENT
                                } else {
                                    ui.visuals().text_color()
                                };
                                design::draw_svg_icon(ui, icon, 16.0, color);
                                if design::nav_row_button(ui, label, tab == value) {
                                    tab = value;
                                }
                            });
                        }
                    },
                );

                let (hairline, _) =
                    ui.allocate_exact_size(vec2(design::HAIRLINE_PT, body_height), Sense::hover());
                ui.painter_at(hairline).vline(
                    hairline.center().x,
                    hairline.y_range(),
                    Stroke::new(
                        design::HAIRLINE_PT,
                        ui.visuals().widgets.noninteractive.bg_stroke.color,
                    ),
                );
                ui.add_space(design::SPACING_MD);
                let content_width = ui.available_width().max(200.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(content_width, body_height),
                    egui::Layout::top_down(Align::LEFT),
                    |ui| match tab {
                        SettingsTab::Appearance => appearance_settings(ui, &mut draft, &search),
                        SettingsTab::Interface => {
                            interface_settings(ui, &mut draft, &search, &mut reset_layout)
                        }
                        SettingsTab::Project => {
                            project_settings(ui, state, &mut draft, &mut render, &search)
                        }
                        SettingsTab::Input => input_settings(ui, state, &search),
                        SettingsTab::Mcp => mcp_settings(ui, state, &mut draft, &search),
                    },
                );
            });
        },
    );

    // Record the settled window rectangle into the applied preferences
    // (and the draft, so Apply persists it too), then save once the
    // drag/resize ends — see `save_window_geometry_preferences`.
    let pointer_down = context.input(|input| input.pointer.any_down());
    let pointer_was_down = pointer_down
        || context
            .data(|data| data.get_temp::<bool>(pointer_was_down_id))
            .unwrap_or(false);
    context.data_mut(|data| {
        data.insert_temp(pointer_was_down_id, pointer_down);
    });
    let mut geometry_changed = false;
    if let Some(inner) = &response {
        let rect = inner.response.rect;
        let (geometry_pos, geometry_size) =
            clamp_window_geometry(rect.min, rect.size(), screen, min_size);
        geometry_changed = store_window_geometry(
            &mut state.preferences.window_geometry,
            SETTINGS_GEOMETRY_KEY,
            geometry_pos,
            geometry_size,
        );
        if geometry_changed {
            draft.window_geometry.insert(
                SETTINGS_GEOMETRY_KEY.to_owned(),
                WindowGeometry {
                    pos: [geometry_pos.x, geometry_pos.y],
                    size: [geometry_size.x, geometry_size.y],
                },
            );
        }
    }
    if geometry_changed && pointer_was_down && !pointer_down {
        save_window_geometry_preferences(state);
    }
    // Persist the two-step Reset arm for the next frame unless this frame
    // ended the window or consumed the reset.
    let reset_armed_next =
        reset_armed && !apply && !cancel && !reset && window_open && response.is_some();
    context.data_mut(|data| {
        data.insert_temp(reset_armed_id, reset_armed_next);
    });

    if reset_layout && !apply && !cancel && !reset {
        // Reset Workspace Layout (UI_SPEC §1.7), Settings → Interface:
        // the SAME command path as the View menu and the palette —
        // `execute(ResetLayout)` arms the confirm modal rendered later
        // in this frame, and confirming it runs
        // `EditorState::reset_workspace_layout`, which re-syncs the
        // stored draft's layout fields (this frame's local draft clone
        // is stored back below, before the confirm can be clicked).
        commands::execute(CommandRequest::new(CommandId::ResetLayout), state, context);
    }

    state.settings_search = search;
    state.settings_tab = tab;
    state.render_draft = render;
    if apply {
        state.settings_draft = Some(draft);
        state.apply_settings();
    } else if cancel || !window_open || response.is_none() {
        state.cancel_settings();
    } else if reset {
        state.reset_settings_draft();
    } else {
        state.settings_draft = Some(draft);
    }
}

fn setting_visible(query: &str, labels: &[&str]) -> bool {
    let query = query.trim().to_ascii_lowercase();
    query.is_empty()
        || labels
            .iter()
            .any(|label| label.to_ascii_lowercase().contains(&query))
}

fn appearance_settings(ui: &mut Ui, draft: &mut vela_core::EditorPreferences, query: &str) {
    let scroll_height = ui.available_height();
    egui::ScrollArea::vertical()
        .max_height(scroll_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if setting_visible(query, &["theme", "dark", "light", "appearance"]) {
                design::section(ui, "appearance-theme", "Theme", |ui| {
                    ui.checkbox(&mut draft.dark_theme, "Dark theme")
                        .on_hover_text(
                            "Choose the editor colour theme. Applied when you press Apply.",
                        );
                    ui.checkbox(&mut draft.reduced_effects, "Reduced effects")
                        .on_hover_text(
                            "Flatter corners and tighter spacing for weaker hardware. \
                             Applied when you press Apply.",
                        );
                    ui.label(
                        RichText::new(
                            "Flatter corners, tighter spacing and no glass gloss, for weaker hardware.",
                        )
                        .weak()
                        .small(),
                    );
                });
            }
            if setting_visible(query, &["ui scale", "interface scale", "zoom"]) {
                design::section(ui, "appearance-scale", "Display", |ui| {
                    design::labelled_field(ui, "UI scale", |ui| {
                        ui.add(
                            egui::Slider::new(&mut draft.ui_scale, 0.5..=3.0)
                                .suffix("x")
                                .show_value(true),
                        )
                    });
                    // Preset chips set the same field as the slider (UI_SPEC §4).
                    ui.horizontal(|ui| {
                        for (label, value) in [
                            ("100%", 1.0_f32),
                            ("125%", 1.25),
                            ("150%", 1.5),
                            ("200%", 2.0),
                        ] {
                            let selected = (draft.ui_scale - value).abs() < 0.001;
                            if ui.selectable_label(selected, label).clicked() {
                                draft.ui_scale = value;
                            }
                        }
                    });
                    ui.label(
                        RichText::new("Project UI scale combines with this setting.")
                            .weak()
                            .small(),
                    );
                });
            }
        });
}

fn interface_settings(
    ui: &mut Ui,
    draft: &mut vela_core::EditorPreferences,
    query: &str,
    reset_layout: &mut bool,
) {
    let scroll_height = ui.available_height();
    egui::ScrollArea::vertical()
        .max_height(scroll_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if setting_visible(query, &["panels", "dock", "visibility"]) {
                design::section(ui, "interface-panels", "Panels", |ui| {
                for (value, label, description) in [
                    (
                        &mut draft.show_hierarchy,
                        "Show hierarchy",
                        "Show or hide the Scene panel.",
                    ),
                    (
                        &mut draft.show_inspector,
                        "Show inspector",
                        "Show or hide the Object/World inspector.",
                    ),
                    (
                        &mut draft.show_bottom_panel,
                        "Show bottom panel",
                        "Show or hide Assets, Console, and Profiler.",
                    ),
                    (
                        &mut draft.show_status_bar,
                        "Show status bar",
                        "Show project, mode, selection, and performance at the bottom of the window.",
                    ),
                ] {
                    if setting_visible(query, &[label, description]) {
                        ui.checkbox(value, label).on_hover_text(description);
                    }
                }
                });
            }
            if setting_visible(query, &["beginner", "mode", "labels", "guidance"]) {
                design::section(ui, "interface-beginner", "Beginner mode", |ui| {
                    // Density consumption (§10.1): the applied pref drives
                    // the labelled tool rail, Beginner-collapsed inspector
                    // sections, the World guide, the empty-state card and
                    // the first-run tour copy — all live in ui.rs/state.rs.
                    ui.checkbox(&mut draft.beginner_mode, "Beginner mode")
                        .on_hover_text(
                            "Labelled tools and guided sections for a first-run friendly layout. \
                             Applied when you press Apply.",
                        );
                    ui.label(
                        RichText::new(
                            "Labels primary tools and guides new users through sections; Pro keeps every place reachable with a compact layout.",
                        )
                        .weak()
                        .small(),
                    );
                });
            }
            if setting_visible(query, &["reset", "layout", "workspace"]) {
                design::section(ui, "interface-layout", "Layout", |ui| {
                    ui.horizontal(|ui| {
                        design::draw_svg_icon(
                            ui,
                            "settings-reset-layout",
                            16.0,
                            ui.visuals().text_color(),
                        );
                        if ui
                            .button("Reset Workspace Layout")
                            .on_hover_text(
                                "Restore the active workspace arrangement and clear saved window positions.",
                            )
                            .clicked()
                        {
                            *reset_layout = true;
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Restore the active workspace arrangement and clear saved window positions. Does not change theme, scale, projects, or MCP servers.",
                        )
                        .weak()
                        .small(),
                    );
                });
            }
            if setting_visible(query, &["mouse", "look", "sensitivity", "invert", "play"]) {
                design::section(ui, "interface-look", "Play mode camera", |ui| {
                    design::labelled_field(ui, "Mouse sensitivity", |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut draft.look_sensitivity,
                                vela_core::MIN_LOOK_SENSITIVITY..=vela_core::MAX_LOOK_SENSITIVITY,
                            )
                            .custom_formatter(|value, _| {
                                format!("{:.4}°/px", value.to_degrees())
                            })
                            .show_value(true),
                        )
                    });
                    ui.checkbox(&mut draft.invert_look_y, "Invert vertical look")
                        .on_hover_text(
                            "When enabled, moving the mouse up turns the camera down.",
                        );
                    ui.label(
                        RichText::new(
                            "The mouse is captured while the game is running. Escape releases it, a click in the viewport captures it again.",
                        )
                        .weak()
                        .small(),
                    );
                });
            }
        });
}

fn project_settings(
    ui: &mut Ui,
    state: &EditorState,
    draft: &mut vela_core::EditorPreferences,
    render: &mut Option<RenderSettings>,
    query: &str,
) {
    let scroll_height = ui.available_height();
    egui::ScrollArea::vertical()
        .max_height(scroll_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if setting_visible(query, &["graphics", "gpu", "backend", "renderer", "quality"]) {
                design::section(ui, "project-graphics-status", "Graphics status", |ui| {
                    if state.graphics.adapter.is_empty() {
                        ui.label("No graphics adapter has been initialised.");
                    } else {
                        ui.label(format!("Adapter: {}", state.graphics.adapter));
                        if !state.graphics.requested_backend.is_empty() {
                            ui.label(format!(
                                "Active startup policy: {}",
                                state.graphics.requested_backend
                            ));
                        }
                        if !state.graphics.project_backend.is_empty() {
                            ui.label(format!(
                                "Project backend (restart required): {}",
                                state.graphics.project_backend
                            ));
                        }
                        ui.label(format!(
                            "Selected backend: {}{}",
                            state.graphics.backend,
                            if state.graphics.is_software {
                                " (software)"
                            } else {
                                ""
                            }
                        ));
                        let driver = [state.graphics.driver.as_str(), state.graphics.driver_info.as_str()]
                            .into_iter()
                            .filter(|value| !value.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if !driver.is_empty() {
                            ui.label(
                                RichText::new(format!("Driver: {driver}")).weak().small(),
                            );
                        }
                        if !state.graphics.discovered_backends.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "Discovered APIs: {}",
                                    state.graphics.discovered_backends.join(", ")
                                ))
                                .weak()
                                .small(),
                            );
                        }
                        if !state.graphics.hardware_tier.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "Detected hardware tier (advisory): {}",
                                    state.graphics.hardware_tier
                                ))
                                .weak()
                                .small(),
                            );
                        }
                        ui.label(
                            RichText::new(format!(
                                "Ray tracing: {} · Ray queries: {} · Acceleration structures: {}",
                                yes_no(state.graphics.ray_tracing_pipeline_supported),
                                yes_no(state.graphics.ray_query_supported),
                                yes_no(state.graphics.acceleration_structure_supported)
                            ))
                            .weak()
                            .small(),
                        );
                        if state.graphics.is_software {
                            design::status_pill(ui, "Software rendering", WARNING);
                        }
                    }
                });
            }
            if setting_visible(query, &["graphics", "gpu", "backend", "renderer", "quality"]) {
                design::section(ui, "project-graphics", "Graphics settings", |ui| {
                    let Some(render) = render.as_mut() else {
                        design::empty_state(
                            ui,
                            "No project open",
                            "Open a project to configure its renderer.",
                        );
                        return;
                    };
                    ui.label(
                        RichText::new(
                            "Backend and renderer resource changes take effect after restarting the editor or runtime. Named quality presets are startup macros; Custom keeps the individual values. The detected hardware tier is advisory.",
                        )
                        .weak()
                        .small(),
                    );
                    design::labelled_field(ui, "Backend", |ui| {
                        egui::ComboBox::from_id_salt("project-graphics-backend")
                            .selected_text(render.backend.as_str())
                            .show_ui(ui, |ui| {
                                for (backend, label) in [
                                    (GraphicsBackend::Auto, "Auto (native hardware only)"),
                                    (GraphicsBackend::Vulkan, "Vulkan"),
                                    (GraphicsBackend::OpenGl, "OpenGL (requires 3.3+)"),
                                    (GraphicsBackend::Direct3D12, "Direct3D 12"),
                                    (GraphicsBackend::Metal, "Metal"),
                                    (GraphicsBackend::Software, "Software (explicit)"),
                                ] {
                                    if ui.selectable_label(render.backend == backend, label).clicked()
                                    {
                                        render.backend = backend;
                                    }
                                }
                            })
                            .response
                    });
                    design::labelled_field(ui, "Quality preset", |ui| {
                        egui::ComboBox::from_id_salt("project-graphics-preset")
                            .selected_text(render.preset.as_str())
                            .show_ui(ui, |ui| {
                                for (preset, label) in [
                                    (GraphicsPreset::Legacy, "Legacy"),
                                    (GraphicsPreset::Low, "Low"),
                                    (GraphicsPreset::Balanced, "Balanced"),
                                    (GraphicsPreset::Medium, "Medium"),
                                    (GraphicsPreset::High, "High"),
                                    (GraphicsPreset::Ultra, "Ultra"),
                                    (GraphicsPreset::Cinematic, "Cinematic"),
                                    (GraphicsPreset::Custom, "Custom"),
                                ] {
                                    if ui
                                        .selectable_label(render.preset == preset, label)
                                        .clicked()
                                    {
                                        render.preset = preset;
                                        render.apply_preset();
                                    }
                                }
                            })
                            .response
                    });
                    if ui
                        .checkbox(&mut render.shadows_enabled, "Enable renderer shadows")
                        .changed()
                    {
                        render.preset = GraphicsPreset::Custom;
                    }
                    design::labelled_field(ui, "Shadow map", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.shadow_resolution)
                                .range(256..=4096)
                                .suffix(" px"),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response
                    });
                    design::labelled_field(ui, "Shadow distance", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.shadow_distance)
                                .range(30.0..=1000.0)
                                .suffix(" m"),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response
                    });
                    // View/foliage distances: where objects stop being
                    // drawn. Named presets own the view distance (600 m on
                    // Legacy/Low, 2000 m from Balanced up); editing either
                    // field flips to Custom like the shadow fields above.
                    // Like the other resource settings in this section the
                    // runtime picks them up on restart; the section note
                    // above says so.
                    design::labelled_field(ui, "View distance", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.view_distance)
                                .speed(10.0)
                                .range(100.0..=10000.0)
                                .suffix(" m"),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response.on_hover_text(
                            "How far opaque objects are drawn from the camera. \
                             Beyond this they are not submitted at all. \
                             Not the shadow distance above, and not the \
                             camera far plane.",
                        )
                    });
                    design::labelled_field(ui, "Foliage distance", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.foliage_distance)
                                .speed(5.0)
                                .range(50.0..=5000.0)
                                .suffix(" m"),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response.on_hover_text(
                            "How far grass and vegetation cards are drawn. \
                             They thin out gradually towards this distance \
                             instead of ending at a hard ring.",
                        )
                    });
                    design::labelled_field(ui, "Target FPS", |ui| {
                        let label = if render.target_fps == 0 {
                            "Unlimited".to_owned()
                        } else if state.display_refresh_hz == Some(render.target_fps) {
                            format!("Display ({} Hz)", render.target_fps)
                        } else {
                            format!("{} fps", render.target_fps)
                        };
                        egui::ComboBox::from_id_salt("project-target-fps")
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                {
                                    let mut choose =
                                        |ui: &mut egui::Ui, fps: u32, text: String| {
                                            if ui
                                                .selectable_label(
                                                    render.target_fps == fps,
                                                    text,
                                                )
                                                .clicked()
                                            {
                                                render.target_fps = fps;
                                                render.preset = GraphicsPreset::Custom;
                                            }
                                        };
                                    choose(ui, 0, "Unlimited".to_owned());
                                    if let Some(hz) = state.display_refresh_hz {
                                        choose(ui, hz, format!("Display ({hz} Hz)"));
                                    }
                                    for fps in [30, 60, 90, 120, 144, 165, 240] {
                                        choose(ui, fps, format!("{fps} fps"));
                                    }
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label("Custom");
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut render.target_fps)
                                                .range(0..=240)
                                                .suffix(" fps"),
                                        )
                                        .changed()
                                    {
                                        render.preset = GraphicsPreset::Custom;
                                    }
                                });
                            })
                            .response
                    });
                    if ui.checkbox(&mut render.vsync, "VSync (runtime)").changed() {
                        render.preset = GraphicsPreset::Custom;
                    }
                    ui.label(
                        RichText::new("0 FPS disables the runtime frame limit; VSync may still apply.")
                            .weak()
                            .small(),
                    );
                    design::separator(ui);
                    ui.label(RichText::new("Path tracing (runtime)").strong());
                    if ui
                        .checkbox(&mut render.path_tracing, "Progressive path tracing")
                        .changed()
                    {
                        render.preset = GraphicsPreset::Custom;
                    }
                    if render.path_tracing {
                        design::labelled_field(ui, "Samples", |ui| {
                            ui.add(
                                egui::DragValue::new(&mut render.path_trace_samples)
                                    .range(1..=4096),
                            )
                        });
                        design::labelled_field(ui, "Resolution scale", |ui| {
                            ui.add(
                                egui::DragValue::new(&mut render.path_trace_scale)
                                    .range(0.1..=1.0)
                                    .speed(0.05)
                                    .fixed_decimals(2),
                            )
                        });
                        if ui
                            .checkbox(&mut render.path_trace_denoise, "Denoise")
                            .changed()
                        {
                            render.preset = GraphicsPreset::Custom;
                        }
                    }
                    ui.label(
                        RichText::new(
                            "The runtime accumulates noisy passes until the sample \
                             target; it is not the offline Render Lab renderer. \
                             The rasterizer stays the fallback.",
                        )
                        .weak()
                        .small(),
                    );
                    design::separator(ui);
                    ui.label(RichText::new("HDR post-processing (runtime)").strong());
                    if ui.checkbox(&mut render.bloom, "Bloom").changed() {
                        render.preset = GraphicsPreset::Custom;
                    }
                    design::labelled_field(ui, "Exposure", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.exposure)
                                .range(0.25..=4.0)
                                .speed(0.01),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response
                    });
                    design::labelled_field(ui, "Bloom threshold", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.bloom_threshold)
                                .range(0.1..=4.0)
                                .speed(0.01),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response
                    });
                    design::labelled_field(ui, "Bloom intensity", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.bloom_intensity)
                                .range(0.0..=2.0)
                                .speed(0.01),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response
                    });
                    design::separator(ui);
                    ui.label(RichText::new("Vegetation (runtime)").strong());
                    design::labelled_field(ui, "Wind strength", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.wind_strength)
                                .range(0.0..=4.0)
                                .speed(0.01),
                        );
                        response.on_hover_text(
                            "How hard the wind moves the grass and the trees. Zero keeps the forest still.",
                        )
                    });
                    ui.label(
                        RichText::new("The wind bends the vegetation in the vertex shader.")
                            .weak()
                            .small(),
                    );
                    design::separator(ui);
                    // Output/UI-scale fields are not preset-owned (presets
                    // never overwrite them), so editing them does not flip
                    // the preset to Custom — same rule as wind strength above.
                    ui.label(RichText::new("Output resolution (exported games)").strong());
                    design::labelled_field(ui, "Width", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut render.width)
                                .range(1..=16384)
                                .suffix(" px"),
                        )
                    });
                    design::labelled_field(ui, "Height", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut render.height)
                                .range(1..=16384)
                                .suffix(" px"),
                        )
                    });
                    design::labelled_field(ui, "Window width", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut render.window_width)
                                .range(320..=7680)
                                .suffix(" px"),
                        )
                    });
                    design::labelled_field(ui, "Window height", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut render.window_height)
                                .range(240..=4320)
                                .suffix(" px"),
                        )
                    });
                    design::separator(ui);
                    ui.label(RichText::new("Quality detail").strong());
                    design::labelled_field(ui, "MSAA samples", |ui| {
                        egui::ComboBox::from_id_salt("project-graphics-msaa")
                            .selected_text(format!("{}x", render.msaa_samples))
                            .show_ui(ui, |ui| {
                                for samples in [1_u32, 2, 4] {
                                    if ui
                                        .selectable_label(
                                            render.msaa_samples == samples,
                                            format!("{samples}x"),
                                        )
                                        .clicked()
                                    {
                                        render.msaa_samples = samples;
                                        render.preset = GraphicsPreset::Custom;
                                    }
                                }
                            })
                            .response
                    });
                    if ui
                        .checkbox(&mut render.ambient_occlusion, "Ambient occlusion")
                        .changed()
                    {
                        render.preset = GraphicsPreset::Custom;
                    }
                    design::labelled_field(ui, "AO radius", |ui| {
                        let response = ui.add(
                            egui::DragValue::new(&mut render.ambient_occlusion_radius)
                                .range(0.05..=100.0)
                                .suffix(" m"),
                        );
                        if response.changed() {
                            render.preset = GraphicsPreset::Custom;
                        }
                        response
                    });
                    design::separator(ui);
                    ui.label(RichText::new("Reserved").strong());
                    design::labelled_field(ui, "Internal render scale", |ui| {
                        ui.add_enabled(
                            false,
                            egui::DragValue::new(&mut render.internal_render_scale)
                                .range(0.25..=2.0),
                        )
                        .on_hover_text("Reserved — not applied by the current editor or runtime")
                    });
                    design::labelled_field(ui, "Dynamic resolution scale", |ui| {
                        ui.add_enabled(
                            false,
                            egui::DragValue::new(&mut render.dynamic_resolution_scale)
                                .range(0.25..=2.0),
                        )
                        .on_hover_text("Reserved — not applied by the current editor or runtime")
                    });
                    ui.label(
                        RichText::new(
                            "Reserved fields are stored in the project format but are not applied by the current editor or runtime.",
                        )
                        .weak()
                        .small(),
                    );
                    design::labelled_field(ui, "Project UI scale", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut render.ui_scale)
                                .range(0.5..=3.0)
                                .suffix("x"),
                        )
                    });
                    ui.label(
                        RichText::new("Combines with the editor UI scale in Appearance.")
                            .weak()
                            .small(),
                    );
                });
            }
            if setting_visible(query, &["autosave", "backup", "save"]) {
                design::section(ui, "project-autosave", "Autosave", |ui| {
                    ui.checkbox(&mut draft.autosave_enabled, "Autosave dirty scene")
                        .on_hover_text(
                            "Periodically save the open scene while editing. Manual saves still work.",
                        );
                    design::labelled_field(ui, "Interval", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut draft.autosave_interval_seconds)
                                .range(10..=3600)
                                .suffix(" s"),
                        )
                    });
                });
            }
            if setting_visible(query, &["recent projects", "project history"]) {
                design::section(ui, "project-recent", "Recent projects", |ui| {
                    ui.label(format!(
                        "{} recent project(s) remembered",
                        draft.recent_projects.len()
                    ));
                    if ui.button("Clear recent projects").clicked() {
                        draft.clear_recent_projects();
                    }
                    ui.label(
                        RichText::new(
                            "Recent projects are per-user editor preferences, not project data.",
                        )
                        .weak()
                        .small(),
                    );
                });
            }
            if setting_visible(query, &["current project", "main scene"]) {
                design::section(ui, "project-current", "Current project", |ui| {
                    match &state.project {
                        Some(project) => {
                            ui.label(format!("Current project: {}", project.manifest().name));
                            ui.label(
                                RichText::new(project.paths().root().display().to_string())
                                    .weak()
                                    .small(),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Main scene: {}",
                                    project.manifest().main_scene.display()
                                ))
                                .weak()
                                .small(),
                            );
                        }
                        None => {
                            design::empty_state(ui, "No project open", "Create or open a project.");
                        }
                    }
                });
            }
        });
}

fn input_settings(ui: &mut Ui, state: &mut EditorState, query: &str) {
    let Some(mut map) = state.input_map_draft.take() else {
        design::empty_state(
            ui,
            "No project open",
            "Open a project to edit its input map.",
        );
        return;
    };

    // No nested panel heading/frames: the Settings header owns the title
    // and the content column is flat (UI_SPEC §4).
    ui.label(
        RichText::new(
            "Changes are validated for conflicts and saved with Apply. Capture uses the next \
             physical key press.",
        )
        .weak()
        .small(),
    );
    design::separator(ui);

    if state.input_capture {
        design::status_pill(ui, "Press a key now...", WARNING);
        if ui.button("Cancel capture").clicked() {
            state.input_capture = false;
        }
    }
    if let Some(error) = &state.input_validation {
        design::status_pill(ui, error, ERROR);
    }

    let mut reset = false;
    let available = ui.available_width();
    let panel_height = (ui.available_height() - 4.0).max(160.0);
    let list_width = (available * 0.32).clamp(140.0, 220.0);
    let detail_width = (available - list_width - design::SPACING_MD).max(240.0);

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(list_width);
            ui.set_height(panel_height);
            ui.label(RichText::new("Actions").strong());
            egui::ScrollArea::vertical()
                .id_salt("input-actions-scroll")
                .max_height((panel_height - 32.0).max(120.0))
                .show(ui, |ui| {
                    if !map
                        .actions
                        .iter()
                        .any(|action| setting_visible(query, &[&action.name, "input", "action"]))
                    {
                        design::empty_state(ui, "No matching actions", "Clear the search.");
                    }
                    for (index, action) in map.actions.iter().enumerate() {
                        if !setting_visible(query, &[&action.name, "input", "action"]) {
                            continue;
                        }
                        if ui
                            .selectable_label(state.input_action_index == index, &action.name)
                            .clicked()
                        {
                            state.input_action_index = index;
                            state.input_binding_index = 0;
                            state.input_validation = None;
                            state.input_capture = false;
                        }
                    }
                });
        });

        ui.add_space(design::SPACING_MD);
        ui.vertical(|ui| {
            ui.set_width(detail_width);
            egui::ScrollArea::vertical()
                .id_salt("input-detail-scroll")
                .max_height((panel_height - 32.0).max(160.0))
                .show(ui, |ui| {
                    let action_index = state
                        .input_action_index
                        .min(map.actions.len().saturating_sub(1));
                    let Some(action) = map.actions.get_mut(action_index) else {
                        design::empty_state(ui, "No actions", "Reset defaults to restore actions.");
                        return;
                    };
                    ui.label(RichText::new(&action.name).strong().size(design::FONT_BODY));
                    ui.label(RichText::new(format!("{:?}", action.kind)).weak().small());
                    design::separator(ui);
                    design::labelled_field(ui, "Deadzone", |ui| {
                        ui.add(egui::Slider::new(&mut action.deadzone, 0.0..=1.0))
                    });
                    design::labelled_field(ui, "Sensitivity", |ui| {
                        ui.add(egui::Slider::new(&mut action.sensitivity, 0.01..=8.0))
                    });
                    design::separator(ui);
                    ui.label(RichText::new("Bindings").strong());
                    let binding_index = state
                        .input_binding_index
                        .min(action.bindings.len().saturating_sub(1));
                    egui::ScrollArea::vertical()
                        .id_salt("input-bindings-scroll")
                        .max_height(104.0)
                        .show(ui, |ui| {
                            if action.bindings.is_empty() {
                                design::empty_state(
                                    ui,
                                    "No bindings",
                                    "Restore input defaults to add bindings.",
                                );
                            }
                            for (index, binding) in action.bindings.iter().enumerate() {
                                if ui
                                    .selectable_label(
                                        binding_index == index,
                                        binding_label(binding),
                                    )
                                    .clicked()
                                {
                                    state.input_binding_index = index;
                                    state.input_capture = false;
                                }
                            }
                        });
                    let selected_binding = action.bindings.get(binding_index).cloned();
                    let action_name = action.name.clone();
                    let has_bindings = !action.bindings.is_empty();
                    let can_capture = selected_binding.as_ref().is_some_and(is_keyboard_binding);
                    design::separator(ui);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(can_capture, egui::Button::new("Capture key"))
                            .on_hover_text(if can_capture {
                                "Press the next physical keyboard key"
                            } else {
                                "Capture only replaces keyboard bindings"
                            })
                            .clicked()
                        {
                            state.input_capture = true;
                            state.input_validation = None;
                        }
                        if ui
                            .add_enabled(has_bindings, egui::Button::new("Remove"))
                            .clicked()
                        {
                            let result = map.remove_binding(&action_name, binding_index);
                            state.input_validation = result.err().map(|error| error.to_string());
                            state.input_binding_index = state.input_binding_index.saturating_sub(1);
                        }
                        if ui.button("Restore defaults").clicked() {
                            reset = true;
                        }
                    });
                    if let Some(binding) = selected_binding {
                        design::separator(ui);
                        input_binding_editor(ui, &mut map, state, &binding);
                    }
                });
        });
    });
    if reset {
        map = InputMap::default();
        state.input_action_index = 0;
        state.input_binding_index = 0;
        state.input_validation = None;
        state.input_capture = false;
    }
    state.input_map_draft = Some(map);
}

fn is_keyboard_binding(binding: &Binding) -> bool {
    matches!(
        binding,
        Binding::Button(ButtonBinding::Keyboard(_)) | Binding::Axis(AxisBinding::Keyboard { .. })
    )
}

fn binding_label(binding: &Binding) -> String {
    match binding {
        Binding::Button(ButtonBinding::Keyboard(key)) => format!("Key: {key}"),
        Binding::Button(ButtonBinding::Mouse(button)) => format!("Mouse: {button:?}"),
        Binding::Button(ButtonBinding::Gamepad(button)) => format!("Pad: {button:?}"),
        Binding::Axis(AxisBinding::Keyboard { key, direction }) => {
            format!("Axis key: {key} {direction:?}")
        }
        Binding::Axis(AxisBinding::Gamepad {
            axis,
            target,
            invert,
            scale,
        }) => {
            format!("Pad axis: {axis:?} {target:?} invert={invert} scale={scale}")
        }
        Binding::Delta(vela_input::DeltaBinding::Mouse {
            axis,
            target,
            invert,
            scale,
        }) => {
            format!("Mouse delta: {axis:?} {target:?} invert={invert} scale={scale}")
        }
    }
}

fn input_binding_editor(
    ui: &mut Ui,
    map: &mut InputMap,
    state: &mut EditorState,
    binding: &Binding,
) {
    let action_index = state.input_action_index;
    let binding_index = state.input_binding_index;
    let mut replace = |candidate: Binding| {
        let Some(action) = map.actions.get(action_index) else {
            return;
        };
        let name = action.name.clone();
        let result = map.rebind(&name, binding_index, candidate);
        state.input_validation = result.err().map(|error| error.to_string());
    };
    match binding {
        Binding::Button(ButtonBinding::Keyboard(_)) => {
            ui.label("Keyboard button — use Capture key");
        }
        Binding::Axis(AxisBinding::Keyboard { direction, .. }) => {
            ui.label(format!("Keyboard axis — use Capture key ({direction:?})"));
        }
        Binding::Button(ButtonBinding::Mouse(_)) => {
            egui::ComboBox::from_id_salt("input-mouse-button")
                .selected_text(binding_label(binding))
                .show_ui(ui, |ui| {
                    for button in [
                        MouseButton::Left,
                        MouseButton::Right,
                        MouseButton::Middle,
                        MouseButton::Back,
                        MouseButton::Forward,
                    ] {
                        let candidate = Binding::Button(ButtonBinding::Mouse(button));
                        if ui
                            .selectable_label(binding == &candidate, format!("{button:?}"))
                            .clicked()
                        {
                            replace(candidate);
                        }
                    }
                });
        }
        Binding::Button(ButtonBinding::Gamepad(_)) => {
            egui::ComboBox::from_id_salt("input-gamepad-button")
                .selected_text(binding_label(binding))
                .show_ui(ui, |ui| {
                    for button in [
                        GamepadButton::South,
                        GamepadButton::East,
                        GamepadButton::West,
                        GamepadButton::North,
                        GamepadButton::LeftShoulder,
                        GamepadButton::RightShoulder,
                        GamepadButton::Start,
                        GamepadButton::Select,
                    ] {
                        let candidate = Binding::Button(ButtonBinding::Gamepad(button));
                        if ui
                            .selectable_label(binding == &candidate, format!("{button:?}"))
                            .clicked()
                        {
                            replace(candidate);
                        }
                    }
                });
        }
        Binding::Axis(AxisBinding::Gamepad {
            axis,
            target,
            invert,
            scale,
        }) => {
            let mut axis = *axis;
            let mut target = *target;
            let mut invert = *invert;
            let mut scale = *scale;
            egui::Grid::new("input-gamepad-grid")
                .num_columns(2)
                .spacing([design::SPACING_MD, design::SPACING_XS])
                .show(ui, |ui| {
                    ui.label(RichText::new("Axis").weak());
                    egui::ComboBox::from_id_salt("input-gamepad-axis")
                        .selected_text(format!("{axis:?}"))
                        .show_ui(ui, |ui| {
                            for option in [
                                GamepadAxis::LeftX,
                                GamepadAxis::LeftY,
                                GamepadAxis::RightX,
                                GamepadAxis::RightY,
                            ] {
                                ui.selectable_value(&mut axis, option, format!("{option:?}"));
                            }
                        });
                    ui.end_row();
                    ui.label(RichText::new("Target").weak());
                    egui::ComboBox::from_id_salt("input-axis-target")
                        .selected_text(format!("{target:?}"))
                        .show_ui(ui, |ui| {
                            for option in [AxisTarget::X, AxisTarget::Y] {
                                ui.selectable_value(&mut target, option, format!("{option:?}"));
                            }
                        });
                    ui.end_row();
                    ui.label(RichText::new("Invert").weak());
                    ui.checkbox(&mut invert, "");
                    ui.end_row();
                    ui.label(RichText::new("Scale").weak());
                    ui.add(egui::DragValue::new(&mut scale).range(0.01..=8.0));
                    ui.end_row();
                });
            let candidate = Binding::Axis(AxisBinding::Gamepad {
                axis,
                target,
                invert,
                scale,
            });
            if binding != &candidate && ui.button("Apply binding").clicked() {
                replace(candidate);
            }
        }
        Binding::Delta(vela_input::DeltaBinding::Mouse {
            axis,
            target,
            invert,
            scale,
        }) => {
            let mut axis = *axis;
            let mut target = *target;
            let mut invert = *invert;
            let mut scale = *scale;
            egui::Grid::new("input-mouse-delta-grid")
                .num_columns(2)
                .spacing([design::SPACING_MD, design::SPACING_XS])
                .show(ui, |ui| {
                    ui.label(RichText::new("Axis").weak());
                    egui::ComboBox::from_id_salt("input-mouse-axis")
                        .selected_text(format!("{axis:?}"))
                        .show_ui(ui, |ui| {
                            for option in [MouseAxis::Horizontal, MouseAxis::Vertical] {
                                ui.selectable_value(&mut axis, option, format!("{option:?}"));
                            }
                        });
                    ui.end_row();
                    ui.label(RichText::new("Target").weak());
                    egui::ComboBox::from_id_salt("input-delta-target")
                        .selected_text(format!("{target:?}"))
                        .show_ui(ui, |ui| {
                            for option in [AxisTarget::X, AxisTarget::Y] {
                                ui.selectable_value(&mut target, option, format!("{option:?}"));
                            }
                        });
                    ui.end_row();
                    ui.label(RichText::new("Invert").weak());
                    ui.checkbox(&mut invert, "");
                    ui.end_row();
                    ui.label(RichText::new("Scale").weak());
                    ui.add(egui::DragValue::new(&mut scale).range(0.001..=1.0));
                    ui.end_row();
                });
            let candidate = Binding::Delta(vela_input::DeltaBinding::Mouse {
                axis,
                target,
                invert,
                scale,
            });
            if binding != &candidate && ui.button("Apply binding").clicked() {
                replace(candidate);
            }
        }
    }
}

fn mcp_settings(
    ui: &mut Ui,
    state: &mut EditorState,
    draft: &mut vela_core::EditorPreferences,
    query: &str,
) {
    let scroll_height = ui.available_height();
    egui::ScrollArea::vertical()
        .max_height(scroll_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Server configuration is per-user. Values are never written to project files; \
                 only environment variable names are stored.",
                )
                .weak()
                .small(),
            );
            ui.label(
                RichText::new(
                    "Only trusted, enabled servers saved with Apply can be connected. Environment \
                 values are forwarded from the editor process and are never stored.",
                )
                .weak()
                .small(),
            );

            let mut selected = None;
            for server in &draft.mcp_servers {
                if !setting_visible(
                    query,
                    &[
                        &server.name,
                        server.transport.as_str(),
                        &server.command,
                        "mcp",
                        "server",
                    ],
                ) {
                    continue;
                }
                let applied = state
                    .preferences
                    .mcp_servers
                    .iter()
                    .find(|applied| applied.id == server.id);
                let status = match applied.and_then(|applied| state.mcp_status.get(&applied.id)) {
                    Some(vela_mcp::McpStatus::Connecting) => "connecting",
                    Some(vela_mcp::McpStatus::Connected) => "connected",
                    Some(vela_mcp::McpStatus::Error) => "error",
                    Some(vela_mcp::McpStatus::Disconnected) | None
                        if applied.is_some_and(|server| server.enabled && server.trusted) =>
                    {
                        "ready"
                    }
                    Some(vela_mcp::McpStatus::Disconnected) | None => "disabled",
                };
                let label = format!("{} — {} ({status})", server.name, server.transport.as_str());
                if ui
                    .selectable_label(state.mcp_editor.id == server.id, label)
                    .clicked()
                {
                    selected = Some(server.id.clone());
                }
            }
            if let Some(id) = selected {
                let server = draft
                    .mcp_servers
                    .iter()
                    .find(|server| server.id == id)
                    .cloned()
                    .unwrap();
                state.mcp_editor = server;
                state.mcp_editor_new = false;
                state.mcp_arguments_text = state.mcp_editor.arguments.join("\n");
                state.mcp_environment_text = state.mcp_editor.environment_keys.join("\n");
                state.mcp_validation = None;
            }

            ui.horizontal(|ui| {
                if ui.button("New server").clicked() {
                    state.mcp_editor = vela_core::McpServerConfig::default();
                    state.mcp_editor_new = true;
                    state.mcp_arguments_text.clear();
                    state.mcp_environment_text.clear();
                    state.mcp_validation = None;
                }
                if !state.mcp_editor_new && ui.button("Remove selected").clicked() {
                    let id = state.mcp_editor.id.clone();
                    draft.remove_mcp_server(&id);
                    state.mcp_editor = vela_core::McpServerConfig::default();
                    state.mcp_editor_new = true;
                    state.mcp_arguments_text.clear();
                    state.mcp_environment_text.clear();
                }
                let applied = state
                    .preferences
                    .mcp_servers
                    .iter()
                    .find(|applied| applied.id == state.mcp_editor.id);
                let connected = applied
                    .and_then(|applied| state.mcp_status.get(&applied.id))
                    .is_some_and(|status| *status == vela_mcp::McpStatus::Connected);
                let can_connect = applied.is_some_and(|server| server.enabled && server.trusted);
                if !connected
                    && design::svg_icon_text_button(
                        ui,
                        "ai-link",
                        "Connect",
                        can_connect,
                        "Connect after applying an enabled, trusted server",
                    )
                {
                    state.request_mcp_connect(state.mcp_editor.id.clone());
                }
                if connected
                    && design::svg_icon_text_button(ui, "ai-unlink", "Disconnect", true, "")
                {
                    state.request_mcp_disconnect(state.mcp_editor.id.clone());
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut state.mcp_editor.name);
            });
            ui.horizontal(|ui| {
                ui.label("Transport");
                ui.label(state.mcp_editor.transport.as_str())
                    .on_hover_text("Only stdio is supported by the current CUBES MCP server.");
            });
            ui.horizontal(|ui| {
                ui.label("Command");
                ui.text_edit_singleline(&mut state.mcp_editor.command);
            });
            ui.label("Arguments (one per line)");
            ui.add(
                egui::TextEdit::multiline(&mut state.mcp_arguments_text)
                    .desired_rows(3)
                    .code_editor(),
            );
            ui.label("Environment variable names (one per line; values are never stored)");
            ui.add(
                egui::TextEdit::multiline(&mut state.mcp_environment_text)
                    .desired_rows(2)
                    .code_editor(),
            );
            ui.horizontal(|ui| {
                ui.label("Working directory");
                ui.text_edit_singleline(&mut state.mcp_editor.working_directory);
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut state.mcp_editor.trusted, "I trust this server")
                    .on_hover_text("Required before a server can be enabled.");
                ui.checkbox(&mut state.mcp_editor.enabled, "Enabled")
                    .on_hover_text("Configuration is loaded only after pressing Apply.");
            });
            if let Some(error) = &state.mcp_validation {
                ui.label(RichText::new(error).color(ERROR));
            }
            let applied_id = state
                .preferences
                .mcp_servers
                .iter()
                .find(|applied| applied.id == state.mcp_editor.id)
                .map(|applied| applied.id.clone());
            if let Some(capabilities) = applied_id
                .as_deref()
                .and_then(|id| state.mcp_capabilities.get(id))
            {
                ui.separator();
                ui.label(format!(
                    "Capabilities: {} tools, {} resources, {} prompts",
                    capabilities.tools.len(),
                    capabilities.resources.len(),
                    capabilities.prompts.len()
                ));
                for tool in capabilities.tools.iter().take(12) {
                    ui.label(RichText::new(format!("• {tool}")).weak().small());
                }
            }
            ui.separator();
            for entry in state.mcp_log.iter().rev().take(8).rev() {
                ui.label(RichText::new(entry).weak().small());
            }
            if ui.button("Save server configuration").clicked() {
                state.mcp_editor.arguments = parse_text_lines(&state.mcp_arguments_text);
                state.mcp_editor.environment_keys = parse_text_lines(&state.mcp_environment_text);
                let result = if state.mcp_editor_new {
                    draft.add_mcp_server(state.mcp_editor.clone()).map(|_| ())
                } else {
                    draft.update_mcp_server(state.mcp_editor.clone())
                };
                match result {
                    Ok(()) => {
                        state.mcp_editor = vela_core::McpServerConfig::default();
                        state.mcp_editor_new = true;
                        state.mcp_arguments_text.clear();
                        state.mcp_environment_text.clear();
                        state.mcp_validation = None;
                    }
                    Err(error) => state.mcp_validation = Some(error),
                }
            }
        });
}

fn parse_text_lines(value: &str) -> Vec<String> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn command_palette(context: &Context, state: &mut EditorState) {
    if !state.command_palette_open {
        return;
    }

    let mut query = state.command_palette_query.clone();
    let original_query = query.clone();
    let just_opened = state.command_palette_focus_requested;
    let mut selected = state.command_palette_selected;
    let mut execute_id = None;
    let mut close = false;
    let mut selection_moved = false;

    // The command palette is the one anchored window (UI_SPEC §1.2
    // rule 1, §11.3): top-centre at y ≈ 12% of the screen, 560pt wide
    // capped at 92% of the screen, never movable or persisted. It
    // still gets the shared close contract — × via `.open()`, a
    // labelled Close button, and Esc (consumed here, above every
    // modal/Settings layer in the §1.6 stack).
    let screen = context.viewport_rect();
    let max_size = if screen.width() > 0.0 && screen.height() > 0.0 {
        vec2(
            screen.width() * design::DIALOG_MAX_WIDTH_FRACTION,
            screen.height() * design::DIALOG_MAX_HEIGHT_FRACTION,
        )
    } else {
        egui::Vec2::INFINITY
    };
    let palette_width = 560.0_f32.min(max_size.x);
    let palette_y = screen.height() * 0.12;
    let mut palette_open = true;

    let response = egui::Window::new("Command Palette")
        .open(&mut palette_open)
        .collapsible(false)
        .resizable(false)
        .max_size(max_size)
        .anchor(Align2::CENTER_TOP, vec2(0.0, palette_y))
        .show(context, |ui| {
            ui.set_width(palette_width);

            let filtered = commands::palette_commands(&query);
            let enabled = |index: usize| {
                filtered
                    .get(index)
                    .is_some_and(|command| (command.is_enabled)(state))
            };
            let first_enabled = filtered
                .iter()
                .position(|command| (command.is_enabled)(state))
                .unwrap_or(0);
            if just_opened || !enabled(selected) {
                selected = first_enabled;
            }

            if context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown))
                && let Some(next) = (selected + 1..filtered.len()).find(|&index| enabled(index))
            {
                selected = next;
                selection_moved = true;
            }
            if context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp))
                && let Some(previous) = (0..selected).rev().find(|&index| enabled(index))
            {
                selected = previous;
                selection_moved = true;
            }
            if context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                close = true;
                return;
            }
            if context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                && let Some(command) = filtered.get(selected)
                && (command.is_enabled)(state)
            {
                execute_id = Some(command.id);
            }

            let search = design::search_field(ui, &mut query, "Search commands...");
            if state.command_palette_focus_requested {
                search.request_focus();
                state.command_palette_focus_requested = false;
            }
            if query != original_query {
                selected = commands::palette_commands(&query)
                    .iter()
                    .position(|command| (command.is_enabled)(state))
                    .unwrap_or(0);
                selection_moved = true;
            }
            design::separator(ui);

            let filtered = commands::palette_commands(&query);
            selected = selected.min(filtered.len().saturating_sub(1));
            if filtered.is_empty() {
                design::empty_state(ui, "No matching commands", "Try a different search term.");
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
                return;
            }

            egui::ScrollArea::vertical()
                .max_height(360.0)
                .id_salt("command-palette-results")
                .show(ui, |ui| {
                    for (index, command) in filtered.iter().enumerate() {
                        let enabled = (command.is_enabled)(state);
                        let title = if enabled {
                            RichText::new(command.title)
                        } else {
                            RichText::new(command.title).weak()
                        };
                        let response = ui.add_enabled(
                            (command.is_enabled)(state),
                            egui::Button::new(title).selected(selected == index),
                        );
                        if response.clicked() {
                            selected = index;
                            execute_id = Some(command.id);
                        }
                        if index == selected && selection_moved {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(command.category.as_str()).weak().small());
                            ui.label(RichText::new(command.id.as_str()).weak().small());
                            if let Some(accelerator) = command.shortcuts.first() {
                                ui.label(
                                    RichText::new(context.format_shortcut(&accelerator.shortcut))
                                        .weak()
                                        .small(),
                                );
                            }
                        });
                    }
                });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
        });

    state.command_palette_query = query;
    state.command_palette_selected = selected;
    if !palette_open || response.is_none() {
        close = true;
    }
    if let Some(id) = execute_id
        && commands::execute(CommandRequest::new(id), state, context).executed()
    {
        close = true;
    }
    if close {
        state.close_command_palette();
    }
}

/// The first-run tour card (UI_SPEC §10.1): a non-modal tier-3 card
/// anchored bottom-left over the viewport (never a `Window`, never
/// dimming or blocking editor input). Step titles/instructions are the
/// spec table's copy; progress reads `Step n of 8`. Next is enabled
/// only while the step's state predicate is true — it never advances
/// on its own authority — and Back revisits the previous instruction
/// parked against auto-advance. Esc (below every window/modal layer in
/// the §1.6 stack), the ×, and `Skip tour` all dismiss without
/// completing; Help → First-run tour restarts from step 1.
fn tour_card(root: &mut Ui, state: &mut EditorState) {
    if !state.tour.active {
        return;
    }
    let context = root.ctx().clone();
    let higher_open = window_above_simple_open(state)
        || state.show_welcome
        || state.show_templates
        || state.show_help
        || state.show_about;
    if consume_escape(&context, state, higher_open) {
        state.dismiss_tour();
        return;
    }
    let step = state.tour.step;
    let step_complete = state.current_tour_step_complete();
    let can_back = step.previous().is_some();
    // Bottom-left over the viewport rect (stale by one frame at most:
    // the viewport panels ran earlier this frame and set it).
    let viewport = state.viewport_rect;
    let card_pos = Pos2::new(
        viewport.min.x + 12.0,
        (viewport.max.y - 200.0).max(viewport.min.y + 12.0),
    );
    let mut back = false;
    let mut next = false;
    let mut skip = false;
    egui::Area::new(Id::unique("first-run-tour"))
        .fixed_pos(card_pos)
        .order(egui::Order::Middle)
        .show(root, |ui| {
            Frame::new()
                .fill(ui.visuals().window_fill)
                .stroke(ui.visuals().window_stroke())
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_width(320.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(step.title()).strong());
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if design::svg_icon_button(ui, "close", "Skip tour", false, true) {
                                skip = true;
                            }
                        });
                    });
                    ui.add(egui::Label::new(step.instruction()).wrap());
                    ui.label(
                        RichText::new(format!("Step {} of 8", step.index() + 1))
                            .weak()
                            .small(),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(can_back, egui::Button::new("Back"))
                            .on_hover_text("Previous step")
                            .clicked()
                        {
                            back = true;
                        }
                        if design::primary_button(ui, "Next", step_complete) {
                            next = true;
                        }
                        if ui
                            .link("Skip tour")
                            .on_hover_text("End the tour now; restart anytime from Help")
                            .clicked()
                        {
                            skip = true;
                        }
                    });
                    if !step_complete {
                        ui.label(
                            RichText::new(
                                "Do this step in the editor — the card never blocks input, and Next unlocks when it is done.",
                            )
                            .weak()
                            .small(),
                        );
                    }
                });
        });
    if skip {
        state.dismiss_tour();
    } else if back {
        state.tour_back();
    } else if next {
        state.advance_tour_step();
    }
}

/// Persistence key for the Welcome window's saved geometry
/// (UI_SPEC §1.3 `windowGeometry.welcome`).
const WELCOME_GEOMETRY_KEY: &str = "welcome";
/// Persistence key for the Templates window's saved geometry.
const TEMPLATES_GEOMETRY_KEY: &str = "templates";
/// Persistence key for the Quick Start window's saved geometry.
const QUICK_START_GEOMETRY_KEY: &str = "quickStart";
/// Persistence key for the About window's saved geometry.
const ABOUT_GEOMETRY_KEY: &str = "about";

fn welcome_window(context: &Context, state: &mut EditorState) {
    if !state.show_welcome {
        return;
    }
    // Esc stack (§1.6): Welcome sits below the palette, the modals,
    // Settings and the later-rendered simple windows; × and Esc take
    // the same dismiss path as the Close button (existing semantics).
    if consume_escape(
        context,
        state,
        window_above_simple_open(state)
            || state.show_templates
            || state.show_help
            || state.show_about,
    ) {
        state.dismiss_welcome();
        return;
    }
    let screen = context.viewport_rect();
    let min_size = vec2(360.0, 300.0);
    let placement = floating_window_placement(
        &state.preferences,
        WELCOME_GEOMETRY_KEY,
        vec2(440.0, 320.0),
        min_size,
        screen,
    );
    let mut window_open = true;
    let response = floating_window(
        context,
        "Welcome to CUBES",
        &mut window_open,
        placement,
        min_size,
        screen,
        |ui| {
            ui.set_width(ui.available_width().min(440.0));
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.heading("Make something in 3D");
                ui.label("Choose a starting point. Existing Vela projects open unchanged.");
            });
            ui.add_space(12.0);
            if ui.button("Create New Game").clicked() {
                state.dismiss_welcome();
                commands::execute(CommandRequest::new(CommandId::NewProject), state, ui.ctx());
            }
            if ui.button("Open Existing Project").clicked() {
                state.dismiss_welcome();
                commands::execute(CommandRequest::new(CommandId::OpenProject), state, ui.ctx());
            }
            if ui.button("Start From Template").clicked() {
                state.dismiss_welcome();
                state.show_templates = true;
            }
            if ui.button("Learn CUBES").clicked() {
                // §10.1: Learn CUBES launches the first-run tour (it
                // opened the Quick Start window before this slice).
                state.dismiss_welcome();
                state.start_tour();
            }
            ui.add_enabled(
                false,
                egui::Button::new("Browse Example Projects (planned)"),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Close").clicked() {
                    state.dismiss_welcome();
                }
                if ui.button("Don't show again").clicked() {
                    state.dismiss_welcome();
                }
            });
        },
    );
    record_floating_window_geometry(
        context,
        state,
        WELCOME_GEOMETRY_KEY,
        &response,
        min_size,
        screen,
    );
    if !window_open {
        state.dismiss_welcome();
    }
}

fn template_window(context: &Context, state: &mut EditorState) {
    if !state.show_templates {
        return;
    }
    if consume_escape(
        context,
        state,
        window_above_simple_open(state) || state.show_help || state.show_about,
    ) {
        state.show_templates = false;
        return;
    }
    let screen = context.viewport_rect();
    let min_size = vec2(440.0, 340.0);
    let placement = floating_window_placement(
        &state.preferences,
        TEMPLATES_GEOMETRY_KEY,
        vec2(560.0, 360.0),
        min_size,
        screen,
    );
    let mut window_open = true;
    let response = floating_window(
        context,
        "Start From Template",
        &mut window_open,
        placement,
        min_size,
        screen,
        |ui| {
            ui.set_width(ui.available_width().min(560.0));
            ui.label("Basic 3D Starter - camera, light, cube and ground");
            if ui.button("Use Basic 3D Starter").clicked() {
                commands::execute(
                    CommandRequest::new(CommandId::Basic3DStarter),
                    state,
                    ui.ctx(),
                );
            }
            ui.separator();
            ui.label("Planned templates:");
            for name in [
                "First-person",
                "Third-person",
                "Platformer",
                "Racing",
                "Puzzle",
                "Survival",
                "Exploration",
                "Top-down",
            ] {
                ui.add_enabled(false, egui::Button::new(format!("{name} (planned)")));
            }
            if ui.button("Close").clicked() {
                state.show_templates = false;
            }
        },
    );
    record_floating_window_geometry(
        context,
        state,
        TEMPLATES_GEOMETRY_KEY,
        &response,
        min_size,
        screen,
    );
    if !window_open {
        state.show_templates = false;
    }
}

fn help_window(context: &Context, state: &mut EditorState) {
    if !state.show_help {
        return;
    }
    if consume_escape(
        context,
        state,
        window_above_simple_open(state) || state.show_about,
    ) {
        state.show_help = false;
        return;
    }
    let screen = context.viewport_rect();
    let min_size = vec2(360.0, 260.0);
    let placement = floating_window_placement(
        &state.preferences,
        QUICK_START_GEOMETRY_KEY,
        vec2(460.0, 300.0),
        min_size,
        screen,
    );
    let mut window_open = true;
    let response = floating_window(
        context,
        "Quick start",
        &mut window_open,
        placement,
        min_size,
        screen,
        |ui| {
            ui.set_width(ui.available_width().min(460.0));
            ui.label("1. Create a project or open an existing one.");
            ui.label("2. Add a cube from the hierarchy Add menu.");
            ui.label("3. Click an object to select it, then edit it in the Inspector.");
            ui.label("4. Right-drag in the viewport to orbit, middle-drag to pan, scroll to zoom.");
            ui.label("5. Drag the coloured X, Y or Z gizmo arrow to move the selection.");
            ui.label("6. Press Play to preview, then Stop to restore the edited scene.");
            ui.label("7. Save with Ctrl+S or File > Save scene.");
            if ui.button("Close").clicked() {
                state.show_help = false;
            }
        },
    );
    record_floating_window_geometry(
        context,
        state,
        QUICK_START_GEOMETRY_KEY,
        &response,
        min_size,
        screen,
    );
    if !window_open {
        state.show_help = false;
    }
}

fn about_window(context: &Context, state: &mut EditorState) {
    if !state.show_about {
        return;
    }
    if consume_escape(context, state, window_above_simple_open(state)) {
        state.show_about = false;
        return;
    }
    let screen = context.viewport_rect();
    let min_size = vec2(320.0, 190.0);
    let placement = floating_window_placement(
        &state.preferences,
        ABOUT_GEOMETRY_KEY,
        vec2(360.0, 220.0),
        min_size,
        screen,
    );
    let mut window_open = true;
    let response = floating_window(
        context,
        "About CUBES",
        &mut window_open,
        placement,
        min_size,
        screen,
        |ui| {
            ui.set_width(ui.available_width().min(360.0));
            ui.heading("CUBES");
            ui.label("A lightweight, AI-native 3D creation platform.");
            ui.label("Version 0.1.0-dev");
            ui.label("Existing Vela projects and MCP integrations remain supported.");
            ui.label("Typefaces: Fira Sans and Fira Mono (SIL Open Font License 1.1).");
            if ui.button("Close").clicked() {
                state.show_about = false;
            }
        },
    );
    record_floating_window_geometry(
        context,
        state,
        ABOUT_GEOMETRY_KEY,
        &response,
        min_size,
        screen,
    );
    if !window_open {
        state.show_about = false;
    }
}

/// The generic confirm modal (UI_SPEC §1.2 table, §1.7): 420pt wide,
/// min 360pt, centred by default (never persisted), over the modal
/// backdrop, with Cancel plus the action's own verb as the primary
/// button. ×, Esc and Cancel all disarm without running the action;
/// the verb button runs it via `EditorState::confirm_pending`.
fn confirm_window(context: &Context, state: &mut EditorState) {
    let Some(confirm) = state.pending_confirm else {
        return;
    };
    if consume_escape(context, state, state.modal != EditorModal::None) {
        state.cancel_confirm();
        return;
    }
    let screen = context.viewport_rect();
    let mut window_open = true;
    let mut confirmed = false;
    let mut cancelled = false;
    modal_window(
        context,
        confirm.title,
        &mut window_open,
        ModalWindowSpec {
            default_size: vec2(420.0, 150.0),
            min_size: vec2(360.0, 140.0),
            screen,
            resizable: false,
        },
        |ui| {
            ui.set_width(ui.available_width().min(420.0));
            ui.label(confirm.message);
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if design::primary_button(ui, confirm.confirm_label, true) {
                    confirmed = true;
                }
                if ui.button("Cancel").clicked() {
                    cancelled = true;
                }
            });
        },
    );
    if confirmed {
        state.confirm_pending();
    } else if cancelled || !window_open {
        state.cancel_confirm();
    }
}

fn project_modal(context: &Context, state: &mut EditorState) {
    let title = match state.modal {
        EditorModal::NewProject => "New CUBES Project",
        EditorModal::OpenProject => "Open CUBES Project",
        EditorModal::None => return,
    };
    // True modal (UI_SPEC §1.2 rule 7): backdrop dim, editor input
    // blocked, centred default placement. Esc = Cancel; × = Cancel.
    if consume_escape(context, state, state.pending_confirm.is_some()) {
        state.modal = EditorModal::None;
        return;
    }
    let screen = context.viewport_rect();
    let mut window_open = true;
    modal_window(
        context,
        title,
        &mut window_open,
        ModalWindowSpec {
            default_size: vec2(480.0, 220.0),
            min_size: vec2(420.0, 190.0),
            screen,
            resizable: true,
        },
        |ui| {
            ui.set_width(ui.available_width().min(480.0));
            ui.label("Project directory");
            ui.text_edit_singleline(&mut state.modal_path);
            if matches!(state.modal, EditorModal::NewProject) {
                ui.label("Project name");
                ui.text_edit_singleline(&mut state.modal_name);
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let action = match state.modal {
                    EditorModal::NewProject => "Create",
                    EditorModal::OpenProject => "Open",
                    EditorModal::None => "",
                };
                if design::primary_button(ui, action, true) {
                    let path = std::path::PathBuf::from(&state.modal_path);
                    let name = state.modal_name.clone();
                    let result = match state.modal {
                        EditorModal::NewProject => state.create_project(&path, &name),
                        EditorModal::OpenProject => state.open_project(&path),
                        EditorModal::None => Ok(()),
                    };
                    if let Err(error) = result {
                        state.log(LogLevel::Error, error.to_string());
                    } else {
                        state.modal = EditorModal::None;
                    }
                }
                if ui.button("Cancel").clicked() {
                    state.modal = EditorModal::None;
                }
            });
        },
    );
    if !window_open {
        state.modal = EditorModal::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_keyboard_selection_skips_disabled_commands() {
        use egui::{Event, Key, Modifiers, RawInput};

        let context = Context::default();
        let mut state = EditorState::default();
        state.play_mode = PlayMode::Playing;
        state.open_command_palette();

        let output = context.run_ui(RawInput::default(), |_| {
            command_palette(&context, &mut state);
        });
        output.drop_without_applying_deltas();

        let palette = commands::palette_commands("");
        let initial = state.command_palette_selected;
        assert!(initial < palette.len());
        assert!((palette[initial].is_enabled)(&state));

        let mut input = RawInput::default();
        input.events.push(Event::Key {
            key: Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let output = context.run_ui(input, |_| {
            command_palette(&context, &mut state);
        });
        output.drop_without_applying_deltas();

        let next = state.command_palette_selected;
        assert!(next > initial);
        let palette = commands::palette_commands("");
        assert!((palette[next].is_enabled)(&state));
    }

    #[test]
    fn outliner_row_icons_follow_the_component_priority() {
        use vela_scene::Component;

        let mut state = EditorState::default();
        state.set_scene(vela_scene::Scene::default());
        let row_for = |state: &EditorState, id: vela_core::EntityId, is_group: bool| HierarchyRow {
            id,
            name: state
                .scene
                .entity(id)
                .map(|entity| entity.name.clone())
                .unwrap_or_default(),
            depth: 0,
            visible: true,
            locked: false,
            has_children: is_group,
            child_count: 0,
            is_group,
            expanded_effective: false,
        };
        let entity_with = |state: &mut EditorState,
                           name: &str,
                           components: Vec<Component>|
         -> vela_core::EntityId {
            let id = state.scene.create_entity(name);
            for component in components {
                state.scene.add_component(id, component).expect("component");
            }
            id
        };

        // (components, is_group row, expected icon id, expected label)
        let cases: Vec<(Vec<Component>, bool, &str, &str)> = vec![
            (
                vec![Component::Camera(vela_scene::CameraComponent::default())],
                false,
                "entity-camera",
                "Camera",
            ),
            (
                vec![Component::Light(vela_scene::LightComponent::default())],
                false,
                "entity-light",
                "Light",
            ),
            (
                vec![Component::AudioSource(
                    vela_scene::AudioSourceComponent::default(),
                )],
                false,
                "entity-audio",
                "AudioSource",
            ),
            (
                vec![Component::WaterVolume(
                    vela_scene::WaterVolumeComponent::default(),
                )],
                false,
                "water-wave",
                "Water",
            ),
            (
                vec![Component::Animation(
                    vela_scene::AnimationComponent::default(),
                )],
                false,
                "transport-loop",
                "Animation",
            ),
            (
                vec![Component::Particles(
                    vela_scene::ParticleEmitterComponent::default(),
                )],
                false,
                "entity-particles",
                "Particles",
            ),
            (
                vec![Component::Script(vela_scene::ScriptComponent {
                    path: "player.lua".to_owned(),
                    enabled: true,
                })],
                false,
                "entity-script",
                "Script",
            ),
            (
                vec![Component::Physics(vela_scene::PhysicsComponent::default())],
                false,
                "entity-physics",
                "Physics",
            ),
            (
                vec![Component::Material(vela_scene::MaterialComponent::default())],
                false,
                "material-layers",
                "Material",
            ),
            (
                vec![Component::Mesh(vela_scene::MeshComponent {
                    primitive: PrimitiveKind::Terrain,
                    ..vela_scene::MeshComponent::default()
                })],
                false,
                "entity-terrain",
                "Terrain",
            ),
            (
                vec![Component::Mesh(vela_scene::MeshComponent::default())],
                false,
                "entity-cube",
                "Mesh",
            ),
            (
                vec![Component::Mesh(vela_scene::MeshComponent {
                    primitive: PrimitiveKind::Sphere,
                    ..vela_scene::MeshComponent::default()
                })],
                false,
                "entity-sphere",
                "Mesh",
            ),
            (
                vec![Component::Mesh(vela_scene::MeshComponent {
                    primitive: PrimitiveKind::Plane,
                    ..vela_scene::MeshComponent::default()
                })],
                false,
                "entity-plane",
                "Mesh",
            ),
            (
                vec![Component::Mesh(vela_scene::MeshComponent {
                    primitive: PrimitiveKind::Cylinder,
                    ..vela_scene::MeshComponent::default()
                })],
                false,
                "entity-cylinder",
                "Mesh",
            ),
            // Mesh + Material: Material-only does not win over Mesh.
            (
                vec![
                    Component::Mesh(vela_scene::MeshComponent::default()),
                    Component::Material(vela_scene::MaterialComponent::default()),
                ],
                false,
                "entity-cube",
                "Mesh",
            ),
            // First priority match wins: Camera over Light.
            (
                vec![
                    Component::Camera(vela_scene::CameraComponent::default()),
                    Component::Light(vela_scene::LightComponent::default()),
                ],
                false,
                "entity-camera",
                "Camera",
            ),
            // Group-like parent (Transform only, with children set by caller).
            (vec![], true, "entity-group", "Group"),
            (vec![], false, "entity-empty", "Node"),
        ];

        for (index, (components, is_group, expected_icon, expected_label)) in
            cases.into_iter().enumerate()
        {
            let id = entity_with(&mut state, &format!("Case {index}"), components);
            let row = row_for(&state, id, is_group);
            assert_eq!(
                entity_row_icon_id(&state, &row),
                expected_icon,
                "case {index}"
            );
            assert_eq!(
                entity_row_kind(&state, &row).label(),
                expected_label,
                "case {index}"
            );
        }
    }

    #[test]
    fn outliner_search_expands_ancestors_temporarily_and_empty_means_empty() {
        let mut state = EditorState::default();
        state.set_scene(vela_scene::Scene::default());
        let village = state.scene.create_entity("Village");
        state
            .scene
            .create_entity_with_parent("Rock_1", village)
            .expect("child");
        state.scene.create_entity("Other");
        // Village starts collapsed (the default expanded set is empty).
        assert!(state.expanded_entities.is_empty());

        state.hierarchy_search = "rock".to_owned();
        let (rows, total, matches) = hierarchy_rows(&mut state);
        assert_eq!(matches, 1);
        assert_eq!(total, 2, "the match plus its temporarily expanded ancestor");
        assert!(
            rows.iter()
                .any(|row| row.id == village && row.expanded_effective)
        );
        assert!(
            state.expanded_entities.is_empty(),
            "searching must not mutate the stored expansion"
        );

        state.hierarchy_search = "zzz-no-match".to_owned();
        let (rows, total, matches) = hierarchy_rows(&mut state);
        assert_eq!(matches, 0);
        assert_eq!(
            total, 0,
            "a search with no matches shows no rows, not everything"
        );
        assert!(rows.is_empty());

        state.hierarchy_search.clear();
        let (rows, total, _) = hierarchy_rows(&mut state);
        assert_eq!(total, 2, "clearing the search restores the roots");
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn viewport_click_uses_the_press_origin() {
        let origin = Pos2::new(24.0, 36.0);
        assert_eq!(
            viewport_selection_target(Some((origin, false)), false),
            Some(origin)
        );
    }

    #[test]
    fn render_gallery_lists_images_sorted_with_dimensions() {
        let dir = std::env::temp_dir().join(format!("cubes-gallery-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        image::save_buffer(
            dir.join("b-second.png"),
            &[255, 0, 0, 255],
            1,
            1,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let pixels = vec![0_u8; 4 * 3 * 4];
        image::save_buffer(
            dir.join("a-first.png"),
            &pixels,
            4,
            3,
            image::ColorType::Rgba8,
        )
        .unwrap();
        std::fs::write(dir.join("notes.txt"), b"not an image").unwrap();

        let files = list_render_files(&dir);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "a-first.png");
        assert_eq!((files[0].width, files[0].height), (4, 3));
        assert_eq!(files[1].name, "b-second.png");
        assert!(files[0].bytes > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gallery_kind_chip_marks_cpu_proofs_honestly() {
        assert!(is_cpu_proof_name("proof-20250101-000000.png"));
        assert!(is_cpu_proof_name("landscape-proof.png"));
        assert!(!is_cpu_proof_name("screenshot.png"));
        assert_eq!(
            render_kind_label("proof-20250101-000000.png"),
            "terrain study — CPU proof"
        );
        assert_eq!(render_kind_label("screenshot.png"), "shot");
    }

    #[test]
    fn window_geometry_clamps_to_screen_and_keeps_title_bar_visible() {
        let screen = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1920.0, 1080.0));
        let min = vec2(640.0, 420.0);

        let (_, size) =
            clamp_window_geometry(Pos2::new(0.0, 0.0), vec2(4000.0, 3000.0), screen, min);
        assert_eq!(size, vec2(1920.0 * 0.92, 1080.0 * 0.86));

        let (_, size) = clamp_window_geometry(Pos2::new(0.0, 0.0), vec2(100.0, 100.0), screen, min);
        assert_eq!(size, min);

        let (pos, size) =
            clamp_window_geometry(Pos2::new(5000.0, 5000.0), vec2(880.0, 600.0), screen, min);
        assert_eq!(size, vec2(880.0, 600.0));
        assert_eq!(pos, Pos2::new(1920.0 - 48.0, 1080.0 - 48.0));

        let (pos, _) =
            clamp_window_geometry(Pos2::new(-5000.0, -500.0), vec2(880.0, 600.0), screen, min);
        assert_eq!(pos, Pos2::new(-880.0 + 48.0, 0.0));

        let (pos, size) =
            clamp_window_geometry(Pos2::new(100.0, 50.0), vec2(880.0, 600.0), screen, min);
        assert_eq!(pos, Pos2::new(100.0, 50.0));
        assert_eq!(size, vec2(880.0, 600.0));

        let (pos, size) = clamp_window_geometry(
            Pos2::new(f32::NAN, f32::INFINITY),
            vec2(880.0, 600.0),
            screen,
            min,
        );
        assert!(pos.x.is_finite() && pos.y.is_finite());
        assert!(size.x.is_finite() && size.y.is_finite());
    }

    #[test]
    fn window_geometry_max_wins_on_tiny_screens() {
        // 640x360pt workspace (200% scale on 1280x720): the 92%x86% cap is
        // below the 640x420 minimum, and the window must still fit.
        let screen = Rect::from_min_max(Pos2::ZERO, Pos2::new(640.0, 360.0));
        let (_, size) =
            clamp_window_geometry(Pos2::ZERO, vec2(880.0, 600.0), screen, vec2(640.0, 420.0));
        assert_eq!(size, vec2(640.0 * 0.92, 360.0 * 0.86));
    }

    #[test]
    fn floating_window_placement_centres_default_and_restores_stored() {
        let screen = Rect::from_min_max(Pos2::ZERO, Pos2::new(1920.0, 1080.0));
        let preferences = EditorPreferences::default();
        let (pos, size) = floating_window_placement(
            &preferences,
            "editorSettings",
            vec2(880.0, 600.0),
            vec2(640.0, 420.0),
            screen,
        );
        assert_eq!(size, vec2(880.0, 600.0));
        assert_eq!(pos, Pos2::new(1920.0 / 2.0 - 440.0, 1080.0 / 2.0 - 300.0));

        let mut preferences = EditorPreferences::default();
        preferences.window_geometry.insert(
            "editorSettings".to_owned(),
            WindowGeometry {
                pos: [100.0, 80.0],
                size: [700.0, 500.0],
            },
        );
        let (pos, size) = floating_window_placement(
            &preferences,
            "editorSettings",
            vec2(880.0, 600.0),
            vec2(640.0, 420.0),
            screen,
        );
        assert_eq!(pos, Pos2::new(100.0, 80.0));
        assert_eq!(size, vec2(700.0, 500.0));

        // Saved on a bigger monitor: must come back on-screen here.
        preferences.window_geometry.insert(
            "editorSettings".to_owned(),
            WindowGeometry {
                pos: [99_999.0, 99_999.0],
                size: [880.0, 600.0],
            },
        );
        let (pos, _) = floating_window_placement(
            &preferences,
            "editorSettings",
            vec2(880.0, 600.0),
            vec2(640.0, 420.0),
            screen,
        );
        assert_eq!(pos, Pos2::new(1920.0 - 48.0, 1080.0 - 48.0));
    }

    #[test]
    fn centred_window_placement_is_the_modal_default() {
        // Modals open centred at their clamped default size and are
        // never persisted (UI_SPEC §1.2 rule 7, §1.3): the placement
        // is a pure function of the defaults and the screen.
        let screen = Rect::from_min_max(Pos2::ZERO, Pos2::new(1920.0, 1080.0));
        let (pos, size) = centred_window_placement(vec2(480.0, 220.0), vec2(420.0, 190.0), screen);
        assert_eq!(size, vec2(480.0, 220.0));
        assert_eq!(pos, Pos2::new(1920.0 / 2.0 - 240.0, 1080.0 / 2.0 - 110.0));

        // Tiny screens cap at 92%×86% even for oversized defaults;
        // defaults already under the cap pass through unchanged.
        let tiny = Rect::from_min_max(Pos2::ZERO, Pos2::new(640.0, 360.0));
        let (_, size) = centred_window_placement(vec2(480.0, 220.0), vec2(420.0, 190.0), tiny);
        assert_eq!(size, vec2(480.0, 220.0));
        let (_, size) = centred_window_placement(vec2(900.0, 600.0), vec2(420.0, 190.0), tiny);
        assert_eq!(size, vec2(640.0 * 0.92, 360.0 * 0.86));
    }

    #[test]
    fn store_window_geometry_ignores_sub_point_jitter() {
        let mut geometry = BTreeMap::new();
        assert!(store_window_geometry(
            &mut geometry,
            "editorSettings",
            Pos2::new(10.0, 10.0),
            vec2(880.0, 600.0),
        ));
        assert!(!store_window_geometry(
            &mut geometry,
            "editorSettings",
            Pos2::new(10.2, 10.1),
            vec2(880.2, 599.8),
        ));
        assert!(store_window_geometry(
            &mut geometry,
            "editorSettings",
            Pos2::new(50.0, 10.0),
            vec2(880.0, 600.0),
        ));
    }

    #[test]
    fn settings_dirty_ignores_window_geometry_only() {
        let applied = EditorPreferences::default();
        let mut draft = applied.clone();
        draft.window_geometry.insert(
            "editorSettings".to_owned(),
            WindowGeometry {
                pos: [1.0, 2.0],
                size: [880.0, 600.0],
            },
        );
        assert!(!settings_draft_is_dirty(
            &draft, &applied, &None, &None, &None, &None
        ));

        draft.dark_theme = false;
        assert!(settings_draft_is_dirty(
            &draft, &applied, &None, &None, &None, &None
        ));

        let mut beginner = applied.clone();
        beginner.beginner_mode = false;
        assert!(settings_draft_is_dirty(
            &beginner, &applied, &None, &None, &None, &None
        ));

        let project_render = RenderSettings::default();
        assert!(!settings_draft_is_dirty(
            &applied,
            &applied,
            &Some(project_render.clone()),
            &Some(project_render.clone()),
            &None,
            &None
        ));
        let mut render = project_render.clone();
        render.vsync = false;
        assert!(settings_draft_is_dirty(
            &applied,
            &applied,
            &Some(render),
            &Some(project_render),
            &None,
            &None
        ));

        let project_input = InputMap::default();
        assert!(!settings_draft_is_dirty(
            &applied,
            &applied,
            &None,
            &None,
            &Some(project_input.clone()),
            &Some(project_input.clone())
        ));
        let mut input = project_input.clone();
        if !input.actions.is_empty() {
            input.actions.remove(0);
            assert!(settings_draft_is_dirty(
                &applied,
                &applied,
                &None,
                &None,
                &Some(input),
                &Some(project_input)
            ));
        }
    }

    #[test]
    fn unmatched_arrangement_has_no_named_workspace() {
        let mut state = EditorState::default();
        assert_eq!(current_workspace(&state), Some(Workspace::Studio));
        state.set_inspector_tab(InspectorDockTab::World);
        state.set_bottom_tab(BottomDockTab::Script);
        // No named workspace matches: workspace_tabs shows the Custom pill.
        assert_eq!(current_workspace(&state), None);
        state.set_inspector_tab(InspectorDockTab::Object);
        assert_eq!(current_workspace(&state), Some(Workspace::GameStudio));
    }

    /// One frame of the real editor UI with synthetic input, for the
    /// interaction tests below. egui takes the modifier state from
    /// `ModifiersChanged` events (a key event's modifiers are metadata), so
    /// `key_events` sends the state first - exactly what winit does.
    fn editor_frame(context: &egui::Context, state: &mut EditorState, events: Vec<egui::Event>) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            focused: true,
            events,
            ..Default::default()
        };
        let mut output = context.run_ui(input, |root| super::show(root, state));
        output.textures_delta.clear();
    }

    fn key_events(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            },
        ]
    }

    /// A settled editor: two frames with no input, as the layout needs one
    /// pass to place its widgets.
    fn settled_editor(context: &egui::Context, state: &mut EditorState) {
        editor_frame(context, state, Vec::new());
        editor_frame(context, state, Vec::new());
    }

    #[test]
    fn the_command_palette_opens_and_closes_from_the_keyboard() {
        // The real editor UI driven by real input events: the palette is the
        // keyboard's entry to every command, so its open/close round trip is
        // the smallest meaningful interaction test of the live window.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        settled_editor(&context, &mut state);
        assert!(!state.command_palette_open);
        // A real Ctrl press is both `ctrl` and `command` on Windows.
        let control = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::K, true, control),
        );
        assert!(state.command_palette_open, "Ctrl+K opens the palette");
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::K, false, control),
        );
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::Escape, true, egui::Modifiers::NONE),
        );
        assert!(!state.command_palette_open, "Esc closes it");
    }

    /// The screen position of a world point in the viewport (the same
    /// projection the editor camera uses).
    fn project_world_point(state: &EditorState, point: Vec3, viewport: egui::Rect) -> egui::Pos2 {
        let camera = state.editor_camera();
        let clip = camera.view_projection(viewport.width() / viewport.height()) * point.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        egui::Pos2::new(
            viewport.min.x + (ndc.x + 1.0) * 0.5 * viewport.width(),
            viewport.min.y + (1.0 - ndc.y) * 0.5 * viewport.height(),
        )
    }

    /// The starter scene's cube entity.
    fn starter_cube(state: &EditorState) -> vela_core::EntityId {
        state
            .scene
            .entities
            .values()
            .find(|entity| {
                matches!(
                    entity.components.get(&ComponentKind::Mesh),
                    Some(vela_scene::Component::Mesh(mesh))
                        if mesh.primitive == vela_scene::PrimitiveKind::Cube
                )
            })
            .map(|entity| entity.id)
            .expect("the starter scene has a cube")
    }
    #[test]
    fn dragging_the_bottom_splitter_resizes_the_dock() {
        // A pointer-driven panel action on real chrome: the splitter between
        // the viewport and the bottom dock, at a position derived from the
        // recorded layout, not guessed pixels.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        state.show_welcome = false;
        state.preferences.show_bottom_panel = true;
        settled_editor(&context, &mut state);
        let before = state.preferences.layout.bottom_height;
        // The splitter is the bottom dock's top edge, which sits directly
        // under the centre viewport (the dock lives in the column between
        // the hierarchy and the Inspector): derive the grab point from the
        // viewport rect this frame instead of guessing chrome heights.
        let viewport = state.viewport_rect;
        let grab = egui::pos2(viewport.center().x, viewport.bottom() + 4.0);
        let target = grab - egui::vec2(0.0, 60.0);
        editor_frame(&context, &mut state, vec![egui::Event::PointerMoved(grab)]);
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: grab,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerMoved(target)],
        );
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: target,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let after = state.preferences.layout.bottom_height;
        // At 1280x800 the viewport-share cap leaves the default 270pt dock
        // only ~22pt of headroom (40% of the 730pt workspace = 292pt), so a
        // 60pt drag grows the dock up to the cap and records that growth.
        let cap = (800.0 - APP_BAR_HEIGHT_PT - STATUS_BAR_HEIGHT_PT)
            * (1.0 - VIEWPORT_MIN_SHARE_OF_WORKSPACE);
        assert!(after > before + 10.0, "the dock grew: {before} -> {after}");
        assert!(
            after <= cap + 0.01,
            "the recorded drag respects the cap: {after} <= {cap}"
        );
    }

    #[test]
    fn dragging_in_the_viewport_orbits_the_camera() {
        // A pointer-driven panel action: a right-button drag inside the
        // viewport must move the editor camera.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        state.show_welcome = false;
        settled_editor(&context, &mut state);
        let viewport = state.viewport_rect;
        let centre = viewport.center();
        let before = state.editor_camera().position;
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerMoved(centre)],
        );
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: centre,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerMoved(centre + egui::vec2(120.0, 40.0))],
        );
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: centre + egui::vec2(120.0, 40.0),
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let after = state.editor_camera().position;
        assert!(
            (after - before).length() > 0.5,
            "the camera orbited: {before:?} -> {after:?}"
        );
    }

    #[test]
    fn a_click_in_the_viewport_selects_the_entity_under_it() {
        // Pointer-driven interaction through the real UI: click where the
        // starter cube projects, and the release picks it.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        state.show_welcome = false;
        settled_editor(&context, &mut state);
        let cube = starter_cube(&state);
        assert!(state.selected.is_none());
        let viewport = state.viewport_rect;
        let pointer = project_world_point(&state, Vec3::new(0.0, 0.5, 0.0), viewport);
        assert!(viewport.contains(pointer), "the cube projects into view");
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerMoved(pointer)],
        );
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: pointer,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: pointer,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(state.selected, Some(cube), "the click selected the cube");
    }

    #[test]
    fn a_typed_command_runs_from_the_palette() {
        // Ctrl+K, type "settings", Enter: the palette is the keyboard's way
        // to every command, so this closes the loop from key to action.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        settled_editor(&context, &mut state);
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::K, true, egui::Modifiers::COMMAND),
        );
        assert!(state.command_palette_open);
        editor_frame(
            &context,
            &mut state,
            vec![egui::Event::Text("settings".to_owned())],
        );
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::Enter, true, egui::Modifiers::NONE),
        );
        // Either Settings command opens the Settings window.
        assert!(
            state.settings_draft.is_some(),
            "Enter ran the matching command"
        );
    }

    #[test]
    fn undo_runs_from_the_keyboard() {
        // An edit made through the state, then Ctrl+Z dispatched by the real
        // UI's shortcut handler.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        settled_editor(&context, &mut state);
        let before = state.scene.entities.len();
        state.add_entity(crate::state::NewEntityKind::Cube);
        assert_eq!(state.scene.entities.len(), before + 1);
        let control = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::Z, true, control),
        );
        assert_eq!(
            state.scene.entities.len(),
            before,
            "Ctrl+Z undid the added cube"
        );
        // Ctrl+Shift+Z redoes it.
        let redo = egui::Modifiers {
            ctrl: true,
            command: true,
            shift: true,
            ..Default::default()
        };
        editor_frame(&context, &mut state, key_events(egui::Key::Z, true, redo));
        assert_eq!(
            state.scene.entities.len(),
            before + 1,
            "Ctrl+Shift+Z redid it"
        );
    }

    #[test]
    fn delete_removes_the_selected_entity_from_the_keyboard() {
        // Selection made through the state, removal by the Delete shortcut
        // dispatched by the real UI.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        settled_editor(&context, &mut state);
        let doomed = state.scene.create_entity("Doomed".to_owned());
        state.select_only(doomed);
        assert!(state.scene.entity(doomed).is_ok());
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::Delete, true, egui::Modifiers::NONE),
        );
        assert!(
            state.scene.entity(doomed).is_err(),
            "Delete removed the selected entity"
        );
    }

    #[test]
    fn duplicate_copies_the_selected_entity_from_the_keyboard() {
        let context = egui::Context::default();
        let mut state = EditorState::default();
        settled_editor(&context, &mut state);
        let original = state.scene.create_entity("Original".to_owned());
        state.select_only(original);
        let before = state.scene.entities.len();
        let control = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::D, true, control),
        );
        assert_eq!(state.scene.entities.len(), before + 1, "Ctrl+D duplicated");
        assert!(state.scene.entity(original).is_ok(), "the original stays");
    }

    #[test]
    fn play_mode_starts_and_stops_from_the_keyboard() {
        // F6 plays, F8 stops - through the same real UI and command dispatch.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        settled_editor(&context, &mut state);
        assert_eq!(state.play_mode, PlayMode::Editing);
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::F6, true, egui::Modifiers::NONE),
        );
        assert_eq!(state.play_mode, PlayMode::Playing, "F6 starts play mode");
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::F6, false, egui::Modifiers::NONE),
        );
        editor_frame(
            &context,
            &mut state,
            key_events(egui::Key::F8, true, egui::Modifiers::NONE),
        );
        assert_eq!(state.play_mode, PlayMode::Editing, "F8 stops it");
    }

    #[test]
    fn viewport_drag_and_gizmo_clicks_do_not_change_selection() {
        let origin = Pos2::new(24.0, 36.0);
        assert_eq!(viewport_selection_target(Some((origin, true)), false), None);
        assert_eq!(viewport_selection_target(Some((origin, false)), true), None);
    }

    #[test]
    fn workspace_pills_add_custom_only_when_unmatched() {
        assert_eq!(
            workspace_pills(Some(Workspace::Studio)),
            [
                WorkspacePill::Named(Workspace::Studio),
                WorkspacePill::Named(Workspace::WorldLab),
                WorkspacePill::Named(Workspace::RenderLab),
                WorkspacePill::Named(Workspace::GameStudio),
            ]
        );
        let custom = workspace_pills(None);
        assert_eq!(custom.len(), 5);
        assert_eq!(custom.last(), Some(&WorkspacePill::Custom));
    }

    /// Synthetic top-bar metrics at 100% scale: identity 110, project 130
    /// (floor 72), menus 300, toggles 60 labelled / 34 icon-only, pills 330
    /// or one `Workspace` menu 100, transport 126 labelled / 80 icon-only,
    /// right cluster 160, item gap 6. Full bar = 1216pt.
    fn bar_metrics() -> TopBarMetrics {
        TopBarMetrics {
            identity_pt: 110.0,
            project_full_pt: 130.0,
            dirty_extra_pt: 0.0,
            menus_pt: 300.0,
            toggles_labelled_pt: 60.0,
            toggles_icon_pt: 34.0,
            pills_pt: 330.0,
            workspace_menu_pt: 100.0,
            transport_labelled_pt: 126.0,
            transport_icon_pt: 80.0,
            right_cluster_pt: 160.0,
            spacing: 6.0,
        }
    }

    #[test]
    fn single_row_top_bar_fits_everything_when_wide() {
        let m = bar_metrics();
        let wide = top_bar_plan(1920.0, &m);
        assert_eq!(wide.project_width_pt, 130.0);
        assert!(wide.show_project_label && wide.show_menus);
        assert_eq!(wide.middle, TopBarMiddle::Pills);
        assert!(wide.play_labelled);
        assert!(!wide.toggles_icon_only);
        // Exactly the full width (1216pt) still fits everything.
        assert_eq!(top_bar_plan(1216.0, &m), wide);
    }

    #[test]
    fn single_row_top_bar_degrades_in_priority_order() {
        let m = bar_metrics();
        // One point under the full width: the project name truncates first.
        let truncated = top_bar_plan(1215.0, &m);
        assert_eq!(truncated.project_width_pt, 129.0);
        assert!(truncated.show_project_label && truncated.show_menus);
        assert_eq!(truncated.middle, TopBarMiddle::Pills);
        assert!(truncated.play_labelled);
        // At the 72pt floor the name still shows...
        assert_eq!(top_bar_plan(1158.0, &m).project_width_pt, 72.0);
        // ...and one point under it Play goes icon-only (still with Pills).
        let icon_play = top_bar_plan(1157.0, &m);
        assert!(!icon_play.play_labelled);
        assert_eq!(icon_play.middle, TopBarMiddle::Pills);
        assert!(icon_play.show_menus);
        assert_eq!(icon_play.project_width_pt, 72.0);
        // Under 1112pt the workspace pills collapse into one menu.
        let menu = top_bar_plan(1000.0, &m);
        assert_eq!(menu.middle, TopBarMiddle::Menu);
        assert!(!menu.play_labelled && menu.show_menus);
        // Under 882pt the overlay toggles shrink to icons.
        let icons = top_bar_plan(860.0, &m);
        assert!(icons.toggles_icon_only);
        assert_eq!(icons.middle, TopBarMiddle::Menu);
        // Under 856pt the workspace strip hides entirely.
        let no_middle = top_bar_plan(800.0, &m);
        assert_eq!(no_middle.middle, TopBarMiddle::Hidden);
        assert!(no_middle.show_menus && no_middle.toggles_icon_only);
        // Under 756pt the menus go (the palette still reaches every command).
        let no_menus = top_bar_plan(600.0, &m);
        assert!(!no_menus.show_menus);
        assert!(no_menus.show_project_label);
        // Last resort: the project label hides too.
        let extreme = top_bar_plan(400.0, &m);
        assert!(!extreme.show_project_label);
        assert!(!extreme.show_menus);
        assert_eq!(extreme.project_width_pt, m.dirty_extra_pt);
        // NaN/zero widths fall back to the wide layout rather than panicking.
        assert_eq!(top_bar_plan(f32::NAN, &m), top_bar_plan(1920.0, &m));
    }

    #[test]
    fn bottom_tab_row_mode_prefers_icons_then_text_then_wrap() {
        assert_eq!(
            bottom_tab_row_mode(400.0, 380.0, 300.0),
            BottomTabRowMode::Icons
        );
        assert_eq!(
            bottom_tab_row_mode(350.0, 380.0, 300.0),
            BottomTabRowMode::TextOnly
        );
        assert_eq!(
            bottom_tab_row_mode(250.0, 380.0, 300.0),
            BottomTabRowMode::Wrapped
        );
        // Exactly on the boundary the wider mode still fits.
        assert_eq!(
            bottom_tab_row_mode(380.0, 380.0, 300.0),
            BottomTabRowMode::Icons
        );
        // Nonsense widths fall back to the richest mode.
        assert_eq!(
            bottom_tab_row_mode(f32::NAN, 380.0, 300.0),
            BottomTabRowMode::Icons
        );
    }

    #[test]
    fn bottom_tab_strip_fits_the_1280x720_dock_width() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let labels: [(&str, &str); 8] = [
            ("folder", "Assets"),
            ("ai-activity", "Console"),
            ("render-timer", "Profiler"),
            ("transport-loop", "Animation"),
            ("entity-script", "Script"),
            ("ai-power", "Debugger"),
            ("render-gallery", "Renders"),
            ("entity-terrain", "Terrain"),
        ];
        let mut icon_row = 0.0;
        let mut text_row = 0.0;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                crate::design::apply(ui.ctx(), true, false);
                icon_row = labels
                    .iter()
                    .map(|(icon, label)| crate::design::dock_tab_width(ui, Some(icon), label))
                    .sum::<f32>()
                    + 3.0 * 7.0;
                text_row = labels
                    .iter()
                    .map(|(_, label)| crate::design::dock_tab_width_small(ui, None, label))
                    .sum::<f32>()
                    + 3.0 * 7.0;
            });
            output.textures_delta.clear();
        }
        // 1280x720: the dock sits between the 270pt hierarchy and the 320pt
        // Inspector (611pt outer); the glass card padding leaves 583pt and
        // the close-button reserve 32pt, so 551pt remain for the tabs.
        let available = 551.0;
        let mode = bottom_tab_row_mode(available, icon_row, text_row);
        assert_ne!(
            mode,
            BottomTabRowMode::Wrapped,
            "the eight tabs must fit on one row (icon row {icon_row}pt, compact text row {text_row}pt)"
        );
        assert_eq!(mode, BottomTabRowMode::TextOnly);
        assert!(text_row <= available, "compact text row fits: {text_row}pt");
    }

    #[test]
    fn only_a_real_resize_is_recorded() {
        // A plain click leaves the panel at the width the layout drove.
        assert!(!is_panel_resize(320.0, 320.0));
        // Sub-pixel jitter from egui's layout is not a drag.
        assert!(!is_panel_resize(321.0, 320.0));
        // A drag moves the panel away from the driven width, either way.
        assert!(is_panel_resize(400.0, 320.0));
        assert!(is_panel_resize(250.0, 320.0));
        // Nonsense and unusably small widths are refused.
        assert!(!is_panel_resize(f32::NAN, 320.0));
        assert!(!is_panel_resize(f32::INFINITY, 320.0));
        assert!(!is_panel_resize(60.0, 320.0));
    }

    #[test]
    fn effective_dock_layout_follows_the_spec_breakpoints() {
        // Stored defaults: hierarchy 270, inspector 320, bottom 190.
        let at = |width: f32, height: f32| {
            effective_dock_layout(true, true, true, 270.0, 320.0, 190.0, width, height, 72.0)
        };
        // ≥1280pt: everything as stored.
        let wide = at(1920.0, 1080.0);
        assert!(wide.show_hierarchy && wide.show_inspector && wide.show_bottom);
        assert_eq!(wide.hierarchy_width, 270.0);
        assert_eq!(wide.inspector_width, 320.0);
        assert_eq!(wide.bottom_height, 190.0);
        assert!(!wide.hierarchy_clamped && !wide.inspector_clamped && !wide.bottom_clamped);
        assert!(!wide.minimal_mode);
        // 900–1280pt: bottom capped at 160 (§2.2); viewport keeps 40%:
        // budget 1100-72-440=588 < 270+320, so hierarchy shrinks first.
        let mid = at(1100.0, 650.0);
        assert!(mid.show_hierarchy && mid.show_inspector && mid.show_bottom);
        assert_eq!(mid.bottom_height, 160.0);
        assert!(mid.bottom_clamped);
        assert_eq!(mid.hierarchy_width, 268.0);
        assert_eq!(mid.inspector_width, 320.0);
        assert!(mid.hierarchy_clamped && !mid.inspector_clamped);
        // 640–900pt: hierarchy effectively hidden (overlay available),
        // inspector shown. At 500pt height the workspace is 430pt, so the
        // 40% viewport-share cap limits the bottom dock to 172pt.
        let narrow = at(800.0, 500.0);
        assert!(!narrow.show_hierarchy && narrow.hierarchy_overlay_available);
        assert!(narrow.show_inspector);
        assert!(narrow.show_bottom);
        assert_eq!(
            narrow.bottom_height,
            (500.0 - APP_BAR_HEIGHT_PT - STATUS_BAR_HEIGHT_PT)
                * (1.0 - VIEWPORT_MIN_SHARE_OF_WORKSPACE)
        );
        assert!(narrow.bottom_clamped);
        // Height <480pt: bottom content hides (tab-bar-only), docked
        // side panels per their width bands.
        let short = at(700.0, 400.0);
        assert!(short.bottom_tab_bar_only);
        assert_eq!(short.bottom_height, BOTTOM_TAB_BAR_HEIGHT_PT);
        assert!(short.bottom_clamped);
        assert!(short.show_inspector);
        // <640pt minimal mode: viewport + app bar + status bar only,
        // all three panels reachable as app-bar overlays.
        let minimal = at(600.0, 400.0);
        assert!(minimal.minimal_mode);
        assert!(!minimal.show_hierarchy && !minimal.show_inspector && !minimal.show_bottom);
        assert!(minimal.hierarchy_overlay_available);
        assert!(minimal.inspector_overlay_available);
        assert!(minimal.bottom_overlay_available);
        // Stored-hidden panels stay hidden at every width.
        let hidden = effective_dock_layout(
            false, false, false, 270.0, 320.0, 190.0, 1920.0, 1080.0, 72.0,
        );
        assert!(!hidden.show_hierarchy && !hidden.show_inspector && !hidden.show_bottom);
    }

    #[test]
    fn effective_dock_layout_enforces_floors_and_restores_stored_widths() {
        // §2.2 band floor: a stored 150pt hierarchy is enforced to 232pt
        // (clamped, so the stored value is never overwritten).
        let floored =
            effective_dock_layout(true, true, true, 150.0, 320.0, 190.0, 1100.0, 650.0, 72.0);
        assert_eq!(floored.hierarchy_width, 232.0);
        assert!(floored.hierarchy_clamped);
        // §2.1 display clamp: a stored 700pt inspector shows at 480pt
        // even on a huge screen, still without touching storage.
        let capped =
            effective_dock_layout(true, true, true, 270.0, 700.0, 190.0, 2560.0, 1440.0, 72.0);
        assert_eq!(capped.inspector_width, 480.0);
        assert!(capped.inspector_clamped);
        // Resize-up restores: the same stored widths at a wide size come
        // back untouched (the function is pure — clamping never mutates).
        let restored =
            effective_dock_layout(true, true, true, 150.0, 700.0, 190.0, 2560.0, 1440.0, 52.0);
        assert_eq!(restored.hierarchy_width, 150.0);
        assert!(!restored.hierarchy_clamped);
    }

    #[test]
    fn bottom_dock_never_takes_more_than_forty_percent_of_the_workspace() {
        // A stored 367pt dock from a tall window, shown at 1280x720: the
        // viewport-share cap limits it to 40% of the 650pt workspace.
        let at_720 =
            effective_dock_layout(true, true, true, 270.0, 320.0, 367.0, 1280.0, 720.0, 72.0);
        let workspace = 720.0 - APP_BAR_HEIGHT_PT - STATUS_BAR_HEIGHT_PT;
        assert!(
            (workspace - 650.0).abs() < 0.01,
            "top bar 46 + status bar 24"
        );
        assert!((at_720.bottom_height - workspace * 0.4).abs() < 0.01);
        assert!(at_720.bottom_clamped, "the clamp never rewrites storage");
        assert!(at_720.bottom_height < workspace * 0.5);
        assert!((at_720.bottom_max_height - at_720.bottom_height).abs() < 0.01);
        // The same stored height fits under the cap on a 1080p window.
        let at_1080 =
            effective_dock_layout(true, true, true, 270.0, 320.0, 367.0, 1920.0, 1080.0, 72.0);
        assert_eq!(at_1080.bottom_height, 367.0);
        assert!(!at_1080.bottom_clamped);
        assert!(at_1080.bottom_max_height >= 367.0);
        // A modest stored height is untouched at 720p.
        let small =
            effective_dock_layout(true, true, true, 270.0, 320.0, 190.0, 1280.0, 720.0, 72.0);
        assert_eq!(small.bottom_height, 190.0);
        assert!(!small.bottom_clamped);
    }

    fn cached_file(path: &str, kind: vela_assets::AssetKind, size: u64) -> vela_assets::FileCache {
        vela_assets::FileCache {
            path: path.to_owned(),
            uid: format!("uid:{path}"),
            kind,
            modified_time: 1_700_000_000,
            size,
            checksum: String::new(),
            dependencies: Vec::new(),
            import_valid: false,
            imported_paths: Vec::new(),
        }
    }

    fn cached_directory(
        path: &str,
        files: Vec<vela_assets::FileCache>,
        dirs: Vec<vela_assets::DirectoryCache>,
    ) -> vela_assets::DirectoryCache {
        let mut directory = vela_assets::DirectoryCache {
            path: path.to_owned(),
            ..Default::default()
        };
        for file in files {
            let name = file.path.rsplit('/').next().unwrap().to_owned();
            directory.files.insert(name, file);
        }
        for child in dirs {
            let name = child.path.rsplit('/').next().unwrap().to_owned();
            directory.dirs.insert(name, child);
        }
        directory
    }

    /// A tiny synthetic project: root scene, `assets/` with two PNGs and a
    /// GLB model, and `assets/audio/` with one WAV.
    fn sample_asset_cache() -> vela_assets::FileSystemCache {
        use vela_assets::AssetKind;
        let audio = cached_directory(
            "assets/audio",
            vec![cached_file("assets/audio/bell.wav", AssetKind::Audio, 500)],
            vec![],
        );
        let assets = cached_directory(
            "assets",
            vec![
                cached_file("assets/logo_large.png", AssetKind::Texture, 4000),
                cached_file("assets/icon.png", AssetKind::Texture, 120),
                cached_file("assets/hero.glb", AssetKind::Model, 9000),
            ],
            vec![audio],
        );
        let root = cached_directory(
            "",
            vec![cached_file("main.velascene", AssetKind::Scene, 800)],
            vec![assets],
        );
        let assets_dir = root.dirs.get("assets").unwrap().clone();
        let audio_dir = assets_dir.dirs.get("audio").unwrap().clone();
        let mut cache = vela_assets::FileSystemCache::default();
        cache.directories.insert(String::new(), root);
        cache.directories.insert("assets".to_owned(), assets_dir);
        cache
            .directories
            .insert("assets/audio".to_owned(), audio_dir);
        cache
    }

    #[test]
    fn asset_browser_lists_folders_then_sorted_files_in_the_current_folder() {
        use vela_assets::AssetKind;
        let cache = sample_asset_cache();
        let names = |view: &AssetView| -> Vec<String> {
            view.entries
                .iter()
                .map(|entry| match entry {
                    AssetEntry::Folder { name, .. } => format!("[{name}]"),
                    AssetEntry::File(file) => file.name.clone(),
                })
                .collect()
        };
        // Root: the folder comes first, then the scene file.
        let root = collect_asset_entries(&cache, "", "", AssetKindFilter::All, AssetSort::NameAsc);
        assert_eq!(names(&root), ["[assets]", "main.velascene"]);
        assert_eq!(root.total_files, 7);
        assert_eq!(root.ordered_files, ["main.velascene"]);
        match &root.entries[0] {
            AssetEntry::Folder { path, items, .. } => {
                assert_eq!(path, "assets");
                assert_eq!(*items, 5);
            }
            other => panic!("expected the folder first, got {other:?}"),
        }
        // Inside assets: sub-folder first, then files by name.
        let assets = collect_asset_entries(
            &cache,
            "assets",
            "",
            AssetKindFilter::All,
            AssetSort::NameAsc,
        );
        assert_eq!(
            names(&assets),
            ["[audio]", "hero.glb", "icon.png", "logo_large.png"]
        );
        assert_eq!(
            assets.ordered_files,
            [
                "assets/hero.glb",
                "assets/icon.png",
                "assets/logo_large.png"
            ]
        );
        // Size (largest first): folders stay first, files sort by size.
        let by_size = collect_asset_entries(
            &cache,
            "assets",
            "",
            AssetKindFilter::All,
            AssetSort::SizeDesc,
        );
        assert_eq!(
            names(&by_size),
            ["[audio]", "hero.glb", "logo_large.png", "icon.png"]
        );
        // Name (Z–A) reverses both folders and files.
        let reversed = collect_asset_entries(
            &cache,
            "assets",
            "",
            AssetKindFilter::All,
            AssetSort::NameDesc,
        );
        assert_eq!(
            names(&reversed),
            ["[audio]", "logo_large.png", "icon.png", "hero.glb"]
        );
        // Type filter keeps folders and only files of that kind.
        let textures = collect_asset_entries(
            &cache,
            "assets",
            "",
            AssetKindFilter::Textures,
            AssetSort::SizeDesc,
        );
        assert_eq!(names(&textures), ["[audio]", "logo_large.png", "icon.png"]);
        assert_eq!(textures.scoped_files, 2);
        assert!(textures.entries.iter().all(|entry| match entry {
            AssetEntry::Folder { .. } => true,
            AssetEntry::File(file) => file.kind == AssetKind::Texture,
        }));
        // An unknown folder falls back to the root listing.
        let missing = collect_asset_entries(
            &cache,
            "does/not/exist",
            "",
            AssetKindFilter::All,
            AssetSort::NameAsc,
        );
        assert_eq!(names(&missing), ["[assets]", "main.velascene"]);
    }

    #[test]
    fn asset_browser_resolves_nested_folders_through_the_directory_tree() {
        // FileSystemCache::scan stores children under `DirectoryCache::dirs`
        // (only the root sits in `directories`); looking a folder path up
        // directly in `directories` always missed and showed the root instead.
        let cache = sample_asset_cache();
        assert!(find_asset_directory(&cache, "").is_some());
        assert!(find_asset_directory(&cache, "assets").is_some());
        assert!(find_asset_directory(&cache, "assets/audio").is_some());
        assert!(find_asset_directory(&cache, "assets/missing").is_none());
        let audio = collect_asset_entries(
            &cache,
            "assets/audio",
            "",
            AssetKindFilter::All,
            AssetSort::NameAsc,
        );
        let names: Vec<&str> = audio
            .entries
            .iter()
            .map(|entry| match entry {
                AssetEntry::File(file) => file.name.as_str(),
                AssetEntry::Folder { name, .. } => name.as_str(),
            })
            .collect();
        assert_eq!(names, ["bell.wav"]);
        // An unknown folder still falls back to the root listing.
        let missing = collect_asset_entries(
            &cache,
            "assets/missing",
            "",
            AssetKindFilter::All,
            AssetSort::NameAsc,
        );
        let root_names: Vec<&str> = missing
            .entries
            .iter()
            .map(|entry| match entry {
                AssetEntry::Folder { name, .. } => name.as_str(),
                AssetEntry::File(file) => file.name.as_str(),
            })
            .collect();
        assert_eq!(root_names, ["assets", "main.velascene"]);
    }

    #[test]
    fn asset_browser_search_spans_the_whole_project_and_respects_the_type_filter() {
        let cache = sample_asset_cache();
        let pngs = collect_asset_entries(
            &cache,
            "assets/audio",
            "png",
            AssetKindFilter::All,
            AssetSort::NameAsc,
        );
        assert!(pngs.searching);
        let names: Vec<&str> = pngs
            .entries
            .iter()
            .map(|entry| match entry {
                AssetEntry::File(file) => file.name.as_str(),
                AssetEntry::Folder { name, .. } => name.as_str(),
            })
            .collect();
        assert_eq!(names, ["icon.png", "logo_large.png"]);
        assert_eq!(
            pngs.ordered_files,
            ["assets/icon.png", "assets/logo_large.png"]
        );
        // Searching is case-insensitive and matches folder names in the path.
        let audio = collect_asset_entries(
            &cache,
            "",
            "AUDIO",
            AssetKindFilter::All,
            AssetSort::NameAsc,
        );
        assert_eq!(audio.entries.len(), 1);
        // The type filter narrows search results too.
        let models = collect_asset_entries(
            &cache,
            "",
            "assets/",
            AssetKindFilter::Models,
            AssetSort::NameAsc,
        );
        let names: Vec<&str> = models
            .entries
            .iter()
            .map(|entry| match entry {
                AssetEntry::File(file) => file.name.as_str(),
                AssetEntry::Folder { name, .. } => name.as_str(),
            })
            .collect();
        assert_eq!(names, ["hero.glb"]);
        // A query without matches yields no entries (the empty state case).
        let none = collect_asset_entries(
            &cache,
            "",
            "zzz-nothing",
            AssetKindFilter::All,
            AssetSort::NameAsc,
        );
        assert!(none.entries.is_empty());
        assert!(none.searching);
    }

    #[test]
    fn asset_grid_columns_wrap_horizontally_by_measured_width() {
        // 1280x720 dock: ~1220pt of browser body -> at least ten cards per row.
        assert_eq!(asset_grid_columns(1172.0, 104.0, 8.0), 10);
        assert!(asset_grid_columns(1210.0, 104.0, 8.0) >= 10);
        // A 360pt dock: three cards per row, never one.
        assert_eq!(asset_grid_columns(360.0, 104.0, 8.0), 3);
        assert_eq!(asset_grid_columns(300.0, 104.0, 8.0), 2);
        // Exactly one cell fits, and an under-sized dock still gets one column.
        assert_eq!(asset_grid_columns(104.0, 104.0, 8.0), 1);
        assert_eq!(asset_grid_columns(40.0, 40.0, 8.0), 1);
        // Degenerate input never panics or returns zero columns.
        assert_eq!(asset_grid_columns(f32::NAN, 104.0, 8.0), 1);
        assert!(asset_grid_columns(500.0, 0.0, 8.0) >= 1);
    }

    #[test]
    fn asset_labels_format_sizes_dates_and_extensions() {
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(2048), "2.0 KB");
        assert_eq!(format_file_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(asset_extension_label("texture.PNG"), "PNG");
        assert_eq!(asset_extension_label("photo.jpeg"), "JPG");
        assert_eq!(asset_extension_label("main.velascene"), "VELA");
        assert_eq!(asset_extension_label("no_extension"), "FILE");
        assert_eq!(format_modified_date(0), "—");
        assert_eq!(format_modified_date(86_400), "1970-01-02");
        assert_eq!(format_modified_date(1_700_000_000), "2023-11-14");
    }

    #[test]
    fn tool_rail_width_is_labelled_wide_in_beginner_only() {
        // UI_SPEC §10.1: 72pt labelled rail in Beginner, 52pt in Pro.
        assert_eq!(tool_rail_width_pt(true), 72.0);
        assert_eq!(tool_rail_width_pt(false), 52.0);
    }

    #[test]
    fn beginner_sections_collapse_until_a_search_reveals_them() {
        // Pro: byte-for-byte the pre-density section (open, unforced),
        // whether or not a search is active.
        assert_eq!(beginner_section_open(false, false), (true, None));
        assert_eq!(beginner_section_open(false, true), (true, None));
        // Beginner: collapsed by default, force-opened by a search.
        assert_eq!(beginner_section_open(true, false), (false, None));
        assert_eq!(beginner_section_open(true, true), (true, Some(true)));
        assert_eq!(beginner_section_title(false, true, "Physics"), "Physics");
        assert_eq!(beginner_section_title(true, false, "Physics"), "Physics");
        assert_eq!(
            beginner_section_title(true, true, "Physics"),
            "Physics · Advanced"
        );
    }

    #[test]
    fn advanced_fog_fields_show_in_pro_and_on_fog_search_in_beginner() {
        assert!(fog_advanced_visible(false, ""));
        assert!(fog_advanced_visible(false, "anything"));
        assert!(!fog_advanced_visible(true, ""));
        assert!(!fog_advanced_visible(true, "   "));
        assert!(fog_advanced_visible(true, "fog"));
        assert!(!fog_advanced_visible(true, "zzz-no-match"));
    }

    #[test]
    fn terrain_dice_seed_stays_inside_the_seed_range() {
        assert_eq!(terrain_seed_from_nanos(0), 0);
        assert_eq!(terrain_seed_from_nanos(999_999), 999_999);
        assert_eq!(terrain_seed_from_nanos(1_000_000), 0);
        assert_eq!(terrain_seed_from_nanos(1_234_567_890), 567_890);
    }

    #[test]
    fn empty_state_density_is_the_full_card_only_in_beginner() {
        assert_eq!(empty_state_density(true), EmptyStateDensity::BeginnerCard);
        assert_eq!(empty_state_density(false), EmptyStateDensity::ProQuietLine);
    }

    #[test]
    fn mcp_indicator_resolves_from_applied_configs_and_statuses() {
        let server = |id: &str, enabled: bool, trusted: bool| McpServerConfig {
            id: id.to_owned(),
            enabled,
            trusted,
            ..McpServerConfig::default()
        };
        assert_eq!(mcp_indicator(&[], &HashMap::new()), McpIndicator::None);
        assert_eq!(
            mcp_indicator(&[server("a", false, false)], &HashMap::new()),
            McpIndicator::None
        );
        assert_eq!(
            mcp_indicator(&[server("a", true, true)], &HashMap::new()),
            McpIndicator::ConfiguredNotConnected
        );
        let mut statuses = HashMap::new();
        statuses.insert("a".to_owned(), McpStatus::Error);
        statuses.insert("b".to_owned(), McpStatus::Connected);
        assert_eq!(
            mcp_indicator(
                &[server("a", true, true), server("b", true, true)],
                &statuses
            ),
            McpIndicator::Connected
        );
        statuses.remove("b");
        assert_eq!(
            mcp_indicator(&[server("a", true, true)], &statuses),
            McpIndicator::Error
        );
    }

    #[test]
    fn quality_profile_label_uses_only_real_sources() {
        assert_eq!(
            quality_profile_label(Some(GraphicsPreset::High), "Vulkan", false).as_deref(),
            Some("High · Vulkan")
        );
        assert_eq!(
            quality_profile_label(Some(GraphicsPreset::Balanced), "Metal", true).as_deref(),
            Some("Balanced · Metal (software)")
        );
        assert_eq!(
            quality_profile_label(Some(GraphicsPreset::Low), "", false).as_deref(),
            Some("Low")
        );
        assert_eq!(
            quality_profile_label(None, "Vulkan", false).as_deref(),
            Some("Vulkan")
        );
        assert_eq!(quality_profile_label(None, "", false), None);
        assert_eq!(preset_label(GraphicsPreset::Custom), "Custom");
    }

    #[test]
    fn fps_status_color_keeps_the_spec_thresholds() {
        assert_eq!(fps_status_color(60.0), SUCCESS);
        assert_eq!(fps_status_color(55.0), SUCCESS);
        assert_eq!(fps_status_color(54.0), WARNING);
        assert_eq!(fps_status_color(30.0), WARNING);
        assert_eq!(fps_status_color(29.0), ERROR);
        assert_eq!(fps_status_color(0.0), ERROR);
    }

    #[test]
    fn dock_panels_keep_their_stored_size() {
        // egui sizes a panel to its content; the dock recorder stores that
        // rect back as the user's preference. With `fill_dock` the content
        // claims the whole panel, so a stored size survives frames instead
        // of collapsing to the content's natural size (the bottom dock used
        // to shrink 300 -> 245.25 and snap every resize back).
        let context = egui::Context::default();
        let mut state = EditorState::default();
        state.preferences.layout.inspector_width = 400.0;
        state.preferences.layout.hierarchy_width = 400.0;
        state.preferences.layout.bottom_height = 300.0;
        state.preferences.show_bottom_panel = true;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |root| super::show(root, &mut state));
            output.textures_delta.clear();
            assert_eq!(state.preferences.layout.hierarchy_width, 400.0);
            assert_eq!(state.preferences.layout.inspector_width, 400.0);
            assert_eq!(state.preferences.layout.bottom_height, 300.0);
        }
    }

    #[test]
    fn settings_window_keeps_its_size_and_resizes_by_drag() {
        fn pointer(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        }
        let context = egui::Context::default();
        let mut state = EditorState::default();
        let prefs = state.preferences.clone();
        state.settings_draft = Some(prefs);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut corner = egui::Pos2::ZERO;
        let mut sizes = Vec::new();
        for frame in 0..20 {
            let mut events = Vec::new();
            match frame {
                6 => {
                    // The recorded geometry is the frame rect; its bottom
                    // right corner sits on the resize handle.
                    if let Some(geometry) = state
                        .settings_draft
                        .as_ref()
                        .and_then(|draft| draft.window_geometry.get("editorSettings"))
                    {
                        corner = egui::pos2(
                            geometry.pos[0] + geometry.size[0] - 4.0,
                            geometry.pos[1] + geometry.size[1] - 4.0,
                        );
                    }
                    events.push(egui::Event::PointerMoved(corner));
                }
                7 => events.push(pointer(corner, true)),
                8..=10 => {
                    let delta = (frame as f32 - 7.0) * 30.0;
                    events.push(egui::Event::PointerMoved(corner + egui::vec2(delta, delta)));
                }
                11 => {
                    let end = corner + egui::vec2(120.0, 120.0);
                    events.push(egui::Event::PointerMoved(end));
                    events.push(pointer(end, false));
                }
                _ => {}
            }
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |root| super::show(root, &mut state));
            output.textures_delta.clear();
            let size = state
                .settings_draft
                .as_ref()
                .and_then(|draft| draft.window_geometry.get("editorSettings"))
                .map(|geometry| geometry.size)
                .unwrap();
            sizes.push(size);
        }
        // The drag resizes the window and the size sticks after release.
        // Idle frames must not creep (regression for the 4pt/frame crawl
        // to the screen cap caused by the bottom-up footer layout).
        assert_eq!(sizes[4], sizes[5], "{sizes:?}");
        assert!(
            sizes[5][1] < 640.0,
            "idle window must stay near its default: {sizes:?}"
        );
        assert!(sizes[11][0] > sizes[5][0], "{sizes:?}");
        assert!(sizes[11][1] > sizes[5][1], "{sizes:?}");
        assert_eq!(sizes[15], sizes[19], "{sizes:?}");
    }

    #[test]
    fn a_press_outside_the_viewport_does_not_start_a_viewport_press() {
        // A click in a dock panel used to begin a viewport press (raw
        // pointer input is global), so its release picked or cleared the
        // viewport selection underneath the panel.
        let context = egui::Context::default();
        let mut state = EditorState::default();
        state.show_welcome = false;
        state.preferences.show_hierarchy = true;
        state.preferences.layout.hierarchy_width = 300.0;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let pos = egui::pos2(150.0, 400.0);
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut output = context.run_ui(input, |root| super::show(root, &mut state));
        output.textures_delta.clear();
        assert!(
            !state.viewport_press_active(),
            "a press in the hierarchy panel must not begin a viewport press"
        );
    }

    #[test]
    fn escape_clears_the_viewport_selection() {
        let context = egui::Context::default();
        let mut state = EditorState::default();
        state.show_welcome = false;
        let id = state.scene.create_entity("Cube");
        state.selected = Some(id);
        state.selected_ids.insert(id);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut output = context.run_ui(input, |root| super::show(root, &mut state));
        output.textures_delta.clear();
        assert!(state.selected.is_none());
        assert!(state.selected_ids.is_empty());
    }

    /// A live editor UI driven by synthetic egui events, the way
    /// `egui_winit::State` drives it from a real window: the monitor's native
    /// scale arrives on the viewport, the editor owns only the zoom factor, and
    /// the window is measured in physical pixels then converted to logical
    /// points. Used by the asset drag/double-click and DPI interaction tests.
    struct LiveUi {
        context: egui::Context,
        state: EditorState,
        root: PathBuf,
        physical: egui::Vec2,
        native_scale: f32,
        time: f64,
    }

    impl LiveUi {
        fn new(label: &str, physical: egui::Vec2, native_scale: f32) -> Self {
            let root = std::env::temp_dir().join(format!(
                "cubes-live-ui-{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let mut state = EditorState::default();
            state.show_welcome = false;
            state
                .create_project(&root.join("game"), "Live UI Test")
                .expect("the temporary project is created");
            let assets = root.join("game/assets");
            std::fs::create_dir_all(assets.join("textures")).unwrap();
            std::fs::write(assets.join("hero.glb"), b"glTF import test").unwrap();
            std::fs::write(assets.join("notes.txt"), b"notes").unwrap();
            let pixels = [
                220, 40, 40, 255, 40, 200, 90, 255, 40, 80, 230, 255, 240, 220, 60, 255,
            ];
            vela_renderer::write_rgba_png(&assets.join("palette.png"), &pixels, 2, 2).unwrap();
            vela_renderer::write_rgba_png(&assets.join("textures/icon.png"), &pixels, 2, 2)
                .unwrap();
            state
                .refresh_asset_database()
                .expect("the test project scans");
            state.tour.active = false;
            state.preferences.show_bottom_panel = true;
            state.set_bottom_tab(BottomDockTab::Assets);
            state.set_asset_view_mode(AssetViewMode::Grid);
            let context = egui::Context::default();
            // The editor owns the zoom factor; egui-winit owns the native scale.
            crate::app::sync_ui_scale(&context, 1.0);
            Self {
                context,
                state,
                root,
                physical,
                native_scale,
                time: 0.0,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 1.0 / 60.0;
            let pixels_per_point = self.context.zoom_factor() * self.native_scale;
            let screen_rect =
                egui::Rect::from_min_size(egui::Pos2::ZERO, self.physical / pixels_per_point);
            let mut viewports = egui::ViewportIdMap::default();
            viewports.insert(
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(self.native_scale),
                    ..Default::default()
                },
            );
            let input = egui::RawInput {
                screen_rect: Some(screen_rect),
                viewports,
                focused: true,
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let context = self.context.clone();
            let state = &mut self.state;
            let mut output = context.run_ui(input, |root| super::show(root, state));
            output.textures_delta.clear();
        }

        fn settle(&mut self, frames: usize) {
            for _ in 0..frames {
                self.frame(Vec::new());
            }
        }

        /// Lets more than egui's 0.3 s double-click window pass so the next
        /// click at the same spot is not classified as a triple-click.
        fn wait_out_double_click(&mut self) {
            self.settle(24);
        }

        fn card_rect(&self, path: &str) -> Rect {
            self.context
                .read_response(super::asset_card_id(path))
                .unwrap_or_else(|| panic!("asset card '{path}' was not painted"))
                .rect
        }

        fn pointer_button(&mut self, pos: Pos2, pressed: bool) {
            self.frame(vec![egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn double_click(&mut self, pos: Pos2) {
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            self.pointer_button(pos, true);
            self.pointer_button(pos, false);
            self.pointer_button(pos, true);
            self.pointer_button(pos, false);
            self.frame(Vec::new());
        }

        /// Presses on `from`, carries the pointer to `to` in eight move frames
        /// and releases; returns the drag payload seen while carrying.
        fn drag(&mut self, from: Pos2, to: Pos2) -> Option<String> {
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.pointer_button(from, true);
            let mut carried: Option<String> = None;
            for step in 1..=8 {
                let t = step as f32 / 8.0;
                let pos = from + (to - from) * t;
                self.frame(vec![egui::Event::PointerMoved(pos)]);
                if carried.is_none() {
                    carried = egui::DragAndDrop::payload::<String>(&self.context)
                        .map(|payload| (*payload).clone());
                }
            }
            // One more pass with the pointer already resting on the target so
            // the viewport drop zone sees the pointer inside its rect.
            self.frame(vec![egui::Event::PointerMoved(to)]);
            self.pointer_button(to, false);
            self.frame(Vec::new());
            carried
        }
    }

    impl Drop for LiveUi {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn has_model_entity(state: &EditorState, asset: &str) -> bool {
        state.scene.entities.values().any(|entity| {
            matches!(
                entity.components.get(&ComponentKind::Mesh),
                Some(Component::Mesh(mesh)) if mesh.asset.as_deref() == Some(asset)
            )
        })
    }

    #[test]
    fn dragging_the_hierarchy_splitter_persists_the_new_width() {
        let mut ui = LiveUi::new("splitter", egui::vec2(1280.0, 720.0), 1.0);
        ui.settle(3);
        let viewport = ui.state.viewport_rect;
        // The hierarchy dock's resizable edge is the viewport's left border.
        let grab = egui::pos2(viewport.min.x, viewport.center().y);
        let target = grab + egui::vec2(48.0, 0.0);
        ui.frame(vec![egui::Event::PointerMoved(grab)]);
        ui.pointer_button(grab, true);
        for step in 1..=6 {
            let t = step as f32 / 6.0;
            ui.frame(vec![egui::Event::PointerMoved(grab + (target - grab) * t)]);
        }
        ui.pointer_button(target, false);
        ui.settle(2);
        let width = ui.state.preferences.layout.hierarchy_width;
        assert!(width > 290.0, "the panel followed the drag: {width}");
        assert!(width < 340.0, "the panel stayed within the drag: {width}");
        let after = ui.state.viewport_rect;
        assert!(
            after.min.x > viewport.min.x + 20.0,
            "the viewport moved with the hierarchy edge: {viewport:?} -> {after:?}"
        );
        // A plain click afterwards must leave the dragged width alone.
        ui.wait_out_double_click();
        ui.frame(vec![egui::Event::PointerMoved(after.center())]);
        ui.pointer_button(after.center(), true);
        ui.pointer_button(after.center(), false);
        ui.settle(2);
        assert_eq!(ui.state.preferences.layout.hierarchy_width, width);
    }

    #[test]
    fn clicks_and_modified_inspector_rows_never_resize_the_docks() {
        // Regression: the inspector's Transform/Mesh/Material cards demanded
        // more width than the dock (vector3 rows, modified rows with a revert
        // icon, a slider asking for its default 100pt width) and egui grew the
        // panel; a plain pointer release then recorded that content-pushed
        // width as a user resize. Every click widened the hierarchy and
        // inspector a little more and the rows jumped out from under the
        // pointer. Opening a model selects it, which shows all those cards.
        let mut ui = LiveUi::new("dock-stability", egui::vec2(1280.0, 720.0), 1.0);
        ui.settle(3);
        let stored = |ui: &LiveUi| {
            (
                ui.state.preferences.layout.hierarchy_width,
                ui.state.preferences.layout.inspector_width,
                ui.state.preferences.layout.bottom_height,
            )
        };
        let before = stored(&ui);
        assert_eq!(before, (270.0, 320.0, 270.0));
        let viewport_before = ui.state.viewport_rect;
        // Open the model through the live UI (folder double-click, search,
        // model double-click): several real press/release frames.
        ui.double_click(ui.card_rect("assets").center());
        assert_eq!(ui.state.asset_grid_dir, "assets");
        ui.wait_out_double_click();
        ui.state.asset_search = "hero".to_owned();
        ui.settle(2);
        ui.double_click(ui.card_rect("assets/hero.glb").center());
        assert!(has_model_entity(&ui.state, "assets/hero.glb"));
        ui.settle(3);
        assert_eq!(
            stored(&ui),
            before,
            "clicks and the selected model's Inspector cards must not rewrite dock sizes"
        );
        assert_eq!(
            ui.state.viewport_rect, viewport_before,
            "the viewport keeps its exact rectangle when a modified entity is selected"
        );
        // Switching to the list and clicking a row is also a plain click: it
        // must leave the stored layout and the viewport untouched.
        ui.wait_out_double_click();
        ui.state.set_asset_view_mode(AssetViewMode::List);
        ui.settle(2);
        let row = ui.card_rect("assets/hero.glb");
        ui.frame(vec![egui::Event::PointerMoved(row.center())]);
        ui.pointer_button(row.center(), true);
        ui.pointer_button(row.center(), false);
        ui.settle(2);
        assert_eq!(
            stored(&ui),
            before,
            "a single list-row click resizes nothing"
        );
        assert_eq!(ui.state.viewport_rect, viewport_before);
        // And the panel that hosts those rows stays inside the screen: the
        // Inspector is 320pt wide at the right edge, the hierarchy 270pt at
        // the left of the viewport.
        let viewport = ui.state.viewport_rect;
        assert!((viewport.min.x - 342.0).abs() < 1.0, "{viewport:?}");
        assert!((viewport.max.x - 960.0).abs() < 1.0, "{viewport:?}");
    }

    #[test]
    fn live_asset_cards_sense_drags_and_payloads_reach_the_viewport() {
        // Regression: asset cards used `Sense::click()`, which never reports a
        // drag start, so `Response::dnd_set_drag_payload` was never called and
        // dragging a model onto the viewport silently did nothing. Real egui
        // pointer events drive the whole gesture here, not a direct state call.
        let mut ui = LiveUi::new("drag", egui::vec2(1280.0, 720.0), 1.0);
        ui.settle(3);
        assert!(!has_model_entity(&ui.state, "assets/hero.glb"));
        ui.double_click(ui.card_rect("assets").center());
        assert_eq!(ui.state.asset_grid_dir, "assets");
        ui.state.asset_search = "hero".to_owned();
        ui.settle(2);
        let card = ui.card_rect("assets/hero.glb");
        let viewport = ui.state.viewport_rect;
        assert!(viewport.contains(viewport.center()));
        assert!(!viewport.intersects(egui::Rect::from_min_size(card.min, egui::vec2(1.0, 1.0))));
        let carried = ui.drag(card.center(), viewport.center());
        assert_eq!(
            carried.as_deref(),
            Some("assets/hero.glb"),
            "the browser publishes the project-relative asset path while dragging"
        );
        assert!(
            has_model_entity(&ui.state, "assets/hero.glb"),
            "releasing the drag over the viewport places the model in the scene"
        );
        let placed = ui.state.selected.expect("the placed model is selected");
        assert!(matches!(
            ui.state
                .scene
                .entity(placed)
                .unwrap()
                .components
                .get(&ComponentKind::Mesh),
            Some(Component::Mesh(mesh)) if mesh.asset.as_deref() == Some("assets/hero.glb")
        ));
        assert!(!ui.context.input(|input| input.pointer.any_down()));
    }

    #[test]
    fn double_clicking_a_folder_then_a_model_opens_them_through_the_live_ui() {
        let mut ui = LiveUi::new("double-click", egui::vec2(1280.0, 720.0), 1.0);
        ui.settle(3);
        // A single click only selects the folder card; the second click of the
        // double-click enters it.
        let folder = ui.card_rect("assets");
        ui.frame(vec![egui::Event::PointerMoved(folder.center())]);
        ui.pointer_button(folder.center(), true);
        ui.pointer_button(folder.center(), false);
        assert_eq!(ui.state.asset_grid_dir, "");
        ui.pointer_button(folder.center(), true);
        ui.pointer_button(folder.center(), false);
        ui.frame(Vec::new());
        assert_eq!(
            ui.state.asset_grid_dir, "assets",
            "double-clicking the folder card navigates into it"
        );
        ui.settle(1);
        assert!(
            ui.context
                .read_response(super::asset_card_id("assets/hero.glb"))
                .is_some(),
            "entering a real folder lists its own files instead of falling back to the root"
        );
        // Nested folders resolve through the scanned directory tree too.
        ui.wait_out_double_click();
        ui.double_click(ui.card_rect("assets/textures").center());
        ui.settle(1);
        assert_eq!(ui.state.asset_grid_dir, "assets/textures");
        assert!(
            ui.context
                .read_response(super::asset_card_id("assets/textures/icon.png"))
                .is_some(),
            "the second-level folder's file card is painted"
        );
        // Double-clicking a model file adds it to the scene. The file card sits
        // in the folder card's former cell, so let the double-click window
        // expire first or egui rightly counts a third click at that spot as a
        // triple-click, not a new double-click.
        ui.wait_out_double_click();
        ui.state.asset_search = "hero".to_owned();
        ui.settle(2);
        assert!(!has_model_entity(&ui.state, "assets/hero.glb"));
        ui.double_click(ui.card_rect("assets/hero.glb").center());
        assert!(
            has_model_entity(&ui.state, "assets/hero.glb"),
            "double-clicking the model opens (places) it"
        );
        // The same double-click in list mode works on the row widget.
        ui.wait_out_double_click();
        ui.state.set_asset_view_mode(AssetViewMode::List);
        ui.state.set_bottom_tab(BottomDockTab::Console);
        ui.settle(1);
        ui.state.set_bottom_tab(BottomDockTab::Assets);
        ui.settle(2);
        let before = ui.state.scene.entities.len();
        ui.double_click(ui.card_rect("assets/hero.glb").center());
        assert_eq!(
            ui.state.scene.entities.len(),
            before + 1,
            "the list row double-click opens the model too"
        );
    }

    #[test]
    fn dpi_and_ui_scale_changes_keep_hit_testing_and_layout_in_points() {
        // 1280x720 logical at a 150 % monitor scale: 1920x1080 physical. The
        // first frame must use 1.5 px/pt (not 2.25) and the layout must remain
        // 1280x720 points.
        let mut ui = LiveUi::new("dpi", egui::vec2(1920.0, 1080.0), 1.5);
        ui.settle(3);
        assert!((ui.context.pixels_per_point() - 1.5).abs() < 1e-4);
        let viewport = ui.context.viewport_rect();
        assert!((viewport.width() - 1280.0).abs() < 0.01, "{viewport:?}");
        assert!((viewport.height() - 720.0).abs() < 0.01, "{viewport:?}");
        let before = ui.state.scene.entities.len();
        ui.double_click(ui.card_rect("assets").center());
        assert_eq!(ui.state.asset_grid_dir, "assets");
        ui.wait_out_double_click();
        ui.state.asset_search = "hero".to_owned();
        ui.settle(2);
        ui.double_click(ui.card_rect("assets/hero.glb").center());
        assert_eq!(ui.state.scene.entities.len(), before + 1);
        ui.wait_out_double_click();
        // DPI change 150 % -> 200 % on the same logical window (2560x1440
        // physical): the very next frame is 2.0 px/pt, not 3.0.
        ui.physical = egui::vec2(2560.0, 1440.0);
        ui.native_scale = 2.0;
        ui.frame(Vec::new());
        assert!((ui.context.pixels_per_point() - 2.0).abs() < 1e-4);
        let viewport = ui.state.viewport_rect;
        assert!(
            viewport.min.x >= 0.0 && viewport.max.x <= 1280.0,
            "{viewport:?}"
        );
        assert!(
            viewport.min.y >= 0.0 && viewport.max.y <= 720.0,
            "{viewport:?}"
        );
        // DPI change down to 125 % (1600x900 physical), then editor UI slow
        // scale 1.5: 1.25 x 1.5 = 1.875 px/pt with a 1280x720 logical window
        // at 2400x1350 physical. A click (and double-click) must still land on
        // the card painted under the pointer at that fractional scale.
        ui.physical = egui::vec2(1600.0, 900.0);
        ui.native_scale = 1.25;
        ui.frame(Vec::new());
        assert!((ui.context.pixels_per_point() - 1.25).abs() < 1e-4);
        crate::app::sync_ui_scale(&ui.context, 1.5);
        ui.physical = egui::vec2(2400.0, 1350.0);
        ui.settle(3);
        assert!((ui.context.pixels_per_point() - 1.875).abs() < 1e-4);
        let viewport = ui.context.viewport_rect();
        assert!((viewport.width() - 1280.0).abs() < 0.01, "{viewport:?}");
        assert!((viewport.height() - 720.0).abs() < 0.01, "{viewport:?}");
        let card = ui.card_rect("assets/hero.glb");
        let screen = ui.context.viewport_rect();
        assert!(
            screen.contains_rect(card),
            "the searched card stays inside the screen at 1.875 px/pt: {card:?} in {screen:?}"
        );
        let before = ui.state.scene.entities.len();
        let selection_before = ui.state.asset_selection.clone();
        let hero_card = ui.card_rect("assets/hero.glb");
        eprintln!(
            "DEBUG dpi card={hero_card:?} screen={screen:?} ppp={} dir={:?} search={:?}",
            ui.context.pixels_per_point(),
            ui.state.asset_grid_dir,
            ui.state.asset_search
        );
        ui.double_click(hero_card.center());
        eprintln!(
            "DEBUG dpi after: selection_before={selection_before:?} after={:?} selected_asset={:?} entities {}->{} logs={:?}",
            ui.state.asset_selection,
            ui.state.selected_asset,
            before,
            ui.state.scene.entities.len(),
            ui.state
                .logs
                .iter()
                .rev()
                .take(3)
                .map(|entry| entry.message.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            ui.state.scene.entities.len(),
            before + 1,
            "double-click hit-testing uses logical points at fractional DPI"
        );
    }
}
