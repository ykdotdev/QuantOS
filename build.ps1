<#
.SYNOPSIS
  QuantOS ISO builder: turns an official Windows 11 ISO you downloaded from Microsoft into a
  lighter one. Nothing from Microsoft is downloaded or redistributed by this script.

.DESCRIPTION
  Most people use Build.cmd, which opens the builder window (QuantOS-Builder.ps1). That window
  saves your choices to a settings file and runs this script with -Config.

  From an admin PowerShell you can also run it directly:
    .\build.ps1 -Iso D:\Win11.iso -Edition "Windows 11 Home"
    .\build.ps1 -Config my-settings.json
    .\build.ps1 -Config my-settings.json -Edition "Windows 11 Pro" -FileManager

  Anything not set uses the defaults in catalog.psd1: Defender on, automatic updates, search on.

.PARAMETER Config       Settings file saved by the builder window (JSON).
.PARAMETER Iso          Official Windows 11 ISO (x64).
.PARAMETER Edition      Edition to keep, e.g. "Windows 11 Home". Pick the one your licence is for.
.PARAMETER Output       Where to write the new ISO. Default: next to the source, "<name>-slim.iso".
.PARAMETER UserName     Local account created during setup (you set its password at first sign-in).
.PARAMETER Defender     Keep | Off. Off means NO antivirus at all.
.PARAMETER Updates      Auto | Manual. Manual: Windows only updates when you click "Check for updates".
.PARAMETER Search       Full | NoIndexer (Start still finds apps; no background file indexing) | Off.
.PARAMETER FileManager  Install the QuantOS file manager (beta) for folders, drives and Win+E.
.PARAMETER RemoveStore  Also remove the Microsoft Store.
.PARAMETER NoHardwareBypass  Keep Windows 11's TPM 2.0 / Secure Boot / CPU / RAM checks during setup.
.PARAMETER WorkDir      Scratch folder, needs about 20 GB free. Deleted afterwards.
#>
[CmdletBinding()]
param(
  [string]$Config,
  [string]$Iso,
  [string]$Edition,
  [string]$Output,
  [string]$UserName,
  [ValidateSet('Keep', 'Off')][string]$Defender,
  [ValidateSet('Auto', 'Manual')][string]$Updates,
  [ValidateSet('Full', 'NoIndexer', 'Off')][string]$Search,
  [switch]$FileManager,
  [switch]$RemoveStore,
  [switch]$NoHardwareBypass,
  [switch]$ValidateOnly,   # print the resolved plan and stop (no admin needed)
  [string]$WorkDir = "$env:SystemDrive\QuantOSBuild"
)

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$stepNo = 0
$steps = 9
function Step($t) { $script:stepNo++; Write-Host "`n[STEP $script:stepNo/$steps] $t" -ForegroundColor Cyan }
# reg.exe without letting its error text stop the script; returns the exit code and message
function Invoke-Reg([string[]]$a) {
  $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
  $txt = (& reg.exe @a 2>&1 | ForEach-Object { "$_" }) -join ' '
  $code = $LASTEXITCODE; $ErrorActionPreference = $old
  [pscustomobject]@{ Code = $code; Text = $txt.Trim() }
}
function Mount-Hive([string]$name, [string]$file) {
  for ($i = 1; $i -le 6; $i++) {
    [gc]::Collect(); $r = Invoke-Reg 'load', "HKLM\$name", $file
    if ($r.Code -eq 0) { return }
    Write-Host "  opening $(Split-Path $file -Leaf) refused (try $i of 6): $($r.Text)"
    Start-Sleep 5
  }
  throw "Windows refused to open the image's registry file $file ($($r.Text)). If you use antivirus other than Defender, pause it and build again."
}
function Dismount-Hives {
  foreach ($h in 'zNTUSER', 'zSYSTEM', 'zSOFTWARE') {
    for ($i = 1; $i -le 5 -and (Test-Path "Registry::HKEY_LOCAL_MACHINE\$h"); $i++) {
      [gc]::Collect(); [gc]::WaitForPendingFinalizers(); Start-Sleep 1
      $r = Invoke-Reg 'unload', "HKLM\$h"
      if ($r.Code -ne 0) { Write-Host "  closing $h refused (try $i): $($r.Text)"; Start-Sleep 2 }
    }
  }
}
$script:regWarnings = 0
# Runs an external tool. Its error-output text becomes ordinary log lines instead of stopping the script
# (the builder window captures all output, which makes PowerShell 5.1 treat any such text as an error);
# callers check $LASTEXITCODE.
function Quiet([scriptblock]$sb) {
  $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
  try { & $sb 2>&1 | ForEach-Object { "$_" } } finally { $ErrorActionPreference = $old }
}

