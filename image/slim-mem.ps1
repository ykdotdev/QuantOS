# slim-mem.ps1 - run ELEVATED. Memory cuts that keep the Windows look, Edge / WebView2, the Store,
# notifications and sign-in working. Every change is listed in the log and undone by slim-mem-undo.ps1.
# Log: C:\Windows\Temp\slim-mem.log
$ErrorActionPreference = 'SilentlyContinue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Start-Transcript C:\Windows\Temp\slim-mem.log -Append | Out-Null
$svcKey = 'HKLM:\SYSTEM\CurrentControlSet\Services'

function Set-Start($name, $mode) {
    # Set-Service first; protected services refuse it, so fall back to the Start value
    $start = @{ Disabled = 4; Manual = 3 }[$mode]
    Set-Service $name -StartupType $mode -ErrorAction SilentlyContinue
    if ((Get-ItemProperty "$svcKey\$name" -Name Start).Start -ne $start) {
        Set-ItemProperty "$svcKey\$name" Start $start -Type DWord
    }
    if ($mode -eq 'Disabled') { Stop-Service $name -Force -NoWait -ErrorAction SilentlyContinue }
    "service $name -> $mode (Start=$((Get-ItemProperty "$svcKey\$name" -Name Start).Start))"
}

# 1. Fewer svchost processes. Windows gives every service its own svchost once RAM passes 3.5 GB;
#    raising the threshold groups them again as on low-RAM PCs (about 40 fewer processes).
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control' SvcHostSplitThresholdInKB 0x7FFFFFFF -Type DWord
'svchost grouping on'

# 2. Services most home PCs never use (wisvc is kept: Insider builds need it for updates)
#    (DPS and the WDI hosts stay on: troubleshooters, the battery report and usage history need them)
foreach ($s in 'PcaSvc', 'whesvc', 'InventorySvc',
               'WSAIFabricSvc', 'CDPSvc', 'SSDPSRV', 'MapsBroker', 'RetailDemo') {
    if (Test-Path "$svcKey\$s") { Set-Start $s Disabled }
}
# on demand only: IPv6 transition (portproxy), printing, file sharing, AutoPlay
foreach ($s in 'iphlpsvc', 'Spooler', 'LanmanServer', 'ShellHWDetection') {
    if (Test-Path "$svcKey\$s") { Set-Start $s Manual }
}
# per-user services: the template and this user's copy (Connected Devices, cloud backup, and the
# contacts / mail / messaging sync that only the old Mail, People and Messaging apps used)
foreach ($s in 'CDPUserSvc', 'CloudBackupRestoreSvc', 'PimIndexMaintenanceSvc', 'UnistoreSvc', 'UserDataSvc',
               'OneSyncSvc', 'MessagingService') {
    Get-ChildItem $svcKey | Where-Object { $_.PSChildName -eq $s -or $_.PSChildName -like "${s}_*" } | ForEach-Object {
        Set-ItemProperty $_.PSPath Start 4 -Type DWord
        Stop-Service $_.PSChildName -Force -NoWait -ErrorAction SilentlyContinue
        "service $($_.PSChildName) -> Disabled"
    }
}
# Network Data Usage driver: per-app traffic counters only; known for growing non-paged pool
Set-ItemProperty "$svcKey\Ndu" Start 4 -Type DWord
'driver Ndu -> Disabled (data usage page in Settings stays empty)'

# 3. CrossDeviceResume ("resume from phone"): sihost starts it as a packaged app at every sign-in,
#    which ignores IFEO and the Resume setting. It does not come back once ended, so a SYSTEM task
#    ends it shortly after each sign-in. The policy value is set too in case a later build honours it.
Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\CrossDeviceResume.exe' -Recurse
$pol = 'HKLM:\SOFTWARE\Microsoft\PolicyManager\default\Connectivity\DisableCrossDeviceResume'
New-Item $pol -Force | Out-Null
Set-ItemProperty $pol value 1 -Type DWord
$a = New-ScheduledTaskAction -Execute "$env:windir\System32\taskkill.exe" -Argument '/f /im CrossDeviceResume.exe'
$t = New-ScheduledTaskTrigger -AtLogOn
$t.Delay = 'PT45S'
$p = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
$st = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 1)
Register-ScheduledTask QuantOSNoResume -Action $a -Trigger $t -Principal $p -Settings $st -Force | Out-Null
Stop-Process -Name CrossDeviceResume -Force
'CrossDeviceResume: ended 45 s after each sign-in'

# 4. Cap the system file cache working set at 64 MB from boot. Pages it drops go to the standby
#    list, so re-reading a file is still served from RAM. The task runs as SYSTEM, so the exe lives
#    in Program Files where only admins can replace it.
$pf = Join-Path $env:ProgramFiles 'QuantOS'
if (-not (Test-Path (Join-Path $here 'quantos.exe'))) { 'quantos.exe not found: file cache cap skipped' } else {
New-Item -ItemType Directory -Force $pf | Out-Null
Copy-Item (Join-Path $here 'quantos.exe') $pf -Force
$a = New-ScheduledTaskAction -Execute (Join-Path $pf 'quantos.exe') -Argument '--tune-cache 64'
$t = New-ScheduledTaskTrigger -AtStartup
$p = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
$st = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 1)
Register-ScheduledTask QuantOSCacheCap -Action $a -Trigger $t -Principal $p -Settings $st -Force | Out-Null
Start-ScheduledTask QuantOSCacheCap
Start-Sleep 2
"file cache cap task: last result $((Get-ScheduledTaskInfo QuantOSCacheCap).LastTaskResult)"
}

# 5. Edge must not stay resident (WebView2 apps still start their own runtime when opened)
$edge = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
New-Item $edge -Force | Out-Null
Set-ItemProperty $edge StartupBoostEnabled 0 -Type DWord
Set-ItemProperty $edge BackgroundModeEnabled 0 -Type DWord
'Edge startup boost and background mode off'

# 6. Kernel: boot-time ETW loggers that only feed diagnostics and telemetry. Each holds non-paged
#    buffers per CPU. Their Autologger keys are writable only by TrustedInstaller, so instead of
#    changing system ACLs a SYSTEM task stops them 30 s after every boot. Event Log, UBPM (service
#    and task triggers), NTFS/ReFS, filter manager, cloud files and Windows Update sessions stay.
$etw = 'WiFiSession', 'Diagtrack-Listener', 'NetCore', 'RadioMgr',
       'LwtNetLog', 'Circular Kernel Context Logger', 'SQMLogger'
$cmd = (($etw | ForEach-Object { "logman stop `"$_`" -ets" }) -join ' & ') + ' & logman query -ets > C:\Users\Public\etw-sessions.txt'
$a = New-ScheduledTaskAction -Execute "$env:windir\System32\cmd.exe" -Argument "/c $cmd"
$t = New-ScheduledTaskTrigger -AtStartup
$t.Delay = 'PT30S'
$p = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
$st = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 2)
Register-ScheduledTask QuantOSEtwTrim -Action $a -Trigger $t -Principal $p -Settings $st -Force | Out-Null
Start-ScheduledTask QuantOSEtwTrim
'ETW: diagnostics loggers stopped now and 30 s after every boot'

Stop-Transcript | Out-Null
'Done. Restart for the svchost grouping and driver change to apply.'
