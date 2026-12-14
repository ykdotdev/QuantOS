# engine.ps1 - applies and undoes the settings in tweaks.ps1 on a running Windows. Needs administrator rights
# to change anything. Before a setting changes, every value it touches is saved in backup.xml; undo puts
# exactly those back. A value somebody changed after QuantOS is theirs and is left alone.
# Dot-source it after setting $QuantUser to the SID of the person whose settings these are (an administrator
# prompt may run this under a different account) and loading tools\ui\wave.dll for QuantOSUi.Sys.
if (-not $QuantUser) { $QuantUser = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value }
if ($QuantUser -notmatch '^S-1-[\d-]+$') { throw 'bad user id' }
if (-not $EngineDir) { $EngineDir = Split-Path -Parent $MyInvocation.MyCommand.Path }
# Program Files: only administrators can write there, so nobody else can change what undo will write back
$QuantDir = Join-Path $env:ProgramFiles 'QuantOS'
$BackupFile = Join-Path $QuantDir 'backup.xml'
. (Join-Path $EngineDir 'tweaks.ps1')

function Write-Log([string]$t) { try { [IO.File]::AppendAllText((Join-Path $QuantDir 'quantos.log'), "$(Get-Date -Format s) $t`r`n") } catch {} }

# ---------- backup ----------
function Read-Backup {
  if (Test-Path $BackupFile) { return Import-Clixml $BackupFile }
  @{ Version = 1; Created = (Get-Date -Format s); Build = [Environment]::OSVersion.Version.ToString(); User = $QuantUser
     Reg = @{}; Svc = @{}; Task = @{}; Extra = @{}; Apps = @{}; Before = $null }
}
function Save-Backup($b) {
  New-Item -ItemType Directory -Force $QuantDir | Out-Null
  Export-Clixml -InputObject $b -Path "$BackupFile.new" -Depth 6
  Move-Item "$BackupFile.new" $BackupFile -Force   # a power cut leaves the old or the new file, never half of one
}

