<#
  install.ps1 - install (or update, or uninstall) zenbar for the current user.

  Copies zenbar.exe and zenbar_hook.dll to %LOCALAPPDATA%\Programs\zenbar,
  adds a Start menu entry (so Windows Search and zenbar's own launcher find
  "zenbar") and an entry under Settings > Apps (to uninstall it), then starts
  it. No admin rights needed.

  Where the files come from:
    - run from an unpacked release zip: the files next to this script;
    - run from the repo (tools\install.ps1): a fresh release build;
    - run on its own (irm <url> | iex): the latest GitHub release, downloaded.

  Usage:
    irm https://github.com/doniel-t/zenbar/releases/latest/download/install.ps1 | iex
    powershell -ExecutionPolicy Bypass -File install.ps1              install / update
    powershell -ExecutionPolicy Bypass -File install.ps1 -NoBuild     (repo) use the existing build
    powershell -ExecutionPolicy Bypass -File install.ps1 -Uninstall   remove it again

  Uninstalling keeps your settings (%USERPROFILE%\.config\zenbar).
  ZENBAR_REPO (owner/name) picks another GitHub repository to download from.
#>
param(
    [switch]$NoBuild,
    [switch]$Uninstall,
    [string]$Repo = $(if ($env:ZENBAR_REPO) { $env:ZENBAR_REPO } else { 'doniel-t/zenbar' })
)
$ErrorActionPreference = 'Stop'

$InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\zenbar'
$Exe = Join-Path $InstallDir 'zenbar.exe'
$Shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'zenbar.lnk'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\zenbar'
$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$ApprovedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$Files = 'zenbar.exe', 'zenbar_hook.dll'
# the release asset every release carries (see .github/workflows/release.yml)
$ReleaseZip = 'zenbar-windows-x64.zip'

# Stops a running zenbar and gives the taskbar back (a killed zenbar can't do that itself).
function Stop-Zenbar {
    $running = @(Get-Process zenbar -ErrorAction SilentlyContinue)
    if ($running.Count -eq 0) { return }
    Write-Host 'Stopping the running zenbar...'
    $exe = $running[0].Path
    $running | Stop-Process -Force
    $running | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
}

# Copies a file over one that may be in use: Explorer keeps zenbar_hook.dll
# loaded for a while after zenbar exits. A loaded file can't be overwritten,
# but it can be renamed out of the way.
function Copy-Replacing([string]$From, [string]$To) {
    try {
        Copy-Item $From $To -Force
    } catch {
        Rename-Item $To "$To.old-$(Get-Date -Format yyyyMMddHHmmss)"
        Copy-Item $From $To -Force
    }
}

function Test-Files([string]$Dir) {
    -not ($Files | Where-Object { -not (Test-Path (Join-Path $Dir $_)) })
}

# The folder holding the zenbar files to install.
function Get-Source {
    # an unpacked release (this script sits next to zenbar.exe)
    if ($PSScriptRoot -and (Test-Files $PSScriptRoot)) { return $PSScriptRoot }

    # the repo: build it
    if ($PSScriptRoot) {
        $repoDir = Split-Path $PSScriptRoot -Parent
        if (Test-Path (Join-Path $repoDir 'Cargo.toml')) {
            if (-not $NoBuild) {
                Write-Host 'Building zenbar (release)...'
                Push-Location $repoDir
                # cargo reports progress on stderr, which Windows PowerShell would treat as an error
                $ErrorActionPreference = 'Continue'
                try {
                    cargo build --release
                    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
                } finally {
                    $ErrorActionPreference = 'Stop'
                    Pop-Location
                }
            }
            $build = Join-Path $repoDir 'target\release'
            if (-not (Test-Files $build)) { throw "zenbar isn't built in $build (drop -NoBuild)" }
            return $build
        }
    }

    # nothing local (irm | iex): download the latest release
    $url = "https://github.com/$Repo/releases/latest/download/$ReleaseZip"
    $temp = Join-Path ([IO.Path]::GetTempPath()) "zenbar-install-$(Get-Random)"
    New-Item -ItemType Directory -Force $temp | Out-Null
    Write-Host "Downloading $url ..."
    $ProgressPreference = 'SilentlyContinue' # much faster downloads in Windows PowerShell
    Invoke-WebRequest $url -OutFile (Join-Path $temp $ReleaseZip) -UseBasicParsing
    Expand-Archive (Join-Path $temp $ReleaseZip) $temp -Force
    if (-not (Test-Files $temp)) { throw "the download doesn't contain $($Files -join ' and ')" }
    return $temp
}

if ($Uninstall) {
    Stop-Zenbar
    Remove-Item $Shortcut -ErrorAction SilentlyContinue
    Remove-ItemProperty $RunKey -Name zenbar -ErrorAction SilentlyContinue
    Remove-ItemProperty $ApprovedKey -Name zenbar -ErrorAction SilentlyContinue
    Remove-Item $UninstallKey -Recurse -ErrorAction SilentlyContinue
    try {
        Remove-Item $InstallDir -Recurse -Force
    } catch {
        Write-Warning "Some files in $InstallDir are still in use (Explorer holds zenbar_hook.dll for a while); delete the folder after signing out."
    }
    Write-Host 'zenbar is uninstalled. Your settings in %USERPROFILE%\.config\zenbar are kept.'
    return
}

$Source = Get-Source
Stop-Zenbar
New-Item -ItemType Directory -Force $InstallDir | Out-Null
Get-ChildItem $InstallDir -Filter '*.old-*' | Remove-Item -ErrorAction SilentlyContinue
foreach ($file in $Files) {
    Copy-Replacing (Join-Path $Source $file) (Join-Path $InstallDir $file)
}
# the uninstaller (Settings > Apps) runs this script from the install folder
$script = if (Test-Path (Join-Path $Source 'install.ps1')) { Join-Path $Source 'install.ps1' } else { $PSCommandPath }
if ($script -and ($script -ne (Join-Path $InstallDir 'install.ps1'))) {
    Copy-Item $script (Join-Path $InstallDir 'install.ps1') -Force
}

# Start menu entry: this is what Windows Search and zenbar's launcher find.
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($Shortcut)
$link.TargetPath = $Exe
$link.WorkingDirectory = $InstallDir
$link.Description = 'zenbar: an animated desktop shell for Windows 11'
$link.IconLocation = "$Exe,0"
$link.Save()

# Settings > Apps entry, so it can be uninstalled like any other app.
$version = (Get-Item $Exe).VersionInfo.ProductVersion
$sizeKb = [int]((Get-ChildItem $InstallDir -File | Measure-Object Length -Sum).Sum / 1KB)
New-Item $UninstallKey -Force | Out-Null
$values = @{
    DisplayName     = 'zenbar'
    DisplayVersion  = $version
    DisplayIcon     = $Exe
    InstallLocation = $InstallDir
    UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$InstallDir\install.ps1`" -Uninstall"
}
foreach ($name in $values.Keys) { Set-ItemProperty $UninstallKey -Name $name -Value $values[$name] }
Set-ItemProperty $UninstallKey -Name NoModify -Value 1 -Type DWord
Set-ItemProperty $UninstallKey -Name NoRepair -Value 1 -Type DWord
Set-ItemProperty $UninstallKey -Name EstimatedSize -Value $sizeKb -Type DWord

# Start it. On launch zenbar points its autostart entry (if you have it on)
# at this copy.
Start-Process $Exe
Write-Host "zenbar $version is installed in $InstallDir and running. Search for 'zenbar' to start it."
