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

  The Papirus icon theme (GPL-3.0, about 17 MB) can come along for the dock's
  icons: the script asks, or -IconPack / -NoIconPack decide (ZENBAR_ICONPACK=1
  or 0 for the irm | iex way). It goes to %USERPROFILE%\.config\zenbar\icons.

  Windows Defender sometimes mistakes zenbar for malware (it hooks the keyboard
  and Explorer and starts with Windows) and deletes it. The script can add a
  Defender exclusion for the install folder: it asks (default no), or
  -DefenderExclusion / -NoDefenderExclusion decide (ZENBAR_DEFENDER_EXCLUSION=1
  or 0). Adding it needs admin rights, so Windows asks for them. Uninstalling
  removes an exclusion the script added.

  Uninstalling keeps your settings (%USERPROFILE%\.config\zenbar).
  ZENBAR_REPO (owner/name) picks another GitHub repository to download from.
#>
param(
    [switch]$NoBuild,
    [switch]$Uninstall,
    [switch]$IconPack,
    [switch]$NoIconPack,
    [switch]$DefenderExclusion,
    [switch]$NoDefenderExclusion,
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
# where zenbar looks for icon themes (see src/sys/iconpack.rs)
$IconsDir = Join-Path $env:USERPROFILE '.config\zenbar\icons'
# present when this script added the Defender exclusion (so uninstall removes it)
$ExclusionMarker = Join-Path $InstallDir 'defender-exclusion'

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

    # nothing local (irm | iex): download the latest release, into the
    # install folder (a Defender exclusion for it covers the download too)
    $url = "https://github.com/$Repo/releases/latest/download/$ReleaseZip"
    $temp = Join-Path $InstallDir "download-$(Get-Random)"
    New-Item -ItemType Directory -Force $temp | Out-Null
    Write-Host "Downloading $url ..."
    $ProgressPreference = 'SilentlyContinue' # much faster downloads in Windows PowerShell
    Invoke-WebRequest $url -OutFile (Join-Path $temp $ReleaseZip) -UseBasicParsing
    Expand-Archive (Join-Path $temp $ReleaseZip) $temp -Force
    if (-not (Test-Files $temp)) { throw "the download doesn't contain $($Files -join ' and ')" }
    return $temp
}

# Whether to add a Windows Defender exclusion for the install folder: the
# switches or ZENBAR_DEFENDER_EXCLUSION decide; otherwise ask (default no),
# unless an earlier install already added it or nobody can answer.
function Test-WantDefenderExclusion {
    if ($NoDefenderExclusion -or $env:ZENBAR_DEFENDER_EXCLUSION -eq '0') { return $false }
    if ($DefenderExclusion -or $env:ZENBAR_DEFENDER_EXCLUSION -eq '1') { return $true }
    if (Test-Path $ExclusionMarker) { return $false }
    Write-Host ''
    Write-Host 'Windows Defender sometimes mistakes zenbar for malware (it hooks the keyboard and Explorer'
    Write-Host 'and starts with Windows) and deletes it. An exclusion for the zenbar folder prevents that,'
    Write-Host 'but Defender then no longer scans that folder.'
    try {
        $answer = Read-Host "Add a Defender exclusion for $InstallDir? Windows will ask for admin rights. [y/N]"
    } catch {
        return $false # a non-interactive session
    }
    return $answer -match '^\s*y'
}

# Runs one Windows Defender command with admin rights (Windows asks for them).
# True when it worked; false when it failed or admin rights were refused.
function Invoke-DefenderCommand([string]$Command) {
    # encoded, so paths with spaces or quotes survive the command line
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($Command))
    try {
        $process = Start-Process powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden `
            -ArgumentList '-NoProfile', '-EncodedCommand', $encoded
        return $process.ExitCode -eq 0
    } catch {
        return $false # the admin prompt was cancelled
    }
}

# The PowerShell text for a path, quoted.
function Format-Literal([string]$Text) {
    "'" + $Text.Replace("'", "''") + "'"
}

function Add-DefenderExclusion {
    Write-Host 'Adding the Defender exclusion (confirm the admin prompt)...'
    $command = "Add-MpPreference -ExclusionPath $(Format-Literal $InstallDir); exit [int](-not `$?)"
    if (Invoke-DefenderCommand $command) {
        New-Item -ItemType Directory -Force $InstallDir | Out-Null
        Set-Content $ExclusionMarker $InstallDir
        Write-Host "Defender no longer scans $InstallDir."
    } else {
        Write-Warning "The Defender exclusion wasn't added (admin rights refused, or Defender isn't the active antivirus). See the README's 'Windows Defender' section to add it by hand."
    }
}