Write-Host "QuantOS ISO builder" -ForegroundColor White
Write-Host "Not affiliated with Microsoft. You need a valid Windows licence for the edition you install."

# ---------- settings: catalog defaults, then the settings file, then command-line options ----------
$catalog = Import-PowerShellDataFile (Join-Path $here 'catalog.psd1')
$cfg = @{
  Iso = ''; Edition = ''; Output = ''; UserName = 'User'
  Defender = 'Keep'; Updates = 'Auto'; Search = 'Full'; FileManager = $false; HardwareBypass = $true
  Apps = @($catalog.Apps | Where-Object Default | ForEach-Object Id)
  Components = @($catalog.Components | Where-Object Default | ForEach-Object Id)
  Tweaks = @{}
}
foreach ($t in $catalog.Tweaks) { $cfg.Tweaks[$t.Id] = [bool]$t.Default }
if ($Config) {
  $j = Get-Content $Config -Raw | ConvertFrom-Json
  foreach ($k in 'Iso', 'Edition', 'Output', 'UserName', 'Defender', 'Updates', 'Search', 'FileManager', 'HardwareBypass') {
    if ($null -ne $j.$k -and "$($j.$k)" -ne '') { $cfg[$k] = $j.$k }
  }
  if ($null -ne $j.Apps) { $cfg.Apps = @($j.Apps) }
  if ($null -ne $j.Components) { $cfg.Components = @($j.Components) }
  if ($j.Tweaks) { foreach ($p in $j.Tweaks.PSObject.Properties) { $cfg.Tweaks[$p.Name] = [bool]$p.Value } }
}
foreach ($k in 'Iso', 'Edition', 'Output', 'UserName', 'Defender', 'Updates', 'Search') {
  if ($PSBoundParameters.ContainsKey($k)) { $cfg[$k] = $PSBoundParameters[$k] }
}
if ($FileManager) { $cfg.FileManager = $true }
if ($NoHardwareBypass) { $cfg.HardwareBypass = $false }
if ($RemoveStore) { $cfg.Apps += 'Microsoft.WindowsStore', 'Microsoft.StorePurchaseApp' }
$T = $cfg.Tweaks
function On($id) { [bool]$T[$id] }

if (-not $cfg.Iso) { throw 'No ISO given. Use the builder window (Build.cmd), or -Iso / -Config.' }
if (-not (Test-Path $cfg.Iso)) { throw "ISO not found: $($cfg.Iso)" }
$IsoPath = (Resolve-Path $cfg.Iso).Path
if ($cfg.UserName -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]{0,19}$' -or $cfg.UserName -in 'Administrator', 'Guest', 'DefaultAccount') {
  throw "Account name '$($cfg.UserName)': use letters, digits, . _ - (up to 20 characters), not Administrator or Guest."
}
$OutputPath = if ($cfg.Output) { $cfg.Output } else { Join-Path (Split-Path $IsoPath) (([IO.Path]::GetFileNameWithoutExtension($IsoPath)) + '-slim.iso') }

if ($ValidateOnly) {
  [ordered]@{ Iso = $IsoPath; Edition = $cfg.Edition; Output = $OutputPath; UserName = $cfg.UserName; Defender = $cfg.Defender
    Updates = $cfg.Updates; Search = $cfg.Search; FileManager = [bool]$cfg.FileManager; HardwareBypass = [bool]$cfg.HardwareBypass
    Apps = $cfg.Apps; Components = $cfg.Components; TweaksOn = @($T.Keys | Where-Object { $T[$_] } | Sort-Object); TweaksOff = @($T.Keys | Where-Object { -not $T[$_] } | Sort-Object) } |
    ConvertTo-Json -Depth 4
  return
}
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) { throw 'Run this from an administrator PowerShell, or use Build.cmd.' }

