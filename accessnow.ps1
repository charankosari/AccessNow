# AccessNow installer for Windows (PowerShell). Downloads the setup from GitHub Releases and
# installs it silently for the current user (no admin rights needed), then opens AccessNow.
#
#   irm https://raw.githubusercontent.com/charankosari/AccessNow/main/accessnow.ps1 | iex
#
# Options (environment variables, because `irm | iex` cannot pass arguments):
#   $env:ACCESSNOW_VERSION = "v0.2.0"   a specific release instead of the latest
#   $env:ACCESSNOW_NO_OPEN = "1"        install only, don't open AccessNow afterwards
# Or download the file and run:  powershell -ExecutionPolicy Bypass -File accessnow.ps1 -Version v0.2.0 -NoOpen
param(
    [string]$Version = $env:ACCESSNOW_VERSION,
    [switch]$NoOpen = ($env:ACCESSNOW_NO_OPEN -eq "1")
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # Invoke-WebRequest is much faster without the progress bar
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$repo = if ($env:ACCESSNOW_REPO) { $env:ACCESSNOW_REPO } else { "charankosari/AccessNow" }
$base = if ($Version) { "https://github.com/$repo/releases/download/$Version" } else { "https://github.com/$repo/releases/latest/download" }

function Say($m) { Write-Host "==> $m" -ForegroundColor Cyan }

if (-not [Environment]::Is64BitOperatingSystem) {
    throw "AccessNow needs 64-bit Windows."
}

$setup = Join-Path $env:TEMP "AccessNow-Setup.exe"
Say "Downloading AccessNow-Setup.exe"
try {
    Invoke-WebRequest -UseBasicParsing -Uri "$base/AccessNow-Setup.exe" -OutFile $setup
} catch {
    throw "Could not download AccessNow ($($_.Exception.Message)). See https://github.com/$repo/releases"
}

# a running copy would keep its files in use
Get-Process accessnow -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

Say "Installing (no admin rights needed)"
# the setup's default choices: share on the internet, start at login, keep awake
$p = Start-Process -FilePath $setup -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -Wait -PassThru
Remove-Item $setup -Force -ErrorAction SilentlyContinue
if ($p.ExitCode -ne 0) { throw "The setup failed (exit code $($p.ExitCode))." }

$exe = Join-Path $env:LOCALAPPDATA "AccessNow\accessnow.exe"
Say "AccessNow is installed (Start menu: AccessNow)"
if (-not $NoOpen -and (Test-Path $exe)) {
    Start-Process $exe
    Say "AccessNow is opening. If Windows Firewall asks, click Allow."
}
