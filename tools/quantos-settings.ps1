# quantos-settings.ps1 - QuantOS Settings. Shows each change QuantOS made and switches it between
# the Windows default and the QuantOS setting. Asks for administrator rights itself.
#   -Preview   read-only: shows the window and current states, changes nothing (no admin needed)
#   -List      prints the current states and exits
param([switch]$Preview, [switch]$List)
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
    Info = 'QuantOS: updates only when you click "Check for updates". Windows: updates install by themselves.'
    Get = { State @(($null -eq (Get-Val "$PM\Windows\WindowsUpdate\AU" 'NoAutoUpdate'))) }
    Windows = { Remove-Val "$PM\Windows\WindowsUpdate\AU" NoAutoUpdate; Remove-Val "$PM\Windows\DeliveryOptimization" DODownloadMode; Remove-Val "$PM\WindowsStore" AutoDownload }
    QuantOS = { Set-Val "$PM\Windows\WindowsUpdate\AU" NoAutoUpdate 1; Set-Val "$PM\Windows\DeliveryOptimization" DODownloadMode 0; Set-Val "$PM\WindowsStore" AutoDownload 2 }
    Restart = $false }
  [ordered]@{ Id = 'policies'; Title = 'Let me change all Windows settings'
    Info = 'Windows: removes the QuantOS policies, so Settings stops saying "managed by your organization" and every option can be changed. Your current choices (no ads, no web search...) stay until you change them.'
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
  [ordered]@{ Id = 'telemetry'; Title = 'Telemetry and error reporting'
    Info = 'QuantOS: diagnostic data to Microsoft at the minimum and error reports off. Windows: as Windows ships.'
    Get = { State @(((Get-Start 'DiagTrack') -ne 4), ($null -eq (Get-Val "$PM\Windows\DataCollection" 'AllowTelemetry'))) }
    Windows = { Set-Svcs $telSvc; Remove-Val "$PM\Windows\DataCollection" AllowTelemetry; Remove-Val "$PM\Windows\Windows Error Reporting" Disabled; Set-Tasks $telTasks $true }
    QuantOS = { Off-Svcs @($telSvc.Keys); Set-Val "$PM\Windows\DataCollection" AllowTelemetry 0; Set-Val "$PM\Windows\Windows Error Reporting" Disabled 1; Set-Tasks $telTasks $false }
    Restart = $false }
  [ordered]@{ Id = 'services'; Title = 'Xbox, maps, phone, SysMain and other services'
    Info = 'Services most PCs never use. Turn them back on for Xbox games and sign-in, maps, Phone Link, parental controls or faster app start-up (SysMain).'
    Get = { State @($trimSvc.Keys | Where-Object { Test-Path "$svcKey\$_" } | ForEach-Object { (Get-Start $_) -ne 4 }) }
    Windows = { Set-Svcs $trimSvc; Set-Tasks $trimTasks $true }
    QuantOS = { Off-Svcs @($trimSvc.Keys); Set-Tasks $trimTasks $false }
    Restart = $false }
  [ordered]@{ Id = 'memory'; Title = 'Low-memory tuning'
    Info = 'Groups svchost processes, caps the file cache and turns off rarely used services. Saves the most RAM.'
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
Add-Type -AssemblyName PresentationFramework
[xml]$x = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="QuantOS Settings" Width="720" Height="640"
        WindowStartupLocation="CenterScreen" FontFamily="Segoe UI Variable Text, Segoe UI" FontSize="14" Background="#F3F3F3">
  <DockPanel Margin="24,20,24,20">
    <StackPanel DockPanel.Dock="Top" Margin="0,0,0,12">
      <TextBlock Text="QuantOS Settings" FontSize="24" FontWeight="SemiBold"/>
      <TextBlock Name="Sub" TextWrapping="Wrap" Foreground="#5C5C5C" Margin="0,4,0,0"
                 Text="Each change QuantOS made, and a switch back to how Windows ships. Changes apply as soon as you click."/>
    </StackPanel>
    <Border DockPanel.Dock="Bottom" Name="Note" Background="#FFF4CE" Padding="12,8" Margin="0,12,0,0" Visibility="Collapsed">
      <DockPanel>
        <Button Name="Restart" DockPanel.Dock="Right" Content="Restart now" Padding="14,4"/>
        <TextBlock Name="NoteText" VerticalAlignment="Center" TextWrapping="Wrap" Text="Restart to finish applying your changes."/>
      </DockPanel>
    </Border>
    <ScrollViewer VerticalScrollBarVisibility="Auto"><StackPanel Name="Rows"/></ScrollViewer>
  </DockPanel>
</Window>
'@
$w = [Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $x))
# small or scaled-up screens: keep the title bar and the restart button on screen
$w.Height = [Math]::Min($w.Height, [Windows.SystemParameters]::WorkArea.Height)
$rows = $w.FindName('Rows'); $note = $w.FindName('Note')
if ($Preview) { $w.FindName('Sub').Text = 'Preview: shows the current state only. Open QuantOS Settings from Start to make changes.' }
$w.FindName('Restart').Add_Click({ Restart-Computer -Force })
$bc = New-Object Windows.Media.BrushConverter
$label = @{ windows = 'Windows default'; quantos = 'QuantOS setting'; mixed = 'Partly changed' }

# rows keep their controls in Tag; the handlers below run in this script's scope, so they see its functions
function Update-Row($r) {
  $s = try { & $r.It.Get } catch { 'mixed' }
  $r.State.Text = "Now: $($label[$s])"
  $r.State.Foreground = $bc.ConvertFrom($(if ($s -eq 'windows') { '#0F7B0F' } elseif ($s -eq 'quantos') { '#0067C0' } else { '#9D5D00' }))
  $r.BWin.IsEnabled = -not $Preview -and $s -ne 'windows'
  $r.BQ.IsEnabled = -not $Preview -and $s -ne 'quantos'
}
function Invoke-Row($r, $which) {
  $w.Cursor = [Windows.Input.Cursors]::Wait
  try {
    & $r.It[$which]; Invoke-SystemQueue
    Write-Log "$($r.It.Id) -> $which"
    if ($r.It.Restart) { $note.Visibility = 'Visible' }
  } catch {
    Write-Log "$($r.It.Id) -> $which FAILED: $_"
    [System.Windows.MessageBox]::Show("Couldn't change this: $($_.Exception.Message)", 'QuantOS Settings', 'OK', 'Warning') | Out-Null
  } finally { $w.Cursor = $null; foreach ($x in $allRows) { Update-Row $x } }
}
$allRows = New-Object System.Collections.Generic.List[object]
function New-Row($it) {
  $card = New-Object Windows.Controls.Border -Property @{ Background = $bc.ConvertFrom('#FFFFFF'); CornerRadius = 6; Padding = 14; Margin = '0,0,0,8' }
  $dp = New-Object Windows.Controls.DockPanel
  $btns = New-Object Windows.Controls.StackPanel -Property @{ Orientation = 'Horizontal'; VerticalAlignment = 'Center' }
  [Windows.Controls.DockPanel]::SetDock($btns, 'Right')
  $text = New-Object Windows.Controls.StackPanel -Property @{ Margin = '0,0,12,0' }
  $text.Children.Add((New-Object Windows.Controls.TextBlock -Property @{ Text = $it.Title; FontWeight = 'SemiBold'; TextWrapping = 'Wrap' })) | Out-Null
  $text.Children.Add((New-Object Windows.Controls.TextBlock -Property @{ Text = $it.Info; TextWrapping = 'Wrap'; Foreground = $bc.ConvertFrom('#5C5C5C'); FontSize = 12.5; Margin = '0,2,0,0' })) | Out-Null
  $state = New-Object Windows.Controls.TextBlock -Property @{ FontSize = 12.5; Margin = '0,6,0,0' }
  $text.Children.Add($state) | Out-Null
  $bWin = New-Object Windows.Controls.Button -Property @{ Content = 'Windows default'; Padding = '12,5'; Margin = '0,0,6,0' }
  $bQ = New-Object Windows.Controls.Button -Property @{ Content = 'QuantOS'; Padding = '12,5' }
  $btns.Children.Add($bWin) | Out-Null
  if ($it.QuantOS) { $btns.Children.Add($bQ) | Out-Null }
  $dp.Children.Add($btns) | Out-Null; $dp.Children.Add($text) | Out-Null; $card.Child = $dp
  $r = @{ It = $it; State = $state; BWin = $bWin; BQ = $bQ }
  $bWin.Tag = $r; $bQ.Tag = $r
  $bWin.Add_Click({ Invoke-Row $this.Tag 'Windows' })
  $bQ.Add_Click({ Invoke-Row $this.Tag 'QuantOS' })
  $allRows.Add($r); Update-Row $r
  $card
}foreach ($it in $items) { $rows.Children.Add((New-Row $it)) | Out-Null }
[void]$w.ShowDialog()
