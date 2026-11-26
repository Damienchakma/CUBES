[CmdletBinding()]
param(
    [string]$ProjectPath,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Binary = Join-Path $Root "target\release\vela-editor.exe"
$Icon = Join-Path $Root "desktop\cubes-icon.ico"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\CUBES"
$InstalledBinary = Join-Path $InstallDir "CUBES Editor.exe"
$InstalledIcon = Join-Path $InstallDir "cubes-icon.ico"
$Desktop = [Environment]::GetFolderPath("Desktop")
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"

if (-not $SkipBuild) {
    $Cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
    if (-not $Cargo) {
        $Cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    }
    if (-not (Test-Path $Cargo)) {
        throw "Cargo was not found. Install Rust from https://rustup.rs and try again."
    }

    Write-Host "Building the CUBES Editor..."
    Push-Location $Root
    try {
        & $Cargo build --release -p vela-editor
        if ($LASTEXITCODE -ne 0) {
            throw "CUBES Editor build failed."
        }
    }
    finally {
        Pop-Location
    }
}

if (-not (Test-Path $Binary)) {
    throw "Editor binary was not found at $Binary. Run without -SkipBuild to build it."
}

New-Item -ItemType Directory -Force -Path $InstallDir, $StartMenu | Out-Null
Copy-Item -Force $Binary $InstalledBinary
Copy-Item -Force $Icon $InstalledIcon

$Shell = New-Object -ComObject WScript.Shell
function New-CubesShortcut([string]$Path, [string]$Arguments = "") {
    $Shortcut = $Shell.CreateShortcut($Path)
    $Shortcut.TargetPath = $InstalledBinary
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.Description = "CUBES 3D game engine editor"
    $Shortcut.IconLocation = "$InstalledIcon,0"
    if ($Arguments) {
        $Shortcut.Arguments = $Arguments
    }
    $Shortcut.Save()
}

$ProjectArguments = ""
if ($ProjectPath) {
    $ResolvedProject = (Resolve-Path $ProjectPath).Path
    $ProjectArguments = "--project `"$ResolvedProject`""
}

New-CubesShortcut (Join-Path $Desktop "CUBES Editor.lnk") $ProjectArguments
New-CubesShortcut (Join-Path $StartMenu "CUBES Editor.lnk") $ProjectArguments

Write-Host ""
Write-Host "CUBES Editor is installed."
Write-Host "Desktop shortcut: $(Join-Path $Desktop 'CUBES Editor.lnk')"
Write-Host "Installed app:    $InstalledBinary"
Write-Host ""
Write-Host "The shortcut opens the welcome screen. Use File > Open project... to open a CUBES project."
