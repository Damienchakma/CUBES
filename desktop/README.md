# CUBES desktop launcher

CUBES Editor is a native desktop application. This folder adds double-clickable launchers for
Windows and freedesktop-compatible Linux desktops, plus the cube visual identity.

## Windows

Install or refresh the desktop app from PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File desktop/install-desktop-app.ps1
```

The installer builds the release editor, installs it under
`%LOCALAPPDATA%\Programs\CUBES`, and creates **CUBES Editor** shortcuts on the Windows Desktop and
Start menu. The shortcut opens the editor welcome screen; use **File > Open project...** to open a
CUBES project. Pass a project path to install a shortcut that opens it directly:

```powershell
powershell -ExecutionPolicy Bypass -File desktop/install-desktop-app.ps1 -ProjectPath C:\Games\MyGame
```

Use `-SkipBuild` to reinstall from an existing `target\release\vela-editor.exe` without rebuilding.

## Linux

Install or refresh with:

```bash
desktop/install-desktop-app.sh
```

The script installs:

- `CUBES Editor` with the new cube icon.
- `Vela Editor (legacy)` pointing at the same binary so existing habits and launchers keep working.
- Launchers in `~/.local/bin` for both names.

Find **CUBES Editor** in your application menu. With no arguments it opens a welcome screen. To open
a project from a terminal:

```bash
~/.local/bin/cubes-editor-desktop --project /path/to/project
```

The launcher points at `target/debug/vela-editor`. Rerun `cargo build -p vela-editor` after code
changes; no reinstall is needed. The Windows installer uses the release build and embeds the CUBES
icon in the executable.