# ---------- tools ----------
$oscdimg = @(
  "${env:ProgramFiles(x86)}\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
  "${env:ProgramFiles}\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe",
  (Join-Path $here 'oscdimg.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $oscdimg) {
  throw ("oscdimg.exe (Microsoft's ISO writer) was not found. Install the Windows ADK and tick only " +
         "'Deployment Tools': https://learn.microsoft.com/windows-hardware/get-started/adk-install " +
         "(or: winget install Microsoft.WindowsADK). Then run this again.")
}
$exe = @((Join-Path $here 'quantos.exe'), (Join-Path $here 'filemanager\target\release\quantos.exe')) |
  Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $exe) {
  if ($cfg.FileManager) { throw 'The file manager option needs quantos.exe next to build.ps1 (it is in the release zip).' }
  Write-Warning 'quantos.exe not found next to build.ps1: the file-cache cap is skipped.'
}

$drive = (Split-Path -Qualifier ([IO.Path]::GetFullPath($WorkDir))).TrimEnd(':')
if ((Get-PSDrive $drive).Free -lt 20GB) { throw "Need about 20 GB free on ${drive}: for $WorkDir." }
$src = Join-Path $WorkDir 'iso'
$mnt = Join-Path $WorkDir 'mount'
$single = Join-Path $WorkDir 'single.wim'

# ---------- cleanup from an earlier failed run ----------
Dismount-Hives
if (Get-WindowsImage -Mounted | Where-Object Path -eq $mnt) { Dismount-WindowsImage -Path $mnt -Discard | Out-Null }
Clear-WindowsCorruptMountPoint | Out-Null
if (Test-Path $WorkDir) { Remove-Item $WorkDir -Recurse -Force }
New-Item -ItemType Directory -Force $WorkDir, $src, $mnt | Out-Null
Start-Transcript -Path (Join-Path (Split-Path $OutputPath) 'quantos-build.log') | Out-Null

