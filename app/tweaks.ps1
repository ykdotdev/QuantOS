# tweaks.ps1 - what QuantOS can change on a PC that already has Windows. engine.ps1 applies and undoes it.
# One registry value or service belongs to one setting only, so switching one never disturbs another.
#   Reg    path, name, our value, type, Windows default (left out when the default is "not there")
#   Svc    services and the start type we give them (4 = disabled). 'Name_*' = one copy per user
#   Tasks  scheduled tasks we disable
#   On / Off / Get  for what isn't a plain value;  Can  whether this PC has it at all
#   Default  ticked in "Slim this PC". Gentler than the ISO: this is somebody's working PC, so how the
#            desktop looks and anything people may rely on stays as it is unless they ask for it.
#   Ask    the window asks before switching it on;  Part, After  what it says when half on, and once it is off again
#   Needs  'restart' or 'signout' when the change only finishes then
$PM = 'HKLM\SOFTWARE\Policies\Microsoft'
$UP = 'HKCU\Software\Policies\Microsoft'
$CV = 'HKCU\Software\Microsoft\Windows\CurrentVersion'
$ADV = "$CV\Explorer\Advanced"
$SvcKey = 'HKLM\SYSTEM\CurrentControlSet\Services'

$Tweaks = @(
  # ---------- privacy ----------
  @{ Id = 'NoAds'; Group = 'Privacy'; Default = $true; Needs = 'signout'
     Name = 'No ads, tips or suggestions'; Info = 'Start, Settings and File Explorer stop showing promotions, and apps stop installing themselves.'
     Reg = @(
       , @("$PM\Windows\CloudContent", 'DisableWindowsConsumerFeatures', 1, 'DWord')
       , @("$PM\Windows\CloudContent", 'DisableCloudOptimizedContent', 1, 'DWord')
       , @("$PM\Windows\CloudContent", 'DisableConsumerAccountStateContent', 1, 'DWord')
       , @("$PM\Windows\AdvertisingInfo", 'DisabledByGroupPolicy', 1, 'DWord')
       , @("$UP\Windows\CloudContent", 'DisableTailoredExperiencesWithDiagnosticData', 1, 'DWord')
       , @("$CV\AdvertisingInfo", 'Enabled', 0, 'DWord', 1)
       , @("$CV\UserProfileEngagement", 'ScoobeSystemSettingEnabled', 0, 'DWord')
       , @($ADV, 'Start_IrisRecommendations', 0, 'DWord')
       , @($ADV, 'ShowSyncProviderNotifications', 0, 'DWord', 1)
       foreach ($v in 'ContentDeliveryAllowed', 'OemPreInstalledAppsEnabled', 'PreInstalledAppsEnabled', 'SilentInstalledAppsEnabled',
         'SoftLandingEnabled', 'SystemPaneSuggestionsEnabled', 'SubscribedContent-310093Enabled', 'SubscribedContent-338388Enabled',
         'SubscribedContent-338389Enabled', 'SubscribedContent-338393Enabled', 'SubscribedContent-353694Enabled',
         'SubscribedContent-353696Enabled', 'SubscribedContent-353698Enabled') { , @("$CV\ContentDeliveryManager", $v, 0, 'DWord', 1) }
     ) }

  @{ Id = 'NoTelemetry'; Group = 'Privacy'; Default = $true; Needs = ''
     Name = 'Send less to Microsoft'; Info = 'Diagnostic data goes to the lowest level your edition allows. Error reports and their background tasks stop.'
     Reg = @(
       , @("$PM\Windows\DataCollection", 'AllowTelemetry', 0, 'DWord')
       , @("$PM\Windows\DataCollection", 'DoNotShowFeedbackNotifications', 1, 'DWord')
       , @("$PM\Windows\AppCompat", 'DisableInventory', 1, 'DWord')
       , @("$PM\Windows\Windows Error Reporting", 'Disabled', 1, 'DWord')
     )
     Svc = [ordered]@{ DiagTrack = 4; dmwappushservice = 4; WerSvc = 4; diagsvc = 4; InventorySvc = 4 }
     SvcDefault = @{ DiagTrack = 2; dmwappushservice = 3; WerSvc = 3; diagsvc = 3; InventorySvc = 2 }
     Tasks = '\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser', '\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser Exp',
       '\Microsoft\Windows\Application Experience\ProgramDataUpdater', '\Microsoft\Windows\Application Experience\StartupAppTask',
       '\Microsoft\Windows\Application Experience\PcaPatchDbTask', '\Microsoft\Windows\Application Experience\MareBackup',
       '\Microsoft\Windows\Autochk\Proxy', '\Microsoft\Windows\Customer Experience Improvement Program\Consolidator',
       '\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip', '\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector',
       '\Microsoft\Windows\Feedback\Siuf\DmClient', '\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload',
       '\Microsoft\Windows\Flighting\FeatureConfig\UsageDataReporting', '\Microsoft\Windows\Windows Error Reporting\QueueReporting' }

  @{ Id = 'NoCopilot'; Group = 'Privacy'; Default = $true; Needs = 'signout'
     Name = 'Copilot and Recall off'; Info = 'Blocks them by policy, even if an update brings them back.'
     Reg = @(
       , @("$PM\Windows\WindowsCopilot", 'TurnOffWindowsCopilot', 1, 'DWord')
       , @("$UP\Windows\WindowsCopilot", 'TurnOffWindowsCopilot', 1, 'DWord')
       , @("$PM\Windows\WindowsAI", 'DisableAIDataAnalysis', 1, 'DWord')
       , @("$PM\Windows\WindowsAI", 'AllowRecallEnablement', 0, 'DWord')
       , @($ADV, 'ShowCopilotButton', 0, 'DWord')
     ) }

  @{ Id = 'NoWidgets'; Group = 'Privacy'; Default = $true; Needs = 'restart'
     Name = 'Widgets and news feed off'; Info = 'The Widgets button and its background processes go away.'
     Reg = @(, @("$PM\Dsh", 'AllowNewsAndInterests', 0, 'DWord')) }

  @{ Id = 'NoWebSearch'; Group = 'Privacy'; Default = $true; Needs = 'signout'
     Name = 'No web results in Start search'; Info = 'Start searches only your PC.'
     Reg = @(
       , @("$PM\Windows\Windows Search", 'AllowCortana', 0, 'DWord')
       , @("$PM\Windows\Windows Search", 'DisableWebSearch', 1, 'DWord')
       , @("$PM\Windows\Windows Search", 'ConnectedSearchUseWeb', 0, 'DWord')
       , @("$UP\Windows\Explorer", 'DisableSearchBoxSuggestions', 1, 'DWord')
       , @("$CV\Search", 'BingSearchEnabled', 0, 'DWord')
     ) }

  @{ Id = 'NoActivity'; Group = 'Privacy'; Default = $true; Needs = 'signout'
     Name = 'No activity history or typing data'; Info = 'Windows stops keeping a history of what you open and stops learning from what you type.'
     Reg = @(
       , @("$PM\Windows\System", 'PublishUserActivities', 0, 'DWord')
       , @("$PM\Windows\System", 'EnableActivityFeed', 0, 'DWord')
       , @("$PM\InputPersonalization", 'AllowInputPersonalization', 0, 'DWord')
     ) }

  # ---------- desktop ----------
  @{ Id = 'FileManager'; Group = 'Desktop'; Default = $false; Needs = ''; Slow = $true
     Name = 'QuantOS file manager'; Info = 'Folders, drives and Win+E open in it instead of File Explorer. The taskbar blinks once while it switches.'
     Get = { "$((Get-RegVal 'HKCU\Software\Classes\Directory\shell\open\command' '').Data)" -like '*\QuantOS\quantos.exe*' }
     On = { Invoke-Files 'on' }
     Off = { Invoke-Files 'off' } }

  @{ Id = 'ShowExtensions'; Group = 'Desktop'; Default = $false; Needs = ''
     Name = 'Show file extensions'; Info = 'Shows .exe, .pdf and so on, which also helps spot fake files.'
     Reg = @(, @($ADV, 'HideFileExt', 0, 'DWord', 1)) }

  @{ Id = 'CleanTaskbar'; Group = 'Desktop'; Default = $false; Needs = ''
     Name = 'Tidy taskbar'; Info = 'Hides the search box and the Task View button. Press the Windows key and type to search.'
     Reg = @(
       , @($ADV, 'ShowTaskViewButton', 0, 'DWord', 1)
       , @("$CV\Search", 'SearchboxTaskbarMode', 0, 'DWord', 2)
     ) }

  @{ Id = 'ExplorerThisPC'; Group = 'Desktop'; Default = $false; Needs = ''
     Name = 'File Explorer opens to This PC'; Info = 'Shows your drives first instead of Home.'
     Reg = @(, @($ADV, 'LaunchTo', 1, 'DWord')) }

  @{ Id = 'LightEffects'; Group = 'Desktop'; Default = $false; Needs = 'signout'
     Name = 'Fewer animations'; Info = 'Menus and windows appear at once. Rounded corners and the Windows 11 look stay.'
     Reg = @(
       , @("$CV\Explorer\VisualEffects", 'VisualFXSetting', 3, 'DWord')
       , @('HKCU\Control Panel\Desktop', 'MenuShowDelay', '0', 'String', '400')
       , @('HKCU\Control Panel\Desktop', 'UserPreferencesMask', [byte[]](0x90, 0x12, 0x03, 0x80, 0x10, 0, 0, 0), 'Binary', [byte[]](0x9E, 0x1E, 0x07, 0x80, 0x12, 0, 0, 0))
       , @('HKCU\Control Panel\Desktop\WindowMetrics', 'MinAnimate', '0', 'String', '1')
       , @($ADV, 'TaskbarAnimations', 0, 'DWord', 1)
     ) }

  # ---------- performance ----------
  @{ Id = 'LowMemory'; Group = 'Performance'; Default = $true; Needs = 'restart'; Slow = $true
     Name = 'Low-memory tuning'; Info = 'Windows services share processes, as on PCs with little memory. The file cache is kept small and diagnostic logging stops.'
     Reg = @(
       , @('HKLM\SYSTEM\CurrentControlSet\Control', 'SvcHostSplitThresholdInKB', 0x7FFFFFFF, 'DWord', 0x380000)
       , @("$PM\Edge", 'StartupBoostEnabled', 0, 'DWord')
       , @("$PM\Edge", 'BackgroundModeEnabled', 0, 'DWord')
     )
     Svc = [ordered]@{ SysMain = 4; Ndu = 4 }
     SvcDefault = @{ SysMain = 2; Ndu = 2 }
     On = { Set-MemoryTasks $true }
     Off = { Set-MemoryTasks $false } }

  @{ Id = 'TrimServices'; Group = 'Performance'; Default = $true; Needs = ''
     Name = 'Stop services most people never use'; Info = 'Offline maps, shop demo mode, shortcut tracking, the compatibility assistant and Windows AI services. Printing, sharing, Xbox and Bluetooth are left alone.'
     Svc = [ordered]@{ MapsBroker = 4; RetailDemo = 4; TrkWks = 4; PcaSvc = 4; whesvc = 4; WSAIFabricSvc = 4 }
     SvcDefault = @{ MapsBroker = 2; RetailDemo = 3; TrkWks = 2; PcaSvc = 2; whesvc = 2; WSAIFabricSvc = 2 }
     Tasks = '\Microsoft\Windows\Maps\MapsToastTask', '\Microsoft\Windows\Maps\MapsUpdateTask' }

  @{ Id = 'NoDeviceSync'; Group = 'Performance'; Default = $false; Needs = 'restart'
     Name = 'Stop phone, contacts and device sync'; Info = 'Turns off Phone Link, nearby sharing, and calendar and contact sync in built-in apps. Leave this alone if you use any of them.'
     Svc = [ordered]@{ CDPSvc = 4; 'CDPUserSvc_*' = 4; 'CloudBackupRestoreSvc_*' = 4; 'PimIndexMaintenanceSvc_*' = 4; 'UnistoreSvc_*' = 4; 'UserDataSvc_*' = 4; 'OneSyncSvc_*' = 4; 'MessagingService_*' = 4 }
     SvcDefault = @{ CDPSvc = 2; 'CDPUserSvc_*' = 2; 'CloudBackupRestoreSvc_*' = 3; 'PimIndexMaintenanceSvc_*' = 3; 'UnistoreSvc_*' = 3; 'UserDataSvc_*' = 3; 'OneSyncSvc_*' = 2; 'MessagingService_*' = 3 } }

  @{ Id = 'NoIndexer'; Group = 'Performance'; Default = $false; Needs = ''
     Name = 'No search indexing'; Info = 'Saves memory and disk activity. Start still finds apps; searching for files gets slower.'
     Svc = [ordered]@{ WSearch = 4 }; SvcDefault = @{ WSearch = 2 } }

  @{ Id = 'NoBackgroundApps'; Group = 'Performance'; Default = $false; Needs = 'signout'
     Name = 'Stop Store apps running in the background'; Info = 'Apps work while open, but some stop showing notifications when closed.'
     Reg = @(
       , @("$PM\Windows\AppPrivacy", 'LetAppsRunInBackground', 2, 'DWord')
       , @("$CV\BackgroundAccessApplications", 'GlobalUserDisabled', 1, 'DWord')
     ) }

  @{ Id = 'NoGameDVR'; Group = 'Performance'; Default = $false; Needs = 'signout'
     Name = 'Game recording off'; Info = 'Turns off Game Bar capture. Games themselves are not affected.'
     Reg = @(
       , @("$PM\Windows\GameDVR", 'AllowGameDVR', 0, 'DWord')
       , @("$CV\GameDVR", 'AppCaptureEnabled', 0, 'DWord', 1)
       , @('HKCU\System\GameConfigStore', 'GameDVR_Enabled', 0, 'DWord', 1)
     ) }

  # ---------- updates and disk ----------
  @{ Id = 'ManualUpdates'; Group = 'Updates'; Default = $false; Needs = ''
     Name = 'Updates only when I ask'; Info = 'Security fixes stop arriving unless you click "Check for updates" yourself. Not recommended for most people.'
     Reg = @(
       , @("$PM\Windows\WindowsUpdate\AU", 'NoAutoUpdate', 1, 'DWord')
       , @("$PM\Windows\DeliveryOptimization", 'DODownloadMode', 0, 'DWord')
       , @("$PM\WindowsStore", 'AutoDownload', 2, 'DWord')
     ) }

  @{ Id = 'CompactOS'; Group = 'Updates'; Default = $false; Needs = ''; Slow = $true
     Name = 'Compress Windows'; Info = "Windows' own compression for small disks. Saves 2 to 4 GB and takes several minutes."
     Get = { $f = "$env:windir\System32\shell32.dll"; [QuantOSUi.Sys]::SizeOnDisk($f) -lt (Get-Item $f).Length * 0.9 }
     On = { & compact.exe /CompactOS:always | Out-Null; if ($LASTEXITCODE) { throw "compact.exe ended with $LASTEXITCODE" } }
     Off = { & compact.exe /CompactOS:never | Out-Null; if ($LASTEXITCODE) { throw "compact.exe ended with $LASTEXITCODE" } } }

  @{ Id = 'NoReservedStorage'; Group = 'Updates'; Default = $false; Needs = ''; Slow = $true
     Name = 'Free reserved storage'; Info = 'Gives back the space Windows keeps for updates, up to 7 GB. Big updates may then ask you to free space.'
     Get = { (Get-RegVal 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\ReserveManager' 'PassedPolicy').Data -eq 0 }
     On = { Set-Reserve 'Disabled' }
     Off = { Set-Reserve 'Enabled' } }

  @{ Id = 'NoHibernation'; Group = 'Updates'; Default = $false; Needs = ''
     Name = 'No hibernation'; Info = 'Frees a file about 40% the size of your memory. You lose Hibernate and Fast Startup.'
     Can = { [QuantOSUi.Sys]::Hibernation()[0] }
     Get = { -not [QuantOSUi.Sys]::Hibernation()[1] }
     On = { & powercfg.exe /hibernate off; if ($LASTEXITCODE) { throw 'Windows refused the change' } }
     Off = { & powercfg.exe /hibernate on; if ($LASTEXITCODE) { throw 'this PC does not support hibernation' } } }

  # ---------- protection ----------
  # Windows only obeys these policies while Tamper Protection is off, and only the person at the PC can turn that
  # off, in Windows Security. QuantOS asks them to and never tries to get around it. Windows deletes the older
  # DisableAntiSpyware policy by itself, so Defender's own program keeps running; only the ISO can leave it out.
  @{ Id = 'NoDefender'; Group = 'Protection'; Default = $false; Needs = 'restart'; Ask = $true
     Name = 'Turn off Defender''s real-time protection'; Info = 'Files, downloads and apps are no longer checked for viruses. Only for a test PC. Defender itself keeps running, so this saves almost no memory. The firewall stays on.'
     Part = 'Not finished: Defender is still checking files. Restart, and check that Tamper Protection is off in Windows Security.'
     After = 'Defender checks files again after a restart. Turn Tamper Protection on again in Windows Security too.'
     Reg = @(
       , @("$PM\Windows Defender\Real-Time Protection", 'DisableRealtimeMonitoring', 1, 'DWord')
       , @("$PM\Windows Defender\Real-Time Protection", 'DisableBehaviorMonitoring', 1, 'DWord')
       , @("$PM\Windows Defender\Real-Time Protection", 'DisableOnAccessProtection', 1, 'DWord')
       , @("$PM\Windows Defender\Real-Time Protection", 'DisableIOAVProtection', 1, 'DWord')
     )
     Can = { $null -ne (Get-Start 'WinDefend') }
     Get = { -not (Get-Defender).RealTime } }
)

# Apps offered for removal, by package name. Ticked = safe to lose for nearly everyone. Anything that can hold
# someone's notes, mail, videos, calls or game sign-in starts unticked, and so does any app this person has opened.
$AppList = @(
  @('Microsoft.Copilot', 'Copilot', 1), @('Microsoft.Windows.Ai.Copilot.Provider', 'Copilot provider', 1), @('MicrosoftWindows.Client.WebExperience', 'Widgets', 1),
  @('Microsoft.BingNews', 'News', 1), @('Microsoft.BingWeather', 'Weather', 1), @('Microsoft.BingSearch', 'Bing search', 1),
  @('Microsoft.MicrosoftOfficeHub', 'Microsoft 365 hub', 1), @('Microsoft.MicrosoftSolitaireCollection', 'Solitaire', 1),
  @('Microsoft.Edge.GameAssist', 'Edge Game Assist', 1), @('Microsoft.Windows.DevHome', 'Dev Home', 1), @('Microsoft.PowerAutomateDesktop', 'Power Automate', 1),
  @('Microsoft.WindowsFeedbackHub', 'Feedback Hub', 1), @('Microsoft.GetHelp', 'Get Help', 1), @('Microsoft.Getstarted', 'Tips', 1),
  @('Microsoft.StartExperiencesApp', 'Start menu promotions', 1), @('Microsoft.WindowsMaps', 'Maps', 1), @('Microsoft.549981C3F5F10', 'Cortana', 1),
  @('Microsoft.MixedReality.Portal', 'Mixed Reality Portal', 1), @('Microsoft.ZuneVideo', 'Movies & TV', 1), @('Microsoft.SkypeApp', 'Skype', 1),
  @('Clipchamp.Clipchamp', 'Clipchamp', 0), @('MSTeams', 'Teams', 0), @('Microsoft.OutlookForWindows', 'Outlook (new)', 0),
  @('microsoft.windowscommunicationsapps', 'Mail and Calendar', 0), @('Microsoft.People', 'People', 0), @('Microsoft.Office.OneNote', 'OneNote', 0),
  @('Microsoft.Todos', 'To Do', 0), @('Microsoft.MicrosoftStickyNotes', 'Sticky Notes', 0), @('Microsoft.MicrosoftJournal', 'Journal', 0),
  @('Microsoft.GamingApp', 'Xbox app', 0), @('Microsoft.XboxGamingOverlay', 'Xbox Game Bar', 0), @('Microsoft.XboxIdentityProvider', 'Xbox sign-in', 0),
  @('Microsoft.YourPhone', 'Phone Link', 0), @('MicrosoftCorporationII.QuickAssist', 'Quick Assist', 0), @('MicrosoftCorporationII.MicrosoftFamily', 'Family Safety', 0),
  @('Microsoft.BingTranslator', 'Translator', 0), @('Microsoft.WindowsAlarms', 'Clock', 0), @('Microsoft.WindowsCamera', 'Camera', 0),
  @('Microsoft.WindowsSoundRecorder', 'Sound Recorder', 0), @('Microsoft.ZuneMusic', 'Media Player', 0)
) | ForEach-Object { @{ Id = $_[0]; Name = $_[1]; Default = [bool]$_[2] } }
