# Lyric Studio RS — Windows 11 Interactive Setup Script
# Usage: irm https://raw.githubusercontent.com/MoonZx1/lyric-studio-rs/main/scripts/install.ps1 | iex

$ErrorActionPreference = "Stop"

$Repo = "MoonZx1/lyric-studio-rs"
$InstallDir = Join-Path $env:LOCALAPPDATA "LyricStudioRS"
$ExePath = Join-Path $InstallDir "lyric-studio-rs.exe"
$EnvPath = Join-Path $InstallDir ".env"

Write-Host ""
Write-Host "==========================================" -ForegroundColor Cyan
Write-Host "   Lyric Studio RS — Windows 11 Setup     " -ForegroundColor Cyan
Write-Host "==========================================" -ForegroundColor Cyan
Write-Host ""

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

# 1. Try downloading prebuilt binary from latest GitHub Release
$Downloaded = $false
try {
    Write-Host "[1/3] Checking latest GitHub Release..." -ForegroundColor Yellow
    $Release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "lyric-studio-rs-installer" }
    $Preferred = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "*windows-arm64.exe" } else { "*windows-x86_64.exe" }
    $Asset = $Release.assets | Where-Object { $_.name -like $Preferred } | Select-Object -First 1
    if (-not $Asset) {
        $Asset = $Release.assets | Where-Object { $_.name -like "*windows-x86_64.exe" -or $_.name -like "*windows*.exe" } | Select-Object -First 1
    }
    if ($Asset) {
        Write-Host "Downloading $($Asset.name)..." -ForegroundColor Green
        Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $ExePath
        $Downloaded = $true
        Write-Host "Downloaded to $ExePath" -ForegroundColor Green
    }
} catch {
    Write-Host "No prebuilt GitHub Release found yet. Falling back to local build..." -ForegroundColor DarkYellow
}

# 2. Fallback: build from source if no release binary exists yet
if (-not $Downloaded) {
    Write-Host "[1/3] Building from source..." -ForegroundColor Yellow
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host "Rust (cargo) is not installed yet." -ForegroundColor Red
        Write-Host "Please install Rust first: winget install Rustlang.Rustup" -ForegroundColor White
        if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
            Write-Host "(Windows ARM64 also requires LLVM: winget install LLVM.LLVM)" -ForegroundColor Gray
        }
        exit 1
    }
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        Write-Host "Git is not installed yet. Run: winget install Git.Git" -ForegroundColor Red
        exit 1
    }

    $SrcDir = Join-Path $InstallDir "src"
    if (Test-Path $SrcDir) {
        git -C $SrcDir pull
    } else {
        git clone "https://github.com/$Repo.git" $SrcDir
    }
    Push-Location $SrcDir
    cargo build --release
    Copy-Item "target\release\lyric-studio-rs.exe" $ExePath -Force
    Pop-Location
    Write-Host "Built successfully -> $ExePath" -ForegroundColor Green
}

# 3. Interactive .env setup
Write-Host ""
Write-Host "[2/3] Configuring .env..." -ForegroundColor Yellow
if (Test-Path $EnvPath) {
    Write-Host "Existing .env found at $EnvPath (keeping your current settings)." -ForegroundColor Green
} else {
    Write-Host "Press Enter to skip DISCORD_TOKEN if you want to use safe LOCAL RPC mode (no token needed)." -ForegroundColor Gray
    $Token = Read-Host "DISCORD_TOKEN (optional)"
    $Genius = Read-Host "GENIUS_ACCESS_TOKEN (optional, press Enter to skip)"
    $Port = Read-Host "WEB_PORT (default: 3000)"
    if ([string]::IsNullOrWhiteSpace($Port)) { $Port = "3000" }

    @"
DISCORD_TOKEN=$Token
DISCORD_APP_ID=1584533572256268310
GENIUS_ACCESS_TOKEN=$Genius
LYRIC_OFFSET=0
WEB_PORT=$Port
"@ | Set-Content -Path $EnvPath -Encoding UTF8
    Write-Host "Saved config to $EnvPath" -ForegroundColor Green
}

# 4. Create easy Desktop launcher
Write-Host ""
Write-Host "[3/3] Creating Desktop launcher..." -ForegroundColor Yellow
$Desktop = [Environment]::GetFolderPath("Desktop")
$BatPath = Join-Path $Desktop "Start Lyric Studio.bat"
@"
@echo off
cd /d "$InstallDir"
"$ExePath"
pause
"@ | Set-Content -Path $BatPath -Encoding ASCII

Write-Host ""
Write-Host "Setup complete!" -ForegroundColor Green
Write-Host "  - Double-click 'Start Lyric Studio.bat' on your Desktop" -ForegroundColor White
Write-Host "  - Web Dashboard: http://localhost:3000" -ForegroundColor Cyan
Write-Host ""
