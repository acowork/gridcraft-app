# Build an unsigned .app layout for ACowork (Windows x86_64).
param(
    [string]$OutDir = "",
    [switch]$WithWebUi,
    [string]$WebArchive = "",
    [string]$Platform = "windows-x86_64"
)

$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
if (-not $OutDir) {
    $OutDir = Join-Path $Root "dist\acowork\gridcraft-$Platform"
}

Write-Host "Building gridcraft-acowork (release)..."
Push-Location $Root
try {
    cargo build -p gridcraft-acowork --release
    $targetDir = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
} finally {
    Pop-Location
}

$binSrc = Join-Path $targetDir "release\gridcraft-acowork.exe"
if (-not (Test-Path $binSrc)) {
    throw "missing $binSrc (target_directory=$targetDir)"
}

$stage = $OutDir
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path (Join-Path $stage "bin") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "ui") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "assets") | Out-Null

Copy-Item $binSrc (Join-Path $stage "bin\gridcraft-acowork.exe")

$entry = "bin/gridcraft-acowork.exe"
$utf8 = New-Object System.Text.UTF8Encoding $false
$tomlPath = Join-Path $PSScriptRoot "app.toml"
$toml = [System.IO.File]::ReadAllText($tomlPath, $utf8)
$toml = $toml -replace 'platforms = \[[^\]]*\]', "platforms = [`"$Platform`"]"
$toml = $toml -replace 'entry = "[^"]*"', "entry = `"$entry`""
[System.IO.File]::WriteAllText((Join-Path $stage "app.toml"), $toml, $utf8)

if ($WebArchive -and $WithWebUi) {
    throw "pass either -WithWebUi or -WebArchive, not both"
}
if ($WebArchive) {
    if (-not (Test-Path $WebArchive)) { throw "missing web archive: $WebArchive" }
    Write-Host "Unpacking prebuilt web UI from $WebArchive"
    $uiDir = Join-Path $stage "ui"
    # tar, not Expand-Archive: pwsh's Expand-Archive resolves System.IO.Compression from the
    # .NET Framework GAC here and dies with "no overload for ExtractToDirectory".
    & (Join-Path $env:SystemRoot "System32/tar.exe") -xf $WebArchive -C $uiDir
    if ($LASTEXITCODE -ne 0) { throw "failed to unpack $WebArchive" }
    $index = Get-ChildItem -Path $uiDir -Filter index.html -Recurse -File | Select-Object -First 1
    if (-not $index) { throw "web archive has no index.html" }
    $indexDir = $index.Directory.FullName
    if ($indexDir -ne (Resolve-Path $uiDir).Path) {
        Get-ChildItem -Force $indexDir | Move-Item -Destination $uiDir
        $nested = $index.Directory
        if ($nested.FullName.StartsWith((Resolve-Path $uiDir).Path) -and $nested.FullName -ne (Resolve-Path $uiDir).Path) {
            Remove-Item -Recurse -Force $nested.FullName
        }
    }
} elseif ($WithWebUi) {
    # A hosted build that can show a Chinese interface needs the faces: craft-fonts for Japanese
    # and Korean, and a subset of the Chinese face cut from this repository's own catalog — the
    # full face is 13.3 MB, which is exactly what the web allowlist exists to keep out. Without a
    # checkout the build still succeeds and the interface offers only the languages its fonts
    # cover, the same optional-input rule the rest of the font pipeline follows.
    $fonts = $env:CRAFT_FONTS_DIR
    if (-not $fonts) { $fonts = (Resolve-Path (Join-Path $Root "..\craft-fonts") -ErrorAction SilentlyContinue).Path }
    if ($fonts -and (Test-Path (Join-Path $fonts "fonts/manifest.txt"))) {
        $env:CRAFT_FONTS_DIR = $fonts
        $hans = Join-Path $Root "dist\fonts\gridcraft-ui-hans.ttf"
        python (Join-Path $PSScriptRoot "subset-ui-font.py") --fonts-dir $fonts --out $hans
        if ($LASTEXITCODE -ne 0) { throw "the interface Chinese subset did not build" }
        $env:GRIDCRAFT_UI_HANS = (Resolve-Path $hans).Path
        Write-Host "gridcraft-web: craft-fonts $fonts, interface Chinese $env:GRIDCRAFT_UI_HANS"
    } else {
        Write-Warning "no craft-fonts checkout (set CRAFT_FONTS_DIR): the web build carries no CJK face, so a Chinese, Japanese or Korean interface cannot be shown"
    }
    Write-Host "Building gridcraft-web via trunk..."
    Push-Location (Join-Path $Root "apps\gridcraft-web")
    try {
        trunk build --release
    } finally {
        Pop-Location
    }
    $webDist = Join-Path $Root "dist\web"
    if (-not (Test-Path $webDist)) { throw "trunk dist missing: $webDist" }
    Copy-Item -Recurse -Force (Join-Path $webDist "*") (Join-Path $stage "ui")
} else {
    Copy-Item -Recurse -Force (Join-Path $PSScriptRoot "ui\*") (Join-Path $stage "ui")
}

$iconCandidates = @(
    (Join-Path $Root "assets\app-icon\hicolor\512x512\apps\ai.storyteller.gridcraft.png"),
    (Join-Path $Root "assets\icon\icon_512.png"),
    (Join-Path $Root "assets\app-icon\gridcraft-512.png"),
    (Join-Path $Root "assets\app-icon\gridcraft-macos-512.png")
)
foreach ($icon in $iconCandidates) {
    if (Test-Path $icon) {
        Copy-Item $icon (Join-Path $stage "assets\icon.png")
        break
    }
}

Copy-Item (Join-Path $Root "LICENSE-MIT") (Join-Path $stage "LICENSE-MIT")
Copy-Item (Join-Path $Root "LICENSE-APACHE") (Join-Path $stage "LICENSE-APACHE")
Copy-Item (Join-Path $PSScriptRoot "NOTICE") (Join-Path $stage "NOTICE")
$iconLicense = Join-Path $Root "assets\app-icon\LICENSE.txt"
if (Test-Path $iconLicense) {
    Copy-Item $iconLicense (Join-Path $stage "assets\ICON-LICENSE.txt")
}

Write-Host "Staged unsigned app tree at $stage"
Write-Host "Next: acowork-pack-app --app-dir `"$stage`" --output `"$stage.app`""
