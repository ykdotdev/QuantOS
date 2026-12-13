# quantos-settings.ps1 - QuantOS Settings. Shows each change QuantOS made and switches it between
# the Windows default and the QuantOS setting. Asks for administrator rights itself.
#   -Preview   read-only: shows the window and current states, changes nothing (no admin needed)
#   -List      prints the current states and exits
#   -Snapshot <file>  saves a picture of the window and exits, changes nothing (for docs/tests)
param([switch]$Preview, [switch]$List, [string]$Snapshot)
if ($Snapshot) { $Preview = $true }
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')
if (-not $isAdmin -and -not $Preview -and -not $List) {
  Start-Process powershell -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-STA', '-File', "`"$($MyInvocation.MyCommand.Path)`""
  exit
}
$svcKey = 'HKLM:\SYSTEM\CurrentControlSet\Services'
$PM = 'HKLM:\SOFTWARE\Policies\Microsoft'
$log = Join-Path $env:ProgramData 'QuantOS\settings.log'

# ---------- helpers ----------
function Write-Log($t) { try { New-Item -ItemType Directory -Force (Split-Path $log) | Out-Null; Add-Content $log "$(Get-Date -Format s) $t" } catch {} }
function Get-Start($s) { $k = "$svcKey\$s"; if (Test-Path $k) { (Get-ItemProperty $k -Name Start -ErrorAction SilentlyContinue).Start } }
function Get-Val($k, $n) { if (Test-Path $k) { (Get-ItemProperty $k -Name $n -ErrorAction SilentlyContinue).$n } }
function Set-Val($k, $n, $v, $type = 'DWord') { if (-not (Test-Path $k)) { New-Item $k -Force | Out-Null }; Set-ItemProperty $k $n $v -Type $type }
function Remove-Val($k, $n) { if (Test-Path $k) { Remove-ItemProperty $k -Name $n -ErrorAction SilentlyContinue } }

