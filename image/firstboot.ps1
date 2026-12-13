# firstboot.ps1 - runs once, elevated, at the first sign-in (answer file FirstLogonCommands), after
# Windows setup has finished. Applies the choices saved in quantos.json by the builder.
# Log: C:\Windows\Setup\Scripts\firstboot.log
$ErrorActionPreference = 'SilentlyContinue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Start-Transcript -Path (Join-Path $here 'firstboot.log') -Append | Out-Null
$cfg = Get-Content (Join-Path $here 'quantos.json') -Raw | ConvertFrom-Json
function On($id) { if ($cfg -and $cfg.Tweaks) { [bool]$cfg.Tweaks.$id } else { $true } }
function Ensure-Key($k) { if (-not (Test-Path $k)) { New-Item $k -Force | Out-Null } }

# The welcome screen covers this script's console: it shows the steps below, then asks for a password.
# It runs from here at once, and again from RunOnce if it couldn't (it does nothing once it was finished).
$pf = Join-Path $env:ProgramFiles 'QuantOS'
New-Item -ItemType Directory -Force $pf | Out-Null
Copy-Item (Join-Path $here 'Tools') $pf -Recurse -Force
$state = Join-Path $here 'firstboot.state'
function Show-Step([int]$n, [string]$text) { [IO.File]::WriteAllText($state, "$n|7|$text"); "step ${n}: $text" }
$welcome = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -STA -File `"$pf\Tools\welcome.ps1`""
$ro = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce'
Ensure-Key $ro; Set-ItemProperty $ro QuantOSWelcome "powershell $welcome"
Show-Step 1 'Getting ready'
Start-Process powershell -WindowStyle Hidden -ArgumentList "$welcome -StateFile `"$state`" -SetupPid $PID"

Show-Step 2 'Turning off tracking'

if (On 'NoTelemetry') {
  $dc = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DataCollection'
  Ensure-Key $dc; Set-ItemProperty $dc AllowTelemetry 0 -Type DWord
  $wer = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting'
  Ensure-Key $wer; Set-ItemProperty $wer Disabled 1 -Type DWord
  foreach ($t in '\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser',
    '\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser Exp',
    '\Microsoft\Windows\Application Experience\ProgramDataUpdater', '\Microsoft\Windows\Application Experience\StartupAppTask',
    '\Microsoft\Windows\Application Experience\PcaPatchDbTask', '\Microsoft\Windows\Application Experience\MareBackup',
    '\Microsoft\Windows\Autochk\Proxy', '\Microsoft\Windows\Customer Experience Improvement Program\Consolidator',
    '\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip',
    '\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector',
    '\Microsoft\Windows\Feedback\Siuf\DmClient', '\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload',
    '\Microsoft\Windows\Flighting\FeatureConfig\UsageDataReporting', '\Microsoft\Windows\Windows Error Reporting\QueueReporting',
    '\Microsoft\Windows\WindowsAI\Settings\InitialConfiguration') {
    $i = $t.LastIndexOf('\') + 1
    if (Disable-ScheduledTask -TaskPath $t.Substring(0, $i) -TaskName $t.Substring($i)) { "disabled task $t" }
  }
  foreach ($s in 'DiagTrack', 'dmwappushservice', 'WerSvc', 'diagsvc') {
    if (Get-Service $s) { Stop-Service $s -Force; Set-Service $s -StartupType Disabled; "service $s -> Disabled" }
  }
}

Show-Step 3 'Stopping services you don''t need'
if (On 'TrimServices') {
  foreach ($s in 'MapsBroker', 'RetailDemo', 'lfsvc', 'Fax', 'XblAuthManager', 'XblGameSave', 'XboxNetApiSvc', 'XboxGipSvc',
    'PhoneSvc', 'SysMain', 'WpcMonSvc', 'TrkWks') {
    if (Get-Service $s) { Stop-Service $s -Force; Set-Service $s -StartupType Disabled; "service $s -> Disabled" }
  }
  foreach ($t in '\Microsoft\Windows\Maps\MapsToastTask', '\Microsoft\Windows\Maps\MapsUpdateTask',
    '\Microsoft\Windows\XblGameSave\XblGameSaveTask', '\Microsoft\Windows\Shell\FamilySafetyMonitor',
    '\Microsoft\Windows\Shell\FamilySafetyRefreshTask') {
    $i = $t.LastIndexOf('\') + 1
    Disable-ScheduledTask -TaskPath $t.Substring(0, $i) -TaskName $t.Substring($i) | Out-Null
  }
}
if ($cfg.Search -ne 'Full' -and (Get-Service WSearch)) {
  Stop-Service WSearch -Force; Set-Service WSearch -StartupType Disabled; 'indexer off'
}

if ((On 'DesktopPowerPlan') -and -not (Get-CimInstance Win32_Battery)) {
  powercfg /setactive 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c
  powercfg /hibernate off
  'desktop: high performance plan, hibernation off'
}
if (On 'NoHibernation') { powercfg /hibernate off; 'hibernation off' }
Show-Step 4 'Freeing disk space'
if (On 'NoReservedStorage') {
  DISM /Online /Set-ReservedStorageState /State:Disabled
  if ($LASTEXITCODE -ne 0) {
    # usually 0x800f0978: servicing still busy at first sign-in. Retry at each startup until it works.
    $cmd = 'dism /online /set-reservedstoragestate /state:disabled && schtasks /delete /tn QuantOSReserve /f'
    schtasks /create /tn QuantOSReserve /sc onstart /delay 0005:00 /ru SYSTEM /rl HIGHEST /f /tr "cmd /c $cmd" | Out-Null
    'reserved storage busy; retry task QuantOSReserve added'
  } else { 'reserved storage off' }
}
if (On 'LightEffects') { fsutil behavior set disablelastaccess 1 | Out-Null; fsutil behavior set disable8dot3 1 | Out-Null }

Show-Step 5 'Tidying the desktop'
$u = 'HKCU:\Software\Microsoft\Windows\CurrentVersion'
if (On 'CleanTaskbar') {
  # the offline value alone doesn't hide the search box on recent builds
  $ws = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Search'
  Ensure-Key $ws; Set-ItemProperty $ws SearchOnTaskbarMode 0 -Type DWord
  Ensure-Key "$u\Search"; Set-ItemProperty "$u\Search" SearchboxTaskbarMode 0 -Type DWord
}
if (On 'NoWebSearch') {
  $ws = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Search'
  Ensure-Key $ws; Set-ItemProperty $ws DisableSearchBoxSuggestions 1 -Type DWord
}
if (On 'NoAds') {
  Set-ItemProperty "$u\Explorer\Advanced" Start_IrisRecommendations 0 -Type DWord
  $cc = 'HKCU:\Software\Policies\Microsoft\Windows\CloudContent'
  Ensure-Key $cc
  Set-ItemProperty $cc DisableWindowsSpotlightFeatures 1 -Type DWord
  Set-ItemProperty $cc DisableTailoredExperiencesWithDiagnosticData 1 -Type DWord
  $edge = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
  Ensure-Key $edge; Set-ItemProperty $edge HubsSidebarEnabled 0 -Type DWord
}
if (On 'NoBackgroundApps') {
  $ap = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy'
  Ensure-Key $ap; Set-ItemProperty $ap LetAppsRunInBackground 2 -Type DWord
}

Show-Step 6 'Tuning memory'
if (On 'MemoryTweaks') {
  # Edge doesn't stay resident; Edge and WebView2 stay installed
  $edge = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
  Ensure-Key $edge
  foreach ($v in 'StartupBoostEnabled', 'BackgroundModeEnabled') { Set-ItemProperty $edge $v 0 -Type DWord }
  foreach ($k in 'HKLM:\SOFTWARE\Policies\Microsoft\MicrosoftEdge\Main', 'HKLM:\SOFTWARE\Policies\Microsoft\MicrosoftEdge\TabPreloader') { Ensure-Key $k }
  Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\MicrosoftEdge\Main' AllowPrelaunch 0 -Type DWord
  Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\MicrosoftEdge\TabPreloader' AllowTabPreloading 0 -Type DWord
  $cdr = "$u\CrossDeviceResume\Configuration"
  Ensure-Key $cdr; Set-ItemProperty $cdr IsResumeAllowed 0 -Type DWord
  & (Join-Path $here 'slim-mem.ps1')
}

Show-Step 7 'Finishing up'
# Start menu entry for QuantOS Settings (switch any QuantOS change back to the Windows default)
$lnk = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\QuantOS Settings.lnk'
$sc = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$sc.TargetPath = "$env:windir\System32\WindowsPowerShell\v1.0\powershell.exe"
$sc.Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -STA -File `"$pf\Tools\quantos-settings.ps1`""
$sc.IconLocation = "$env:windir\System32\imageres.dll,109"
$sc.Description = 'Switch QuantOS changes back to the Windows defaults'
$sc.Save()
'QuantOS Settings added to Start'
if ($cfg.FileManager) {
  # Explorer hasn't started yet at this point, so no restart is needed
  cmd /c "`"$pf\Tools\files-on.cmd`" norestart"
  'file manager on'
}

if (On 'CompactOS') {
  # setup normally installs compressed already (answer file); this catches anything it left
  if (-not ((compact.exe /CompactOS:query) -match 'is in the Compact state')) { compact.exe /CompactOS:always | Select-Object -Last 3 }
}

[IO.File]::WriteAllText($state, 'done')
"firstboot done $(Get-Date)"
Stop-Transcript | Out-Null