try {
  # ---------- 1. copy ISO ----------
  Step "Copying the ISO"
  $disk = Mount-DiskImage -ImagePath $IsoPath -PassThru
  $drv = ($disk | Get-Volume).DriveLetter + ':\'
  robocopy $drv $src /E /NFL /NDL /NJH /NJS /R:1 /W:1 | Out-Null
  Dismount-DiskImage -ImagePath $IsoPath | Out-Null
  attrib -r "$src\*" /s /d | Out-Null
  $wim = Join-Path $src 'sources\install.wim'
  if (-not (Test-Path $wim)) {
    $wim = Join-Path $src 'sources\install.esd'
    if (-not (Test-Path $wim)) { throw 'This ISO has no sources\install.wim or install.esd: is it a Windows 11 installation ISO?' }
  }

  # ---------- 2. edition ----------
  Step "Checking the edition"
  $images = @(Get-WindowsImage -ImagePath $wim)
  if (-not $cfg.Edition) { throw ("Choose an edition. This ISO has: " + (($images.ImageName | ForEach-Object { "'$_'" }) -join ', ')) }
  $img = $images | Where-Object ImageName -eq $cfg.Edition
  if (-not $img) { throw "Edition '$($cfg.Edition)' is not in this ISO. It has: $($images.ImageName -join ', ')" }
  $info = Get-WindowsImage -ImagePath $wim -Index $img.ImageIndex
  if ($info.Architecture -ne 9) { throw 'Only x64 (amd64) ISOs are supported.' }
  $lang = @($info.Languages)[[int]$info.DefaultLanguageIndex]
  if (-not $lang) { $lang = 'en-US' }
  Write-Host "Edition: $($cfg.Edition)  (build $($info.Version), language $lang)"
  Write-Host ("Account '{0}', Defender {1}, updates {2}, search {3}, file manager {4}, hardware checks {5}" -f `
    $cfg.UserName, $cfg.Defender, $cfg.Updates, $cfg.Search, $(if ($cfg.FileManager) { 'yes' } else { 'no' }), $(if ($cfg.HardwareBypass) { 'bypassed' } else { 'kept' }))
  Write-Host ("Removing {0} apps and {1} components; settings on: {2}" -f $cfg.Apps.Count, $cfg.Components.Count, (($T.Keys | Where-Object { $T[$_] } | Sort-Object) -join ', '))

  # ---------- 3. mount ----------
  Step "Extracting and mounting the image (several minutes)"
  Export-WindowsImage -SourceImagePath $wim -SourceIndex $img.ImageIndex -DestinationImagePath $single -CompressionType max | Out-Null
  Mount-WindowsImage -ImagePath $single -Index 1 -Path $mnt | Out-Null

  # ---------- 4. apps ----------
  Step "Removing apps"
  # dism.exe rather than Get-AppxProvisionedPackage: the cmdlet fails on some newer images
  $out = Quiet { & dism.exe /English /Image:$mnt /Get-ProvisionedAppxPackages }
  if ($LASTEXITCODE -ne 0) {
    $out | Select-Object -Last 4 | Write-Host
    throw ("DISM could not read the image (exit $LASTEXITCODE). If you started the builder from inside another app " +
           "(an IDE, a terminal inside an app), start Build.cmd from File Explorer instead. Details: C:\Windows\Logs\DISM\dism.log")
  }
  $pkgs = foreach ($line in $out) {
    # PackageName is "<DisplayName>_<version>_<arch>_~_<publisher id>"
    if ($line -match '^PackageName\s*:\s*(\S+)') { [pscustomobject]@{ DisplayName = ($Matches[1] -split '_')[0]; PackageName = $Matches[1] } }
  }
  foreach ($p in $pkgs) {
    if ($cfg.Apps -contains $p.DisplayName) {
      Quiet { & dism.exe /English /Image:$mnt /Remove-ProvisionedAppxPackage /PackageName:$($p.PackageName) } | Out-Null
      if ($LASTEXITCODE -eq 0) { Write-Host "  - $($p.DisplayName)" } else { Write-Warning "  could not remove $($p.DisplayName)" }
    }
  }

  # ---------- 5. components ----------
  Step "Removing optional components"
  $want = @($catalog.Components | Where-Object { $cfg.Components -contains $_.Id })
  if ($want | Where-Object Kind -eq 'Capability') {
    $out = Quiet { & dism.exe /English /Image:$mnt /Get-Capabilities }
    $installed = @()
    $id = $null
    foreach ($line in $out) {
      if ($line -match '^Capability Identity\s*:\s*(\S+)') { $id = $Matches[1] }
      elseif ($line -match '^State\s*:\s*Installed' -and $id) { $installed += $id; $id = $null }
    }
    foreach ($c in $want | Where-Object Kind -eq 'Capability') {
      foreach ($name in $installed | Where-Object { $_ -like "$($c.Id)*" }) {
        Quiet { & dism.exe /English /Image:$mnt /Remove-Capability /CapabilityName:$name } | Out-Null
        if ($LASTEXITCODE -eq 0) { Write-Host "  - $name" } else { Write-Warning "  could not remove $name" }
      }
    }
  }
  foreach ($f in $want | Where-Object Kind -eq 'Feature') {
    $names = @($f.Id); if ($f.Id -eq 'MicrosoftWindowsPowerShellV2Root') { $names += 'MicrosoftWindowsPowerShellV2' }
    foreach ($n in $names) {
      Quiet { & dism.exe /English /Image:$mnt /Disable-Feature /FeatureName:$n /Remove } | Out-Null
      if ($LASTEXITCODE -in 0, 3010) { Write-Host "  - $n" }
    }
  }
  if ($cfg.Components -contains 'OneDriveSetup') {
    foreach ($f in "$mnt\Windows\System32\OneDriveSetup.exe", "$mnt\Windows\SysWOW64\OneDriveSetup.exe") {
      if (Test-Path $f) { Quiet { takeown /f $f; icacls $f /grant '*S-1-5-32-544:F' } | Out-Null; Remove-Item $f -Force; Write-Host "  - $(Split-Path $f -Leaf)" }
    }
  }
  # Edge, its updater and the Edge-based Copilot app are plain folders in the image
  function Remove-Folder([string]$p) {
    if (-not (Test-Path $p)) { return }
    Remove-Item $p -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path $p) {
      Quiet { takeown /f $p /r; icacls $p /grant '*S-1-5-32-544:F' /t /c /q } | Out-Null
      Remove-Item $p -Recurse -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path $p) { Write-Warning "could not fully remove $p" } else { Write-Host "  - $($p.Substring($mnt.Length))" }
  }
  $ms = "$mnt\Program Files (x86)\Microsoft"
  if ($cfg.Components -contains 'Edge') {
    foreach ($d in 'Edge', 'EdgeCore', 'EdgeUpdate') { Remove-Folder "$ms\$d" }
    foreach ($l in "$mnt\ProgramData\Microsoft\Windows\Start Menu\Programs\Microsoft Edge.lnk",
      "$mnt\Users\Public\Desktop\Microsoft Edge.lnk", "$mnt\Users\Default\Desktop\Microsoft Edge.lnk") { Remove-Item $l -Force -ErrorAction SilentlyContinue }
    Get-ChildItem "$mnt\Windows\System32\Tasks" -Filter 'MicrosoftEdgeUpdate*' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
  }
  if ($cfg.Components -contains 'EdgeWebView') { Remove-Folder "$ms\EdgeWebView" }
  if ($cfg.Apps -contains 'Microsoft.Copilot') { Remove-Folder "$ms\Copilot" }
  if ($cfg.Components -contains 'WinRE') {
    $re = "$mnt\Windows\System32\Recovery\Winre.wim"
    if (Test-Path $re) { Quiet { takeown /f $re; icacls $re /grant '*S-1-5-32-544:F' } | Out-Null; Remove-Item $re -Force; Write-Host '  - recovery environment' }
  }

  # ---------- 6. offline registry ----------
  Step "Applying settings"
  Mount-Hive zSOFTWARE "$mnt\Windows\System32\config\SOFTWARE"
  Mount-Hive zSYSTEM "$mnt\Windows\System32\config\SYSTEM"
  Mount-Hive zNTUSER "$mnt\Users\Default\ntuser.dat"
  function Set-Reg([string]$key, [string]$name, $val, [string]$type = 'REG_DWORD') {
    $r = Invoke-Reg 'add', $key, '/v', $name, '/t', $type, '/d', "$val", '/f'
    if ($r.Code -ne 0) { $script:regWarnings++; Write-Warning "could not set $key\$name ($($r.Text)); continuing" }
  }
  $P = 'HKLM\zSOFTWARE\Policies\Microsoft'
  $U = 'HKLM\zNTUSER\Software\Microsoft\Windows\CurrentVersion'
  $A = "$U\Explorer\Advanced"

  # always: local account setup without forcing a Microsoft account
  Set-Reg 'HKLM\zSOFTWARE\Microsoft\Windows\CurrentVersion\OOBE' BypassNRO 1
  if (On 'NoReservedStorage') {
    # set offline so Setup never creates the ~2-7 GB reserve; the online DISM switch at first sign-in
    # fails with 0x800f0978 while servicing is still busy
    Set-Reg 'HKLM\zSOFTWARE\Microsoft\Windows\CurrentVersion\ReserveManager' ShippedWithReserves 0
    Set-Reg 'HKLM\zSOFTWARE\Microsoft\Windows\CurrentVersion\ReserveManager' PassedPolicy 0
  }
  if ($cfg.Components -contains 'Edge') {
    # stop Windows Update and the Store from putting Edge (and the Copilot app it brings) back
    Set-Reg 'HKLM\zSOFTWARE\Microsoft\EdgeUpdate' DoNotUpdateToEdgeWithChromium 1
    Set-Reg "HKLM\zSOFTWARE\Policies\Microsoft\EdgeUpdate" InstallDefault 0
    Set-Reg "HKLM\zSOFTWARE\Policies\Microsoft\EdgeUpdate" 'Install{56EB18F8-B008-4CBD-B6D2-8C97FE7E9062}' 0
    Set-Reg "HKLM\zSOFTWARE\Policies\Microsoft\EdgeUpdate" UpdateDefault 0
    foreach ($s in 'edgeupdate', 'edgeupdatem', 'MicrosoftEdgeElevationService') {
      if (Test-Path "Registry::HKEY_LOCAL_MACHINE\zSYSTEM\ControlSet001\Services\$s") { Set-Reg "HKLM\zSYSTEM\ControlSet001\Services\$s" Start 4 }
    }
    Write-Host '  Edge removed and blocked from reinstalling'
  }
  if ($cfg.Components -contains 'OneDriveSetup') {
    Remove-ItemProperty 'Registry::HKEY_LOCAL_MACHINE\zNTUSER\Software\Microsoft\Windows\CurrentVersion\Run' -Name OneDriveSetup -ErrorAction SilentlyContinue
  }
  if (On 'NoAds') {
    Set-Reg "$P\Windows\CloudContent" DisableWindowsConsumerFeatures 1
    Set-Reg "$P\Windows\CloudContent" DisableCloudOptimizedContent 1
    Set-Reg "$P\Windows\CloudContent" DisableConsumerAccountStateContent 1
    Set-Reg "$P\Windows\AdvertisingInfo" DisabledByGroupPolicy 1
    foreach ($v in 'ContentDeliveryAllowed', 'FeatureManagementEnabled', 'OemPreInstalledAppsEnabled', 'PreInstalledAppsEnabled',
      'PreInstalledAppsEverEnabled', 'SilentInstalledAppsEnabled', 'SoftLandingEnabled', 'SystemPaneSuggestionsEnabled',
      'SubscribedContentEnabled', 'RotatingLockScreenEnabled', 'RotatingLockScreenOverlayEnabled',
      'SubscribedContent-310093Enabled', 'SubscribedContent-338387Enabled', 'SubscribedContent-338388Enabled',
      'SubscribedContent-338389Enabled', 'SubscribedContent-338393Enabled', 'SubscribedContent-353694Enabled',
      'SubscribedContent-353696Enabled', 'SubscribedContent-353698Enabled') { Set-Reg "$U\ContentDeliveryManager" $v 0 }
    Set-Reg "$U\AdvertisingInfo" Enabled 0
    Set-Reg "$U\Privacy" TailoredExperiencesWithDiagnosticDataEnabled 0
    Set-Reg "$U\UserProfileEngagement" ScoobeSystemSettingEnabled 0
    Set-Reg $A Start_IrisRecommendations 0
    Set-Reg $A ShowSyncProviderNotifications 0
    Write-Host '  ads and suggestions off'
  }
  if (On 'NoTelemetry') {
    # the telemetry level itself is set at first sign-in (setup can fail when it is set offline)
    Set-Reg "$P\Windows\DataCollection" DoNotShowFeedbackNotifications 1
    Set-Reg "$P\Windows\AppCompat" DisableInventory 1
    Write-Host '  feedback prompts and inventory collection off'
  }
  if (On 'NoActivity') {
    Set-Reg "$P\Windows\System" PublishUserActivities 0
    Set-Reg "$P\Windows\System" EnableActivityFeed 0
    Set-Reg "$P\InputPersonalization" AllowInputPersonalization 0
    Set-Reg $A Start_TrackDocs 0
    Write-Host '  activity history off'
  }
  if (On 'NoCopilot') {
    Set-Reg "$P\Windows\WindowsCopilot" TurnOffWindowsCopilot 1
    Set-Reg 'HKLM\zNTUSER\Software\Policies\Microsoft\Windows\WindowsCopilot' TurnOffWindowsCopilot 1
    Set-Reg "$P\Windows\WindowsAI" DisableAIDataAnalysis 1
    Set-Reg "$P\Windows\WindowsAI" AllowRecallEnablement 0
    Set-Reg $A ShowCopilotButton 0
    Write-Host '  Copilot and Recall off'
  }
  if (On 'NoWidgets') { Set-Reg "$P\Dsh" AllowNewsAndInterests 0; Set-Reg $A TaskbarDa 0; Write-Host '  Widgets off' }
  if (On 'NoWebSearch') {
    Set-Reg "$P\Windows\Windows Search" AllowCortana 0
    Set-Reg "$P\Windows\Windows Search" DisableWebSearch 1
    Set-Reg "$P\Windows\Windows Search" ConnectedSearchUseWeb 0
    Set-Reg 'HKLM\zNTUSER\Software\Policies\Microsoft\Windows\Explorer' DisableSearchBoxSuggestions 1
    Set-Reg "$U\Search" BingSearchEnabled 0
    Write-Host '  web results in search off'
  }
  if (On 'CleanTaskbar') {
    Set-Reg $A TaskbarMn 0; Set-Reg $A ShowTaskViewButton 0; Set-Reg $A ShowCopilotButton 0; Set-Reg $A TaskbarDa 0
    Set-Reg "$U\Search" SearchboxTaskbarMode 0
    Write-Host '  taskbar tidied'
  }
  if (On 'ShowExtensions') { Set-Reg $A HideFileExt 0 }
  if (On 'ExplorerThisPC') { Set-Reg $A LaunchTo 1 }
  if (On 'LightEffects') {
    Set-Reg "$U\Explorer\VisualEffects" VisualFXSetting 3
    Set-Reg 'HKLM\zNTUSER\Control Panel\Desktop' MenuShowDelay 0 REG_SZ
    Set-Reg 'HKLM\zNTUSER\Control Panel\Desktop' UserPreferencesMask '9012038010000000' REG_BINARY
    Set-Reg 'HKLM\zNTUSER\Control Panel\Desktop\WindowMetrics' MinAnimate 0 REG_SZ
    Set-Reg $A TaskbarAnimations 0; Set-Reg $A ListviewAlphaSelect 0; Set-Reg $A ListviewShadow 0
    Set-Reg "$U\Explorer\Serialize" StartupDelayInMSec 0
    Set-Reg 'HKLM\zNTUSER\Software\Microsoft\Windows\DWM' EnableAeroPeek 0
    Write-Host '  lighter visual effects'
  }
  if (On 'NoBackgroundApps') { Set-Reg "$U\BackgroundAccessApplications" GlobalUserDisabled 1; Write-Host '  background apps off' }
  if (On 'NoGameDVR') {
    Set-Reg "$U\GameDVR" AppCaptureEnabled 0
    Set-Reg 'HKLM\zNTUSER\System\GameConfigStore' GameDVR_Enabled 0
    Set-Reg "$P\Windows\GameDVR" AllowGameDVR 0
    Write-Host '  Game DVR off'
  }
  if ($cfg.Search -eq 'Off') { Set-Reg "$P\Windows\Windows Search" DisableSearch 1; Write-Host '  search off' }
  if ($cfg.Updates -eq 'Manual') {
    Set-Reg "$P\Windows\WindowsUpdate\AU" NoAutoUpdate 1
    Set-Reg "$P\Windows\DeliveryOptimization" DODownloadMode 0
    Set-Reg "$P\WindowsStore" AutoDownload 2
    Write-Host '  Windows Update manual'
  }
  if ($cfg.Defender -eq 'Off') {
    # must be done offline: tamper protection blocks it once Windows runs
    Set-Reg "$P\Windows Defender" DisableAntiSpyware 1
    Set-Reg "$P\Windows Defender\Real-Time Protection" DisableRealtimeMonitoring 1
    # Security Center (wscsvc) and the Windows Security service stay on: without them the Windows Security
    # app can't show or manage the firewall. The original values are saved so QuantOS Settings can restore Defender.
    $script:defenderDefaults = [ordered]@{}
    foreach ($s in 'WinDefend', 'WdNisSvc', 'WdNisDrv', 'WdFilter', 'WdBoot', 'MDCoreSvc', 'Sense', 'webthreatdefsvc', 'webthreatdefusersvc') {
      $k = "Registry::HKEY_LOCAL_MACHINE\zSYSTEM\ControlSet001\Services\$s"
      if (Test-Path $k) {
        $script:defenderDefaults[$s] = (Get-ItemProperty $k -Name Start -ErrorAction SilentlyContinue).Start
        Set-Reg "HKLM\zSYSTEM\ControlSet001\Services\$s" Start 4
      }
    }
    Remove-ItemProperty 'Registry::HKEY_LOCAL_MACHINE\zSOFTWARE\Microsoft\Windows\CurrentVersion\Run' -Name SecurityHealth -ErrorAction SilentlyContinue
    Write-Host '  Defender OFF'
  }
  Dismount-Hives
  if ($script:regWarnings) { Write-Host "  $($script:regWarnings) setting(s) could not be written; see the warnings above" }

  # ---------- 7. first sign-in scripts ----------
  Step "Adding first sign-in setup"
  $scripts = "$mnt\Windows\Setup\Scripts"
  New-Item -ItemType Directory -Force $scripts | Out-Null
  Copy-Item (Join-Path $here 'image\firstboot.ps1'), (Join-Path $here 'image\slim-mem.ps1') $scripts -Force
  $tools = Join-Path $scripts 'Tools'
  New-Item -ItemType Directory -Force $tools | Out-Null
  Copy-Item (Join-Path $here 'tools\*') $tools -Recurse -Force
  # compiled here so the first sign-in screen opens sooner (it compiles wave.cs itself if this fails)
  try {
    Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $here 'tools\ui\wave.cs'))) -OutputAssembly (Join-Path $tools 'ui\wave.dll') `
      -ReferencedAssemblies PresentationFramework, PresentationCore, WindowsBase, System.Xaml -ErrorAction Stop
  } catch { Write-Warning "wave.dll not compiled: $_" }
  Copy-Item (Join-Path $here 'image\slim-mem.ps1') $tools -Force   # QuantOS Settings re-applies it from here
  if ($script:defenderDefaults) { $script:defenderDefaults | ConvertTo-Json | Set-Content (Join-Path $tools 'defender-defaults.json') }
  if ($exe) { Copy-Item $exe $scripts -Force; Copy-Item $exe $tools -Force }
  @{ Search = $cfg.Search; FileManager = [bool]$cfg.FileManager; Defender = $cfg.Defender; Updates = $cfg.Updates; Tweaks = $T } |
    ConvertTo-Json | Set-Content (Join-Path $scripts 'quantos.json')

  # ---------- 8. commit ----------
  if (On 'CleanupImage') {
    Step "Shrinking the image (10-30 minutes)"
    $o = Quiet { & dism.exe /English /Image:$mnt /Cleanup-Image /StartComponentCleanup /ResetBase }
    if ($LASTEXITCODE -ne 0) { Write-Warning "image shrinking did not finish (exit $LASTEXITCODE); the ISO is just larger"; $o | Select-Object -Last 3 | Write-Host }
  } else { Step "Skipping image shrinking" }
  Write-Host 'Saving the image...'
  Dismount-WindowsImage -Path $mnt -Save | Out-Null
  Remove-Item $wim -Force
  Export-WindowsImage -SourceImagePath $single -SourceIndex 1 -DestinationImagePath (Join-Path $src 'sources\install.wim') -CompressionType max | Out-Null
  Remove-Item $single -Force

  # ---------- 9. answer file + ISO ----------
  Step "Writing the ISO"
  $xml = Get-Content (Join-Path $here 'image\autounattend.xml') -Raw
  $xml = $xml.Replace('__LANG__', $lang).Replace('__USER__', $cfg.UserName)
  if (-not $cfg.HardwareBypass) { $xml = [regex]::Replace($xml, '(?s)<!-- hardware-bypass -->.*?<!-- /hardware-bypass -->', '') }
  if (-not (On 'CompactOS')) { $xml = [regex]::Replace($xml, '(?s)<!-- compact -->.*?<!-- /compact -->', '') }
  [IO.File]::WriteAllText((Join-Path $src 'autounattend.xml'), $xml, (New-Object Text.UTF8Encoding $false))
  $efi = "$src\efi\microsoft\boot\efisys_noprompt.bin"
  if (-not (Test-Path $efi)) { $efi = "$src\efi\microsoft\boot\efisys.bin" }
  if (Test-Path $OutputPath) { Remove-Item $OutputPath -Force }
  $o = Quiet { & $oscdimg -m -o -u2 -udfver102 -l"QUANTOS" "-bootdata:2#p0,e,b$src\boot\etfsboot.com#pEF,e,b$efi" $src $OutputPath }
  if ($LASTEXITCODE -ne 0) { $o | Select-Object -Last 5 | Write-Host; throw "oscdimg could not write the ISO (exit $LASTEXITCODE)" }

  Write-Host "`n[DONE] $OutputPath" -ForegroundColor Green
  "{0:N2} GB" -f ((Get-Item $OutputPath).Length / 1GB)
  "Write it to a USB stick with Rufus (choose 'Standard Windows installation', leave its extra options off), or boot it in a VM."
} catch {
  Write-Host "`n[FAILED] $_" -ForegroundColor Red
  Dismount-Hives   # before unmounting, or the image stays half-mounted
  if (Get-WindowsImage -Mounted | Where-Object Path -eq $mnt) { Dismount-WindowsImage -Path $mnt -Discard | Out-Null }
  throw
} finally {
  Dismount-Hives
  if (-not (Get-WindowsImage -Mounted | Where-Object Path -eq $mnt)) { Remove-Item $WorkDir -Recurse -Force -ErrorAction SilentlyContinue }
  Stop-Transcript | Out-Null
}