# ---------- registry ----------
function Open-Reg([string]$path, [bool]$write) {
  $root, $sub = $path -split '\\', 2
  if ($root -eq 'HKCU') {
    $base = [Microsoft.Win32.Registry]::Users
    $sub = if ($sub -like 'Software\Classes\*') { "${QuantUser}_Classes\" + $sub.Substring(17) } else { "$QuantUser\$sub" }
  } else { $base = [Microsoft.Win32.Registry]::LocalMachine }
  if ($write) { $base.CreateSubKey($sub) } else { $base.OpenSubKey($sub) }
}
function Get-RegVal([string]$path, [string]$name) {
  $k = Open-Reg $path $false
  if (-not $k) { return @{ Key = $false; Exists = $false; Data = $null; Kind = $null } }
  try {
    $has = $k.GetValueNames() -contains $name
    $data = if ($has) { , $k.GetValue($name, $null, 'DoNotExpandEnvironmentNames') } else { $null }
    @{ Key = $true; Exists = $has; Kind = $(if ($has) { "$($k.GetValueKind($name))" }); Data = $data }
  } finally { $k.Close() }
}
function Set-RegVal([string]$path, [string]$name, $data, [string]$kind) {
  $k = Open-Reg $path $true
  try { $k.SetValue($name, $data, [Microsoft.Win32.RegistryValueKind]$kind) } finally { $k.Close() }
}
function Remove-RegVal([string]$path, [string]$name, [bool]$dropKey) {
  if (-not (Get-RegVal $path $name).Exists) { return }
  $k = Open-Reg $path $true
  try { $k.DeleteValue($name, $false); $empty = -not $k.ValueCount -and -not $k.SubKeyCount } finally { $k.Close() }
  if ($dropKey -and $empty) {   # a key we made ourselves
    $i = $path.LastIndexOf('\'); $p = Open-Reg $path.Substring(0, $i) $true
    try { $p.DeleteSubKey($path.Substring($i + 1), $false) } catch {} finally { $p.Close() }
  }
}
function Test-Same($a, $b) { if ($a -is [array] -or $b -is [array]) { (@($a) -join ',') -eq (@($b) -join ',') } else { "$a" -eq "$b" } }
function Test-Ours($r) { $v = Get-RegVal $r[0] $r[1]; $v.Exists -and (Test-Same $v.Data $r[2]) }

# ---------- services ----------
# 'Name_*' is a per-user service: Windows makes Name_1a2b from the template Name at every sign-in
function Get-Start([string]$s) { (Get-RegVal "$SvcKey\$($s -replace '_\*$')" 'Start').Data }
$sysQueue = New-Object System.Collections.Generic.List[string]
function Set-Start([string]$s, [int]$v) {
  $name = $s -replace '_\*$'
  if ($null -eq (Get-Start $s)) { return }
  if ($name -eq $s -and (Get-Start $s) -ne $v) {   # tell the service manager too, or it keeps the old type until a restart
    $delay = Get-RegVal "$SvcKey\$name" 'DelayedAutostart'
    & sc.exe config $name start= @{ 2 = 'auto'; 3 = 'demand'; 4 = 'disabled' }[$v] | Out-Null
    if ($delay.Exists -and (Get-RegVal "$SvcKey\$name" 'DelayedAutostart').Data -ne $delay.Data) { try { Set-RegVal "$SvcKey\$name" 'DelayedAutostart' $delay.Data 'DWord' } catch {} }
  }
  $all = @($name)
  if ($name -ne $s) { $all += @((Get-ChildItem 'HKLM:\SYSTEM\CurrentControlSet\Services').PSChildName | Where-Object { $_ -match "^$([regex]::Escape($name))_[0-9a-f]+$" }) }
  foreach ($n in $all) {
    if ((Get-Start $n) -eq $v) { continue }
    try { Set-RegVal "$SvcKey\$n" 'Start' $v 'DWord' }
    catch { $sysQueue.Add("reg add `"HKLM\SYSTEM\CurrentControlSet\Services\$n`" /v Start /t REG_DWORD /d $v /f") }
  }
  foreach ($n in $all) { if ($v -eq 4) { & sc.exe stop $n | Out-Null } elseif ($v -eq 2) { & sc.exe start $n | Out-Null } }
}
# a few service keys accept changes only from SYSTEM: a one-off task makes those
function Invoke-SystemQueue {
  if (-not $sysQueue.Count) { return }
  $cmd = Join-Path $QuantDir 'as-system.cmd'
  Set-Content $cmd (@('@echo off') + $sysQueue) -Encoding ASCII
  $sysQueue.Clear()
  try { Invoke-Task 'QuantOSApply' "$env:windir\System32\cmd.exe" "/c `"$cmd`"" 'SYSTEM' } finally { Remove-Item $cmd -ErrorAction SilentlyContinue }
}
function New-TaskSet { New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 2) -Priority 4 }   # tasks otherwise run at low priority, and what they start inherits it
# Runs one command through Task Scheduler and waits: as SYSTEM, or as the signed-in person without administrator rights
function Invoke-Task([string]$name, [string]$exe, [string]$arg, [string]$who) {
  $p = if ($who -eq 'SYSTEM') { New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest }
       else { New-ScheduledTaskPrincipal -UserId $who -LogonType Interactive -RunLevel Limited }
  Register-ScheduledTask $name -Action (New-ScheduledTaskAction -Execute $exe -Argument $arg) -Principal $p -Settings (New-TaskSet) -Force | Out-Null
  try {
    Start-ScheduledTask $name
    $result = 267011   # "has not run yet"
    for ($i = 0; $i -lt 160 -and $result -in 267011, 267009; $i++) { Start-Sleep -Milliseconds 250; $result = (Get-ScheduledTaskInfo $name).LastTaskResult }   # 267009 = running
    if ($result) { throw "$name ended with $result" }
  } finally { Unregister-ScheduledTask $name -Confirm:$false }
}

# ---------- scheduled tasks ----------
# Straight from the scheduler: the ScheduledTasks cmdlets take a second or more for each task.
$sched = $null
function Open-Task([string]$t) {
  if (-not $script:sched) { $script:sched = New-Object -ComObject Schedule.Service; $script:sched.Connect() }
  $i = $t.LastIndexOf('\')
  try { $script:sched.GetFolder($t.Substring(0, $i)).GetTask($t.Substring($i + 1)) } catch {}   # nothing: this PC doesn't have it
}
function Get-TaskOn([string]$t) { $x = Open-Task $t; if ($x) { [bool]$x.Enabled } }
function Set-TaskOn([string]$t, [bool]$on) { $x = Open-Task $t; if ($x -and $x.Enabled -ne $on) { $x.Enabled = $on } }

# ---------- custom parts used by tweaks.ps1 ----------
function Set-MemoryTasks([bool]$on) {
  foreach ($n in 'QuantOSCacheCap', 'QuantOSEtwTrim') { if (Get-ScheduledTask $n -ErrorAction SilentlyContinue) { Unregister-ScheduledTask $n -Confirm:$false } }
  if (-not $on) { return }
  Copy-Item (Join-Path $EngineDir 'tools\quantos.exe') (Join-Path $QuantDir 'quantos.exe') -Force
  $p = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  # keeps the system file cache's working set at 64 MB; what it drops is still served from standby memory
  Register-ScheduledTask QuantOSCacheCap -Action (New-ScheduledTaskAction -Execute (Join-Path $QuantDir 'quantos.exe') -Argument '--tune-cache 64') `
    -Trigger (New-ScheduledTaskTrigger -AtStartup) -Principal $p -Settings (New-TaskSet) -Force | Out-Null
  # loggers that only feed diagnostics; they come back at each start, so this runs 30 s after it
  $cmd = ('WiFiSession', 'Diagtrack-Listener', 'NetCore', 'RadioMgr', 'LwtNetLog', 'Circular Kernel Context Logger', 'SQMLogger' | ForEach-Object { "logman stop `"$_`" -ets" }) -join ' & '
  $t = New-ScheduledTaskTrigger -AtStartup; $t.Delay = 'PT30S'
  Register-ScheduledTask QuantOSEtwTrim -Action (New-ScheduledTaskAction -Execute "$env:windir\System32\cmd.exe" -Argument "/c $cmd") -Trigger $t -Principal $p -Settings (New-TaskSet) -Force | Out-Null
  Start-ScheduledTask QuantOSCacheCap; Start-ScheduledTask QuantOSEtwTrim
}
# The file manager belongs to the person, not the PC, so its switch runs as them
function Get-FilesVals {
  foreach ($k in 'Directory', 'Drive') { foreach ($p in 'shell', 'shell\open\command', 'shell\explore\command') { , @("HKCU\Software\Classes\$k\$p", '') } }
  , @($ADV, 'DisabledHotkeys')
}
function Invoke-Files([string]$mode) {
  $b = Read-Backup
  if ($mode -eq 'on' -and -not $b.Extra.ContainsKey('Files')) {   # another file manager may be registered already
    $b.Extra.Files = @(Get-FilesVals | ForEach-Object { @{ Path = $_[0]; Name = $_[1]; Was = (Get-RegVal $_[0] $_[1]) } }); Save-Backup $b
  }
  Invoke-Task 'QuantOSFilesSwitch' (Join-Path $EngineDir 'QuantOSPanel.exe') "--files $mode" $QuantUser
  if ($mode -eq 'off' -and $b.Extra.ContainsKey('Files')) {
    foreach ($f in $b.Extra.Files) { if ($f.Was.Exists) { Set-RegVal $f.Path $f.Name $f.Was.Data $f.Was.Kind } }
    $b.Extra.Remove('Files'); Save-Backup $b
  }
}
# Whether Defender is checking files, and whether Tamper Protection is on. No answer means it isn't running.
function Get-Defender {
  try { $s = Get-MpComputerStatus -ErrorAction Stop; @{ RealTime = [bool]$s.RealTimeProtectionEnabled; Tamper = [bool]$s.IsTamperProtected } }
  catch { @{ RealTime = $false; Tamper = $false } }
}
function Set-Reserve([string]$state) {
  & dism.exe /Online /Set-ReservedStorageState /State:$state /English | Out-Null
  if ($LASTEXITCODE -eq 0x800f0978) { throw 'Windows is busy with an update. Try again after a restart.' }
  if ($LASTEXITCODE) { throw "Windows refused ($($LASTEXITCODE.ToString('X8')))" }
}

# ---------- one setting ----------
function Get-Tweak([string]$id) { $Tweaks | Where-Object { $_.Id -eq $id } }
# 'on', 'off' or 'part'. A service this PC doesn't have counts for neither.
function Get-TweakState($t) {
  if ($t.Can -and -not (& $t.Can)) { return 'none' }
  # none of our values: off, even if something else (another antivirus, say) has the same effect
  if ($t.Reg -and $t.Get -and -not @($t.Reg | Where-Object { Test-Ours $_ }).Count) { return 'off' }
  $s = @(
    foreach ($r in $t.Reg) { [bool](Test-Ours $r) }
    if ($t.Svc) { foreach ($n in $t.Svc.Keys) { $v = Get-Start $n; if ($null -ne $v) { $v -eq $t.Svc[$n] } } }
    if ($t.Get) { [bool](& $t.Get) }
  )
  if (-not $s.Count) { 'none' } elseif ($s -notcontains $false) { 'on' } elseif ($s -notcontains $true) { 'off' } else { 'part' }
}
# Turns a setting on, or back off. Returns what went wrong, one line each.
#   -Exact  only put back what QuantOS recorded ("Undo everything"). Without it, switching off a setting that was
#           already like this before QuantOS gives the Windows default, so the switch always does something.
function Set-Tweak($t, [bool]$on, [switch]$Exact) {
  $bad = New-Object System.Collections.Generic.List[string]
  if ($on -and $t.Id -eq 'NoDefender' -and (Get-Defender).Tamper) { return 'Tamper Protection is on. Turn it off in Windows Security first.' }
  $b = Read-Backup
  $key = "on:$($t.Id)"
  if ($on) {
    foreach ($r in $t.Reg) { $k = "$($r[0])|$($r[1])"; if (-not $b.Reg.ContainsKey($k)) { $b.Reg[$k] = Get-RegVal $r[0] $r[1] } }
    if ($t.Svc) { foreach ($n in $t.Svc.Keys) { $v = Get-Start $n; if ($null -ne $v -and -not $b.Svc.ContainsKey($n)) { $b.Svc[$n] = $v } } }
    foreach ($n in $t.Tasks) { $v = Get-TaskOn $n; if ($null -ne $v -and -not $b.Task.ContainsKey($n)) { $b.Task[$n] = $v } }
    if ($t.On -and -not $b.Extra.ContainsKey($key)) { $b.Extra[$key] = if ($t.Get) { [bool](& $t.Get) } else { $false } }
    Save-Backup $b
    foreach ($r in $t.Reg) { try { Set-RegVal $r[0] $r[1] $r[2] $r[3] } catch { $bad.Add("$($r[1]): $($_.Exception.GetBaseException().Message)") } }
    if ($t.Svc) { foreach ($n in $t.Svc.Keys) { try { Set-Start $n $t.Svc[$n] } catch { $bad.Add("${n}: $($_.Exception.Message)") } } }
    foreach ($n in $t.Tasks) { if ($b.Task[$n]) { try { Set-TaskOn $n $false } catch { $bad.Add("task $(Split-Path $n -Leaf): $($_.Exception.GetBaseException().Message)") } } }
    if ($t.On) { try { & $t.On | Out-Null } catch { $bad.Add($_.Exception.Message) } }
  } else {
    foreach ($r in $t.Reg) {
      $k = "$($r[0])|$($r[1])"; $was = $b.Reg[$k]
      try {
        if (Test-Ours $r) {
          $already = $was -and $was.Exists -and (Test-Same $was.Data $r[2])
          if ($was -and -not $already) { if ($was.Exists) { Set-RegVal $r[0] $r[1] $was.Data $was.Kind } else { Remove-RegVal $r[0] $r[1] (-not $was.Key) } }
          elseif (-not $Exact) { if ($r.Count -gt 4) { Set-RegVal $r[0] $r[1] $r[4] $r[3] } else { Remove-RegVal $r[0] $r[1] $false } }
        }
        $b.Reg.Remove($k)
      } catch { $bad.Add("$($r[1]): $($_.Exception.GetBaseException().Message)") }
    }
    if ($t.Svc) { foreach ($n in $t.Svc.Keys) {
      $was = $b.Svc[$n]
      try {
        if ((Get-Start $n) -eq $t.Svc[$n]) {
          if ($null -ne $was -and $was -ne $t.Svc[$n]) { Set-Start $n $was } elseif (-not $Exact) { Set-Start $n $t.SvcDefault[$n] }
        }
        $b.Svc.Remove($n)
      } catch { $bad.Add("${n}: $($_.Exception.Message)") }
    } }
    foreach ($n in $t.Tasks) {
      if ($b.Task[$n] -or (-not $Exact -and -not $b.Task.ContainsKey($n))) { try { Set-TaskOn $n $true } catch { $bad.Add("task $(Split-Path $n -Leaf): $($_.Exception.GetBaseException().Message)") } }
      $b.Task.Remove($n)
    }
    Save-Backup $b
    if ($t.Off -and (-not $Exact -or ($b.Extra.ContainsKey($key) -and -not $b.Extra[$key]))) { try { & $t.Off | Out-Null } catch { $bad.Add($_.Exception.Message) } }
    if (-not $bad.Count) { $b = Read-Backup; $b.Extra.Remove($key); Save-Backup $b }
  }
  try { Invoke-SystemQueue } catch { $bad.Add($_.Exception.Message) }
  # what was asked for, checked rather than assumed
  if ($on) {
    foreach ($r in $t.Reg) { if (-not (Test-Ours $r) -and -not ($bad -match [regex]::Escape($r[1]))) { $bad.Add("$($r[1]): Windows put its own value back") } }
    if ($t.Svc) { foreach ($n in $t.Svc.Keys) { $v = Get-Start $n; if ($null -ne $v -and $v -ne $t.Svc[$n]) { $bad.Add("${n}: Windows did not allow the change") } } }
  }
  try { [QuantOSUi.Sys]::SettingsChanged() } catch {}
  Write-Log "$($t.Id) -> $(if ($on) { 'on' } else { 'off' })$(if ($bad.Count) { ' PROBLEMS: ' + ($bad -join '; ') })"
  $bad
}
# settings with something recorded: the ones QuantOS switched
function Get-Changed {
  $b = Read-Backup
  foreach ($t in $Tweaks) {
    $hit = $b.Extra.ContainsKey("on:$($t.Id)")
    foreach ($r in $t.Reg) { if ($b.Reg.ContainsKey("$($r[0])|$($r[1])")) { $hit = $true } }
    if ($t.Svc) { foreach ($n in $t.Svc.Keys) { if ($b.Svc.ContainsKey($n)) { $hit = $true } } }
    if ($hit) { $t }
  }
}

# ---------- apps ----------
# apps from the list that this PC has, and whether this person has opened them (File Explorer keeps a count)
function Get-PresentApps {
  $used = @{}
  $ua = Open-Reg "$CV\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count" $false
  if ($ua) {
    foreach ($v in $ua.GetValueNames()) {
      $d = $ua.GetValue($v); if ($d -isnot [byte[]] -or $d.Length -lt 8 -or [BitConverter]::ToInt32($d, 4) -lt 1) { continue }
      $n = -join ($v.ToCharArray() | ForEach-Object { $c = [int]$_; if ($c -ge 65 -and $c -le 90) { [char](($c - 52) % 26 + 65) } elseif ($c -ge 97 -and $c -le 122) { [char](($c - 84) % 26 + 97) } else { $_ } })
      if ($n -match '^([\w.-]+)_[a-z0-9]{13}!') { $used[$Matches[1]] = $true }
    }
    $ua.Close()
  }
  $have = @{}; Get-AppxPackage | ForEach-Object { $have[$_.Name] = $_.PackageFamilyName }
  foreach ($a in $AppList) { if ($have[$a.Id]) { @{ Id = $a.Id; Name = $a.Name; Family = $have[$a.Id]; Used = [bool]$used[$a.Id]; Default = $a.Default -and -not $used[$a.Id] } } }
}
function Test-AppGone([string]$id) {
  -not @(Get-AppxPackage -AllUsers -Name $id | Where-Object { @($_.PackageUserInformation | Where-Object { "$($_.InstallState)" -like 'Installed*' }).Count }).Count
}
function Remove-App([string]$id) {
  $name = ($AppList | Where-Object { $_.Id -eq $id }).Name
  if (-not $name) { throw "not in the list: $id" }
  $pk = @(Get-AppxPackage -AllUsers -Name $id)
  if ($pk.Count) { $b = Read-Backup; $b.Apps[$id] = @{ Name = $name; Family = $pk[0].PackageFamilyName; When = (Get-Date -Format s) }; Save-Backup $b }
  # the copy Windows gives to new accounts, then the installed ones
  Get-AppxProvisionedPackage -Online | Where-Object { $_.DisplayName -eq $id } | ForEach-Object { try { Remove-AppxProvisionedPackage -Online -PackageName $_.PackageName -ErrorAction Stop | Out-Null } catch { Write-Log "$id for new accounts: $($_.Exception.Message)" } }
  foreach ($p in $pk) { try { Remove-AppxPackage -Package $p.PackageFullName -AllUsers -ErrorAction Stop } catch { Write-Log "${id}: $($_.Exception.Message)" } }
  $gone = Test-AppGone $id
  if (-not $gone) { $b = Read-Backup; $b.Apps.Remove($id); Save-Backup $b; "$name could not be removed" }
  Write-Log "app $id $(if ($gone) { 'removed' } else { 'NOT removed' })"
}

# ---------- the PC ----------
function Get-Stats {
  $m = [QuantOSUi.Sys]::Memory()
  @{ UsedGB = [Math]::Round($m[0] / 1GB, 2); TotalGB = [Math]::Round($m[1] / 1GB, 1); Processes = [int]$m[2]; Services = @(Get-Service | Where-Object Status -eq 'Running').Count }
}
# why QuantOS won't slim this PC, or nothing
function Get-Blocker {
  if ([Environment]::OSVersion.Version.Build -lt 22000) { return 'QuantOS needs Windows 11. This PC has an older version.' }
  if ((Get-CimInstance Win32_ComputerSystem).PartOfDomain -or (Test-Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CloudDomainJoin\JoinInfo\*')) { return 'This PC is managed by a work or school. Ask them before changing it.' }
}
# Returns nothing when a restore point was made, or the reason it wasn't
function New-RestorePoint {
  $k = 'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore'; $n = 'SystemRestorePointCreationFrequency'
  $was = Get-RegVal $k $n
  try {
    $old = @(Get-ComputerRestorePoint -ErrorAction SilentlyContinue | ForEach-Object SequenceNumber)
    Enable-ComputerRestore -Drive "$env:SystemDrive\" -ErrorAction Stop
    Set-RegVal $k $n 0 'DWord'   # Windows otherwise skips a second point within a day, without saying so
    Checkpoint-Computer -Description 'Before QuantOS (beta)' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop -WarningAction SilentlyContinue
    if (-not @(Get-ComputerRestorePoint | Where-Object { $_.SequenceNumber -notin $old }).Count) { 'Windows did not create it' }
  } catch { $_.Exception.Message } finally { if ($was.Exists) { Set-RegVal $k $n $was.Data $was.Kind } else { Remove-RegVal $k $n $false } }
}

# ---------- install and remove the Panel itself ----------
$panelExe = Join-Path $QuantDir 'QuantOSPanel.exe'
$panelLnk = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\QuantOS Panel (beta).lnk'
$panelArp = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\QuantOS'
function Install-Panel([string]$version) {
  New-Item -ItemType Directory -Force $QuantDir | Out-Null
  try { Copy-Item (Join-Path $EngineDir 'QuantOSPanel.exe') $panelExe -Force } catch { if (-not (Test-Path $panelExe)) { throw } }   # in use: already there
  $s = (New-Object -ComObject WScript.Shell).CreateShortcut($panelLnk)
  $s.TargetPath = $panelExe; $s.Arguments = '--panel'; $s.Description = 'Switch QuantOS settings on and off'; $s.Save()
  New-Item $panelArp -Force | Out-Null
  foreach ($v in @{ DisplayName = 'QuantOS (beta)'; DisplayVersion = $version; Publisher = 'QuantOS project'; DisplayIcon = $panelExe
                    UninstallString = "`"$panelExe`" --undo"; URLInfoAbout = 'https://github.com/ykdotdev/QuantOS' }.GetEnumerator()) { Set-ItemProperty $panelArp $v.Key $v.Value }
  foreach ($v in 'NoModify', 'NoRepair') { Set-ItemProperty $panelArp $v 1 -Type DWord }
}
function Remove-Panel { Remove-Item $panelLnk -Force -ErrorAction SilentlyContinue; Remove-Item $panelArp -Recurse -Force -ErrorAction SilentlyContinue }

# ---------- whole runs. $Report is called with (done, total, text) ----------
# Nothing but the Panel is installed until the restore point exists (or the person chose to go on without one).
function Invoke-Slim([string[]]$apps, [string[]]$ids, [string]$version, [bool]$skipRestore, [scriptblock]$Report) {
  $problems = New-Object System.Collections.Generic.List[string]
  $total = $apps.Count + $ids.Count + 1; $n = 0
  if (-not $skipRestore) {
    & $Report 0 $total 'Making a restore point'
    $e = New-RestorePoint
    if ($e) { Write-Log "no restore point: $e"; return @{ Restore = "$e"; Problems = @() } }
  }
  $b = Read-Backup; if (-not $b.Before) { $b.Before = Get-Stats }; Save-Backup $b
  Install-Panel $version   # before any change, so there is a way back even if this stops halfway
  foreach ($a in $apps) { $n++; & $Report $n $total "Removing $(($AppList | Where-Object { $_.Id -eq $a }).Name)"; foreach ($x in @(Remove-App $a)) { $problems.Add($x) } }
  foreach ($i in $ids) { $n++; $t = Get-Tweak $i; & $Report $n $total $t.Name; foreach ($x in @(Set-Tweak $t $true)) { $problems.Add("$($t.Name): $x") } }
  & $Report $total $total 'Done'
  @{ Restore = $null; Problems = @($problems) }
}
function Invoke-Undo([scriptblock]$Report) {
  $problems = New-Object System.Collections.Generic.List[string]
  $list = @(Get-Changed); $n = 0
  foreach ($t in $list) { & $Report $n $list.Count $t.Name; $n++; foreach ($x in @(Set-Tweak $t $false -Exact)) { $problems.Add("$($t.Name): $x") } }
  $apps = @((Read-Backup).Apps.Values)
  # everything is back, so the record has done its job. With problems it stays, and undo can be run again.
  if (-not $problems.Count) { Remove-Panel; if (Test-Path $BackupFile) { Move-Item $BackupFile (Join-Path $QuantDir 'backup-undone.xml') -Force } }
  & $Report $list.Count $list.Count 'Done'
  @{ Problems = @($problems); Apps = $apps; After = @($list | ForEach-Object { $_.After } | Where-Object { $_ }) }
}
