# slim-mem-undo.ps1 - run ELEVATED. Puts back everything slim-mem.ps1 changed (restart afterwards).
$ErrorActionPreference = 'SilentlyContinue'
$svcKey = 'HKLM:\SYSTEM\CurrentControlSet\Services'
Remove-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control' -Name SvcHostSplitThresholdInKB
# Windows defaults: 2 = Automatic, 3 = Manual
$defaults = @{ PcaSvc = 2; DPS = 2; WdiServiceHost = 3; WdiSystemHost = 3; whesvc = 2; InventorySvc = 2;
               WSAIFabricSvc = 2; CDPSvc = 2; SSDPSRV = 3; MapsBroker = 2; RetailDemo = 3; wisvc = 3;
               iphlpsvc = 2; Spooler = 2; LanmanServer = 2; ShellHWDetection = 2; Ndu = 2 }
foreach ($k in $defaults.Keys) { if (Test-Path "$svcKey\$k") { Set-ItemProperty "$svcKey\$k" Start $defaults[$k] -Type DWord; "$k -> $($defaults[$k])" } }
foreach ($s in 'CDPUserSvc', 'CloudBackupRestoreSvc', 'PimIndexMaintenanceSvc', 'UnistoreSvc', 'UserDataSvc', 'OneSyncSvc', 'MessagingService') {
    $v = if ($s -in 'CDPUserSvc', 'OneSyncSvc') { 2 } else { 3 }
    Get-ChildItem $svcKey | Where-Object { $_.PSChildName -eq $s -or $_.PSChildName -like "${s}_*" } | ForEach-Object { Set-ItemProperty $_.PSPath Start $v -Type DWord }
}
Unregister-ScheduledTask QuantOSEtwTrim -Confirm:$false   # loggers come back at next boot
Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\CrossDeviceResume.exe' -Recurse
Remove-Item 'HKLM:\SOFTWARE\Microsoft\PolicyManager\default\Connectivity\DisableCrossDeviceResume' -Recurse
Unregister-ScheduledTask QuantOSNoResume -Confirm:$false
Unregister-ScheduledTask QuantOSCacheCap -Confirm:$false
# the QuantOS folder stays: it holds these tools and the file manager
Remove-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Edge' -Name StartupBoostEnabled, BackgroundModeEnabled
'Undone. Restart to finish.'