# Some service keys (Defender, Security Center) only accept changes from SYSTEM: those go into a
# batch that a one-off SYSTEM task runs.
$script:sysQueue = New-Object System.Collections.Generic.List[string]
function Set-Start($s, $v) {
  if (-not (Test-Path "$svcKey\$s")) { return }
  if ((Get-Start $s) -eq $v) { return }
  try { Set-ItemProperty "$svcKey\$s" Start $v -Type DWord -ErrorAction Stop; Write-Log "service $s Start=$v" }
  catch { $script:sysQueue.Add("reg add `"HKLM\SYSTEM\CurrentControlSet\Services\$s`" /v Start /t REG_DWORD /d $v /f") }
}
function Invoke-SystemQueue {
  if ($script:sysQueue.Count -eq 0) { return }
  $dir = Join-Path $env:ProgramFiles 'QuantOS'   # admin-only folder, so the batch can't be swapped
  New-Item -ItemType Directory -Force $dir | Out-Null
  $cmd = Join-Path $dir 'as-system.cmd'
  Set-Content $cmd (@('@echo off') + $script:sysQueue + @("echo done > `"$dir\as-system.ok`"")) -Encoding ASCII
  Remove-Item "$dir\as-system.ok" -ErrorAction SilentlyContinue
  $a = New-ScheduledTaskAction -Execute "$env:windir\System32\cmd.exe" -Argument "/c `"$cmd`""
  $p = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  Register-ScheduledTask QuantOSApply -Action $a -Principal $p -Force | Out-Null
  Start-ScheduledTask QuantOSApply
  for ($i = 0; $i -lt 30 -and -not (Test-Path "$dir\as-system.ok"); $i++) { Start-Sleep -Milliseconds 500 }
  Unregister-ScheduledTask QuantOSApply -Confirm:$false
  $ok = Test-Path "$dir\as-system.ok"
  Remove-Item $cmd, "$dir\as-system.ok" -ErrorAction SilentlyContinue
  Write-Log "SYSTEM batch ($($script:sysQueue.Count) changes): $(if ($ok) { 'ran' } else { 'did not finish' })"
  $script:sysQueue.Clear()
}
function Set-Tasks([string[]]$paths, [bool]$enable) {
  foreach ($t in $paths) {
    $i = $t.LastIndexOf('\') + 1
    try { if ($enable) { Enable-ScheduledTask -TaskPath $t.Substring(0, $i) -TaskName $t.Substring($i) -ErrorAction Stop | Out-Null }
          else { Disable-ScheduledTask -TaskPath $t.Substring(0, $i) -TaskName $t.Substring($i) -ErrorAction Stop | Out-Null } } catch {}
  }
}
function Set-Svcs($map) { foreach ($k in $map.Keys) { Set-Start $k $map[$k] } }
function Off-Svcs([string[]]$names) { foreach ($s in $names) { Set-Start $s 4; Stop-Service $s -Force -NoWait -ErrorAction SilentlyContinue } }

# ETW loggers QuantOS stops after boot; diagnostics needs DiagLog and WdiContextLog
function Set-EtwTask([bool]$keepDiag) {
  if (-not (Get-ScheduledTask QuantOSEtwTrim -ErrorAction SilentlyContinue)) { return }
  $etw = 'WiFiSession', 'Diagtrack-Listener', 'NetCore', 'RadioMgr', 'LwtNetLog', 'Circular Kernel Context Logger', 'SQMLogger'
  if (-not $keepDiag) { $etw += 'DiagLog', 'WdiContextLog' }
  $cmd = (($etw | ForEach-Object { "logman stop `"$_`" -ets" }) -join ' & ')
  Set-ScheduledTask QuantOSEtwTrim -Action (New-ScheduledTaskAction -Execute "$env:windir\System32\cmd.exe" -Argument "/c $cmd") | Out-Null
}

# Windows' own startup values (2 automatic, 3 manual, 0 boot). The builder saves the image's real
# values in defender-defaults.json; these are used when that file is missing.
$defenderDefault = @{ WinDefend = 2; WdNisSvc = 3; WdNisDrv = 3; WdFilter = 0; WdBoot = 0; MDCoreSvc = 2; Sense = 3
                      webthreatdefsvc = 3; webthreatdefusersvc = 2 }
$dj = Join-Path $here 'defender-defaults.json'
if (Test-Path $dj) { (Get-Content $dj -Raw | ConvertFrom-Json).PSObject.Properties | ForEach-Object { $defenderDefault[$_.Name] = [int]$_.Value } }

$diagSvc = @{ DPS = 2; WdiServiceHost = 3; WdiSystemHost = 3; diagsvc = 3; WerSvc = 3; PcaSvc = 2 }
$diagOff = 'diagsvc', 'WerSvc', 'PcaSvc'   # what QuantOS turns off; the others stay on (troubleshooters, battery report)
$telSvc = @{ DiagTrack = 2; dmwappushservice = 3 }
$telTasks = '\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser', '\Microsoft\Windows\Application Experience\ProgramDataUpdater',
  '\Microsoft\Windows\Application Experience\StartupAppTask', '\Microsoft\Windows\Application Experience\PcaPatchDbTask',
  '\Microsoft\Windows\Application Experience\MareBackup', '\Microsoft\Windows\Autochk\Proxy',
  '\Microsoft\Windows\Customer Experience Improvement Program\Consolidator', '\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip',
  '\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector', '\Microsoft\Windows\Feedback\Siuf\DmClient',
  '\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload', '\Microsoft\Windows\Flighting\FeatureConfig\UsageDataReporting',
  '\Microsoft\Windows\Windows Error Reporting\QueueReporting'
$trimSvc = @{ MapsBroker = 2; lfsvc = 3; Fax = 3; XblAuthManager = 3; XblGameSave = 3; XboxNetApiSvc = 3; XboxGipSvc = 3
              PhoneSvc = 3; SysMain = 2; WpcMonSvc = 3; TrkWks = 2; RetailDemo = 3 }
$trimTasks = '\Microsoft\Windows\Maps\MapsToastTask', '\Microsoft\Windows\Maps\MapsUpdateTask', '\Microsoft\Windows\XblGameSave\XblGameSaveTask',
  '\Microsoft\Windows\Shell\FamilySafetyMonitor', '\Microsoft\Windows\Shell\FamilySafetyRefreshTask'
# policies QuantOS sets; while any exist, Settings shows "managed by your organization" and greys options out
$policies = @(
  @("$PM\Windows\CloudContent", 'DisableWindowsConsumerFeatures', 1), @("$PM\Windows\CloudContent", 'DisableCloudOptimizedContent', 1),
  @("$PM\Windows\CloudContent", 'DisableConsumerAccountStateContent', 1), @("$PM\Windows\AdvertisingInfo", 'DisabledByGroupPolicy', 1),
  @("$PM\Windows\DataCollection", 'DoNotShowFeedbackNotifications', 1), @("$PM\Windows\AppCompat", 'DisableInventory', 1),
  @("$PM\Windows\System", 'PublishUserActivities', 0), @("$PM\Windows\System", 'EnableActivityFeed', 0),
  @("$PM\InputPersonalization", 'AllowInputPersonalization', 0), @("$PM\Windows\WindowsCopilot", 'TurnOffWindowsCopilot', 1),
  @('HKCU:\Software\Policies\Microsoft\Windows\WindowsCopilot', 'TurnOffWindowsCopilot', 1),
  @("$PM\Windows\WindowsAI", 'DisableAIDataAnalysis', 1), @("$PM\Windows\WindowsAI", 'AllowRecallEnablement', 0),
  @("$PM\Dsh", 'AllowNewsAndInterests', 0), @("$PM\Windows\Windows Search", 'AllowCortana', 0),
  @("$PM\Windows\Windows Search", 'DisableWebSearch', 1), @("$PM\Windows\Windows Search", 'ConnectedSearchUseWeb', 0),
  @("$PM\Windows\Windows Search", 'SearchOnTaskbarMode', 0), @("$PM\Windows\Windows Search", 'DisableSearchBoxSuggestions', 1),
  @('HKCU:\Software\Policies\Microsoft\Windows\Explorer', 'DisableSearchBoxSuggestions', 1),
  @("$PM\Windows\GameDVR", 'AllowGameDVR', 0), @("$PM\Windows\AppPrivacy", 'LetAppsRunInBackground', 2),
  @('HKCU:\Software\Policies\Microsoft\Windows\CloudContent', 'DisableWindowsSpotlightFeatures', 1),
  @('HKCU:\Software\Policies\Microsoft\Windows\CloudContent', 'DisableTailoredExperiencesWithDiagnosticData', 1))
$memScript = Join-Path $here 'slim-mem.ps1'
$memUndo = Join-Path $here 'slim-mem-undo.ps1'

# ---------- the switches ----------
# State: returns 'windows' (Windows default), 'quantos' (QuantOS setting) or 'mixed'.
function State([bool[]]$isDefault) { if ($isDefault -notcontains $false) { 'windows' } elseif ($isDefault -notcontains $true) { 'quantos' } else { 'mixed' } }
$items = @(
  [ordered]@{ Id = 'security'; Title = 'Windows Security app and firewall status'
    Info = 'Lets Windows Security show and manage the firewall, account protection and device security. The firewall runs either way.'
    Get = { State @(((Get-Start 'wscsvc') -ne 4), ((Get-Start 'SecurityHealthService') -ne 4)) }
    Windows = { Set-Start wscsvc 2; Set-Start SecurityHealthService 3
                Set-Val 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' SecurityHealth '%windir%\system32\SecurityHealthSystray.exe' 'ExpandString' }
    QuantOS = $null; Restart = $true }
  [ordered]@{ Id = 'defender'; Title = 'Microsoft Defender antivirus'
    Info = 'Turns virus protection back on. QuantOS can only turn it off while building the ISO, so there is no switch back to off here.'
    Get = { State @(((Get-Start 'WinDefend') -notin 4, $null), ($null -eq (Get-Val "$PM\Windows Defender" 'DisableAntiSpyware'))) }
    Windows = { Remove-Val "$PM\Windows Defender" DisableAntiSpyware; Remove-Val "$PM\Windows Defender\Real-Time Protection" DisableRealtimeMonitoring
                Set-Svcs $defenderDefault; Set-Start wscsvc 2; Set-Start SecurityHealthService 3
                Set-Val 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' SecurityHealth '%windir%\system32\SecurityHealthSystray.exe' 'ExpandString' }
    QuantOS = $null; Restart = $true }
  [ordered]@{ Id = 'updates'; Title = 'Automatic Windows updates'
    Info = 'Windows default installs updates by itself. With QuantOS, updates and security fixes arrive only when you click "Check for updates".'
    Get = { State @(($null -eq (Get-Val "$PM\Windows\WindowsUpdate\AU" 'NoAutoUpdate'))) }
    Windows = { Remove-Val "$PM\Windows\WindowsUpdate\AU" NoAutoUpdate; Remove-Val "$PM\Windows\DeliveryOptimization" DODownloadMode; Remove-Val "$PM\WindowsStore" AutoDownload }
    QuantOS = { Set-Val "$PM\Windows\WindowsUpdate\AU" NoAutoUpdate 1; Set-Val "$PM\Windows\DeliveryOptimization" DODownloadMode 0; Set-Val "$PM\WindowsStore" AutoDownload 2 }
    Restart = $false }
  [ordered]@{ Id = 'policies'; Title = 'Let me change all Windows settings'
    Info = 'Windows default removes the QuantOS policies, so Settings stops saying "managed by your organization" and every option can be changed. Your current choices, such as no ads and no web search, stay until you change them.'
    Get = { State @($policies | ForEach-Object { $null -eq (Get-Val $_[0] $_[1]) }) }
    Windows = { foreach ($p in $policies) { Remove-Val $p[0] $p[1] } }
    QuantOS = { foreach ($p in $policies) { Set-Val $p[0] $p[1] $p[2] } }
    Restart = $true }
  [ordered]@{ Id = 'diag'; Title = 'Problem reports and compatibility help'
    Info = 'QuantOS turns off error reports, the diagnostic service and the Program Compatibility Assistant. Troubleshooters, the battery report and usage history work either way.'
    Get = { if (@($diagSvc.Keys | Where-Object { $_ -notin $diagOff -and (Get-Start $_) -eq 4 }).Count) { 'mixed' }
            else { State @($diagOff | Where-Object { Test-Path "$svcKey\$_" } | ForEach-Object { (Get-Start $_) -ne 4 }) } }
    Windows = { Set-Svcs $diagSvc; Set-EtwTask $true; Start-Service DPS -ErrorAction SilentlyContinue }
    QuantOS = { Set-Svcs $diagSvc; Off-Svcs $diagOff; Set-EtwTask $true }
    Restart = $true }
  [ordered]@{ Id = 'telemetry'; Title = 'Diagnostic data sent to Microsoft'
    Info = 'QuantOS sends the least Windows allows and turns error reports off. Windows default sends what Microsoft chooses.'
    Get = { State @(((Get-Start 'DiagTrack') -ne 4), ($null -eq (Get-Val "$PM\Windows\DataCollection" 'AllowTelemetry'))) }
    Windows = { Set-Svcs $telSvc; Remove-Val "$PM\Windows\DataCollection" AllowTelemetry; Remove-Val "$PM\Windows\Windows Error Reporting" Disabled; Set-Tasks $telTasks $true }
    QuantOS = { Off-Svcs @($telSvc.Keys); Set-Val "$PM\Windows\DataCollection" AllowTelemetry 0; Set-Val "$PM\Windows\Windows Error Reporting" Disabled 1; Set-Tasks $telTasks $false }
    Restart = $false }
  [ordered]@{ Id = 'services'; Title = 'Xbox, maps, phone and other services'
    Info = 'Services most PCs never use. Turn them back on for Xbox games and sign-in, maps, Phone Link, parental controls or faster app start-up.'
    Get = { State @($trimSvc.Keys | Where-Object { Test-Path "$svcKey\$_" } | ForEach-Object { (Get-Start $_) -ne 4 }) }
    Windows = { Set-Svcs $trimSvc; Set-Tasks $trimTasks $true }
    QuantOS = { Off-Svcs @($trimSvc.Keys); Set-Tasks $trimTasks $false }
    Restart = $false }
  [ordered]@{ Id = 'memory'; Title = 'Low-memory tuning'
    Info = 'Runs Windows services together, limits the file cache and turns off rarely used services. Saves the most memory.'
    Get = { State @(($null -eq (Get-Val 'HKLM:\SYSTEM\CurrentControlSet\Control' 'SvcHostSplitThresholdInKB')), (-not (Get-ScheduledTask QuantOSCacheCap -ErrorAction SilentlyContinue))) }
    Windows = { & powershell -NoProfile -ExecutionPolicy Bypass -File $memUndo | Out-Null }
    QuantOS = { & powershell -NoProfile -ExecutionPolicy Bypass -File $memScript | Out-Null }
    Restart = $true }
  [ordered]@{ Id = 'search'; Title = 'Search indexing'
    Info = 'Makes Start and File Explorer search fast. QuantOS turns it off to save memory and disk activity.'
    Get = { State @(((Get-Start 'WSearch') -notin 4, $null)) }
    Windows = { Set-Start WSearch 2; Start-Service WSearch -ErrorAction SilentlyContinue }
    QuantOS = { Off-Svcs 'WSearch' }
    Restart = $false }
)
if (-not (Test-Path $memScript)) { $items = @($items | Where-Object Id -ne 'memory') }

if ($List) { foreach ($it in $items) { '{0,-10} {1}' -f $it.Id, (& $it.Get) }; return }

# ---------- window ----------
. (Join-Path $here 'ui\theme.ps1')
$w = New-UiWindow @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="QuantOS Settings" Width="820" Height="760" MinWidth="520" MinHeight="420"
        WindowStartupLocation="CenterScreen" Background="@canvas@" Foreground="@ink@" FontFamily="@font@" FontSize="14.5" UseLayoutRounding="True">
  <Window.Resources>
<!--styles-->
  </Window.Resources>
  <DockPanel Background="@canvas@">
    <StackPanel DockPanel.Dock="Top" Margin="32,26,32,18">
      <TextBlock Text="QuantOS Settings" FontSize="32" FontWeight="Medium" TextWrapping="Wrap" AutomationProperties.HeadingLevel="Level1"/>
      <TextBlock x:Name="Sub" TextWrapping="Wrap" Foreground="@ink2@" Margin="1,6,0,0" Text="Everything QuantOS changed, with a way back to how Windows ships. Changes apply as soon as you choose."/>
    </StackPanel>
    <Border DockPanel.Dock="Bottom" x:Name="Note" Background="@amberwash@" BorderBrush="@amber@" BorderThickness="1" CornerRadius="18" Padding="20,12" Margin="28,4,28,20" Visibility="Collapsed">
      <DockPanel>
        <Button x:Name="Restart" DockPanel.Dock="Right" Content="Restart&#x2026;" Margin="16,0,0,0"/>
        <TextBlock VerticalAlignment="Center" TextWrapping="Wrap" AutomationProperties.LiveSetting="Polite" Text="Some changes finish after a restart."/>
      </DockPanel>
    </Border>
    <ScrollViewer VerticalScrollBarVisibility="Auto" Focusable="False"><StackPanel x:Name="Rows" Margin="28,0,16,16"/></ScrollViewer>
  </DockPanel>
</Window>
'@
# small or scaled-up screens: keep the title bar and the restart button on screen
$w.Height = [Math]::Min($w.Height, [Windows.SystemParameters]::WorkArea.Height)
$rows = $w.FindName('Rows'); $note = $w.FindName('Note')
if ($Preview -and -not $Snapshot) { $w.FindName('Sub').Text = 'Preview: shows the current state only. Open QuantOS Settings from Start to make changes.' }
$w.FindName('Restart').Add_Click({
  if (Show-UiQuestion $w 'Restart now?' 'All open apps will close. Save your work first.' 'Restart' 'Not now') { Restart-Computer -Force }
})

# rows keep their controls in Tag; the handlers below run in this script's scope, so they see its functions
function Set-Msg($r, [string]$text, [string]$colour) {
  $r.Msg.Text = $text; $r.Msg.Foreground = Get-UiBrush $colour
  $r.Msg.Visibility = if ($text) { 'Visible' } else { 'Collapsed' }
}
function Update-Row($r, [switch]$KeepMsg) {
  $s = try { & $r.It.Get } catch { 'mixed' }
  $r.Now = $s
  if ($r.It.QuantOS) {
    $r.BWin.IsChecked = $s -eq 'windows'; $r.BQ.IsChecked = $s -eq 'quantos'
    $r.BWin.IsEnabled = $r.BQ.IsEnabled = -not $Preview -or [bool]$Snapshot
  } else {
    $r.BWin.Visibility = if ($s -eq 'windows') { 'Collapsed' } else { 'Visible' }
    $r.On.Visibility = if ($s -eq 'windows') { 'Visible' } else { 'Collapsed' }
    $r.BWin.IsEnabled = -not $Preview -or [bool]$Snapshot
  }
  if (-not $KeepMsg) { if ($s -eq 'mixed') { Set-Msg $r $(if ($r.It.QuantOS) { 'Partly changed. Choose one to set all of it.' } else { 'Only partly on.' }) 'amber' } else { Set-Msg $r '' 'muted' } }
}
function Invoke-Row($r, $which) {
  if ($r.Now -eq $which) { return }
  $w.Cursor = [Windows.Input.Cursors]::Wait; $rows.IsHitTestVisible = $false
  Set-Msg $r "Applying$([char]0x2026)" 'muted'
  $w.Dispatcher.Invoke([action] {}, 'Background')   # show it before the work starts
  $failed = $null
  try {
    & $r.It[$which]; Invoke-SystemQueue
    Write-Log "$($r.It.Id) -> $which"
    if ($r.It.Restart) { $note.Visibility = 'Visible' }
  } catch {
    Write-Log "$($r.It.Id) -> $which FAILED: $_"; $failed = $_.Exception.Message
  } finally { $w.Cursor = $null; $rows.IsHitTestVisible = $true; foreach ($x in $allRows) { Update-Row $x } }
  if ($failed) { Set-Msg $r "Couldn't change this: $failed" 'amber' }
}
$allRows = New-Object System.Collections.Generic.List[object]
function New-Text($text, $size, $colour, $weight, $margin) {
  New-Object Windows.Controls.TextBlock -Property @{ Text = $text; FontSize = (Get-UiSize $size); Foreground = (Get-UiBrush $colour); FontWeight = $weight; Margin = $margin; TextWrapping = 'Wrap' }
}
function New-Row($it) {
  $dp = New-Object Windows.Controls.DockPanel -Property @{ Margin = '0,14' }
  $text = New-Object Windows.Controls.StackPanel -Property @{ VerticalAlignment = 'Center' }
  $msg = New-Text '' 13 'muted' 'Medium' '0,6,0,0'
  [Windows.Automation.AutomationProperties]::SetLiveSetting($msg, 'Polite')
  foreach ($t in (New-Text $it.Title 14.5 'ink' 'Medium' '0'), (New-Text $it.Info 13 'muted' 'Normal' '0,3,0,0'), $msg) { $text.Children.Add($t) | Out-Null }
  $side = New-Object Windows.Controls.StackPanel -Property @{ Orientation = 'Horizontal'; VerticalAlignment = 'Center'; HorizontalAlignment = 'Left'; Margin = '28,0,0,0' }
  $r = @{ It = $it; Msg = $msg }
  if ($it.QuantOS) {
    # one choice of two: the filled half is what this PC uses now
    $seg = New-Object Windows.Controls.Border -Property @{ CornerRadius = 20; Padding = 3; BorderThickness = 1; BorderBrush = (Get-UiBrush 'edge'); Background = (Get-UiBrush 'field') }
    $in = New-Object Windows.Controls.StackPanel -Property @{ Orientation = 'Horizontal' }
    $r.BWin = New-Object Windows.Controls.RadioButton -Property @{ Content = 'Windows default'; GroupName = $it.Id; Style = $w.FindResource('Seg'); Margin = '0' }
    $r.BQ = New-Object Windows.Controls.RadioButton -Property @{ Content = 'QuantOS'; GroupName = $it.Id; Style = $w.FindResource('Seg'); Margin = '0' }
    $in.Children.Add($r.BWin) | Out-Null; $in.Children.Add($r.BQ) | Out-Null; $seg.Child = $in; $side.Children.Add($seg) | Out-Null
    [Windows.Automation.AutomationProperties]::SetName($r.BQ, "$($it.Title): QuantOS")
    $r.BQ.Tag = $r; $r.BQ.Add_Click({ Invoke-Row $this.Tag 'QuantOS' })
  } else {
    $r.On = New-Text 'On' 14.5 'ink' 'Medium' '0,0,4,0'
    $r.BWin = New-Object Windows.Controls.Button -Property @{ Content = 'Turn on'; Margin = '0' }
    $side.Children.Add($r.On) | Out-Null; $side.Children.Add($r.BWin) | Out-Null
  }
  [Windows.Automation.AutomationProperties]::SetName($r.BWin, "$($it.Title): $($r.BWin.Content)")
  $r.BWin.Tag = $r; $r.BWin.Add_Click({ Invoke-Row $this.Tag 'Windows' })
  $r.Side = $side
  $dp.Children.Add($side) | Out-Null; $dp.Children.Add($text) | Out-Null
  $allRows.Add($r); Update-Row $r
  $dp
}
foreach ($g in @('Protection', @('defender', 'security', 'updates')), @('Privacy', @('telemetry', 'diag', 'policies')), @('Speed and memory', @('memory', 'services', 'search'))) {
  $mine = @($g[1] | ForEach-Object { $id = $_; $items | Where-Object { $_.Id -eq $id } })
  if (-not $mine) { continue }
  $head = New-Text $g[0] 16 'ink' 'SemiBold' '4,10,0,8'
  [Windows.Automation.AutomationProperties]::SetHeadingLevel($head, 'Level2')
  $rows.Children.Add($head) | Out-Null
  $card = New-Object Windows.Controls.Border -Property @{ Style = $w.FindResource('Card'); Padding = '24,4' }
  $col = New-Object Windows.Controls.StackPanel; $card.Child = $col
  foreach ($it in $mine) {
    if ($col.Children.Count) { $col.Children.Add((New-Object Windows.Controls.Border -Property @{ Height = 1; Background = (Get-UiBrush 'line') })) | Out-Null }
    $col.Children.Add((New-Row $it)) | Out-Null
  }
  $rows.Children.Add($card) | Out-Null
}
# narrow window or large text: the choice goes under its text
$w.Add_SizeChanged({
  $under = $w.ActualWidth -lt 700 * [Math]::Min($script:uiText, 1.6)
  foreach ($r in $allRows) {
    [Windows.Controls.DockPanel]::SetDock($r.Side, $(if ($under) { 'Bottom' } else { 'Right' }))
    $r.Side.Margin = if ($under) { '0,12,0,0' } else { '28,0,0,0' }
  }
})
if ($Snapshot) {
  $w.WindowStartupLocation = 'Manual'; $w.Left = -4000; $w.ShowInTaskbar = $false; $w.Height = 1180; $note.Visibility = 'Visible'
  $w.Add_ContentRendered({
    $bmp = New-Object Windows.Media.Imaging.RenderTargetBitmap ([int]$w.Content.ActualWidth), ([int]$w.Content.ActualHeight), 96, 96, ([Windows.Media.PixelFormats]::Pbgra32)
    $bmp.Render($w.Content)
    $enc = New-Object Windows.Media.Imaging.PngBitmapEncoder; $enc.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp))
    $fs = [IO.File]::Create($Snapshot); $enc.Save($fs); $fs.Close(); $w.Close()
  })
}
[void]$w.ShowDialog()