function Remove-DefenderExclusion {
    if (-not (Test-Path $ExclusionMarker)) { return }
    Write-Host 'Removing the Defender exclusion this installer added (confirm the admin prompt)...'
    $command = "Remove-MpPreference -ExclusionPath $(Format-Literal $InstallDir); exit [int](-not `$?)"
    if (-not (Invoke-DefenderCommand $command)) {
        Write-Warning "The Defender exclusion for $InstallDir is still there; remove it in Windows Security > Virus & threat protection > Manage settings > Exclusions."
    }
}

# Whether to download the Papirus icon theme: the switches or ZENBAR_ICONPACK
# decide; otherwise ask, unless it's already there or nobody can answer.
function Test-WantIconPack {
    if ($NoIconPack -or $env:ZENBAR_ICONPACK -eq '0') { return $false }
    if ($IconPack -or $env:ZENBAR_ICONPACK -eq '1') { return $true }
    if (Test-Path (Join-Path $IconsDir 'papirus\Papirus\64x64\apps')) { return $false }
    try {
        $answer = Read-Host 'Also download the Papirus icon theme for the dock''s app icons (about 17 MB, GPL-3.0)? [Y/n]'
    } catch {
        return $false # a non-interactive session
    }
    return $answer -notmatch '^\s*n'
}

# Downloads the newest Papirus release and unpacks only what zenbar uses:
# the 64 px app icons, the monochrome 22 px app and tray icons, and the licence.
function Install-IconPack([string]$Target) {
    $ProgressPreference = 'SilentlyContinue'
    $latest = Invoke-RestMethod 'https://api.github.com/repos/PapirusDevelopmentTeam/papirus-icon-theme/releases/latest'
    $tag = $latest.tag_name
    Write-Host "Downloading the Papirus icon theme $tag..."
    $zip = Join-Path ([IO.Path]::GetTempPath()) "papirus-$tag-$(Get-Random).zip"
    Invoke-WebRequest "https://github.com/PapirusDevelopmentTeam/papirus-icon-theme/archive/refs/tags/$tag.zip" -OutFile $zip -UseBasicParsing
    $keep = 'Papirus/64x64/apps/', 'Papirus/22x22/symbolic/apps/', 'Papirus/22x22/panel/'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    $made = New-Object 'System.Collections.Generic.HashSet[string]'
    $count = 0
    try {
        foreach ($entry in $archive.Entries) {
            if ($entry.FullName.EndsWith('/')) { continue }
            # entries start with "papirus-icon-theme-<version>/"
            $rel = $entry.FullName.Substring($entry.FullName.IndexOf('/') + 1)
            $wanted = ($rel -eq 'LICENSE') -or @($keep | Where-Object { $rel.StartsWith($_) }).Count -gt 0
            if (-not $wanted) { continue }
            # symlinks come out as small text files naming their target; zenbar follows those
            $dest = Join-Path $Target ($rel -replace '/', '\')
            $dir = Split-Path $dest
            if ($made.Add($dir)) { New-Item -ItemType Directory -Force $dir | Out-Null }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest, $true)
            $count++
        }
    } finally {
        $archive.Dispose()
        Remove-Item $zip -ErrorAction SilentlyContinue
    }
    Write-Host "Papirus $tag ($count icons) is in $Target"
}

if ($Uninstall) {
    Stop-Zenbar
    Remove-DefenderExclusion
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

# The Defender exclusion first, so Defender can't remove the files while
# they're downloaded or copied.
if (Test-WantDefenderExclusion) {
    Add-DefenderExclusion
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
# a downloaded release has been copied: drop the download
if ((Split-Path $Source -Leaf) -like 'download-*') {
    Remove-Item $Source -Recurse -Force -ErrorAction SilentlyContinue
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

# The icon theme, before zenbar starts (it reads the icons once at start).
if (Test-WantIconPack) {
    try {
        Install-IconPack (Join-Path $IconsDir 'papirus')
    } catch {
        Write-Warning "Couldn't get the Papirus icon theme ($_). zenbar uses the apps' own icons; run the installer again with -IconPack to retry."
    }
}

# Start it. On launch zenbar points its autostart entry (if you have it on)
# at this copy.
Start-Process $Exe
Write-Host "zenbar $version is installed in $InstallDir and running. Search for 'zenbar' to start it."
