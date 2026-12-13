# catalog.psd1 - everything the builder can change. Read by the GUI (to show the choices),
# build.ps1 (to apply them to the ISO) and image\firstboot.ps1 (for what runs at first sign-in).
# Default = $true means it is ticked unless you untick it.
@{
  # Preinstalled apps. Id = the app's package name in the image.
  Apps = @(
    @{ Id = 'Microsoft.Copilot';                       Name = 'Copilot';                         Default = $true }
    @{ Id = 'Microsoft.Windows.Ai.Copilot.Provider';   Name = 'Copilot provider';                Default = $true }
    @{ Id = 'MicrosoftWindows.Client.WebExperience';   Name = 'Widgets';                         Default = $true }
    @{ Id = 'Microsoft.BingNews';                      Name = 'News';                            Default = $true }
    @{ Id = 'Microsoft.BingWeather';                   Name = 'Weather';                         Default = $true }
    @{ Id = 'Microsoft.BingSearch';                    Name = 'Bing search';                     Default = $true }
    @{ Id = 'Microsoft.BingTranslator';                Name = 'Translator';                      Default = $true }
    @{ Id = 'Clipchamp.Clipchamp';                     Name = 'Clipchamp video editor';          Default = $true }
    @{ Id = 'MSTeams';                                 Name = 'Teams';                           Default = $true }
    @{ Id = 'MicrosoftTeams';                          Name = 'Teams (classic)';                 Default = $true }
    @{ Id = 'Microsoft.OutlookForWindows';             Name = 'Outlook (new)';                   Default = $true }
    @{ Id = 'microsoft.windowscommunicationsapps';     Name = 'Mail and Calendar';               Default = $true }
    @{ Id = 'Microsoft.People';                        Name = 'People';                          Default = $true }
    @{ Id = 'Microsoft.MicrosoftOfficeHub';            Name = 'Microsoft 365 (Office) hub';      Default = $true }
    @{ Id = 'Microsoft.Office.OneNote';                Name = 'OneNote';                         Default = $true }
    @{ Id = 'Microsoft.MicrosoftSolitaireCollection';  Name = 'Solitaire';                       Default = $true }
    @{ Id = 'Microsoft.GamingApp';                     Name = 'Xbox app';                        Default = $true }
    @{ Id = 'Microsoft.XboxApp';                       Name = 'Xbox Console Companion';          Default = $true }
    @{ Id = 'Microsoft.XboxGamingOverlay';             Name = 'Xbox Game Bar';                   Default = $true }
    @{ Id = 'Microsoft.XboxGameOverlay';               Name = 'Xbox game overlay';               Default = $true }
    @{ Id = 'Microsoft.XboxSpeechToTextOverlay';       Name = 'Xbox speech-to-text';             Default = $true }
    @{ Id = 'Microsoft.XboxIdentityProvider';          Name = 'Xbox sign-in (needed by some PC games)'; Default = $true }
    @{ Id = 'Microsoft.Xbox.TCUI';                     Name = 'Xbox UI components';              Default = $true }
    @{ Id = 'Microsoft.Edge.GameAssist';               Name = 'Edge Game Assist';                Default = $true }
    @{ Id = 'Microsoft.YourPhone';                     Name = 'Phone Link';                      Default = $true }
    @{ Id = 'MicrosoftWindows.CrossDevice';            Name = 'Cross-device experience';         Default = $true }
    @{ Id = 'Microsoft.Windows.DevHome';               Name = 'Dev Home';                        Default = $true }
    @{ Id = 'Microsoft.PowerAutomateDesktop';          Name = 'Power Automate';                  Default = $true }
    @{ Id = 'Microsoft.Todos';                         Name = 'To Do';                           Default = $true }
    @{ Id = 'Microsoft.MicrosoftStickyNotes';          Name = 'Sticky Notes';                    Default = $true }
    @{ Id = 'Microsoft.MicrosoftJournal';              Name = 'Journal';                         Default = $true }
    @{ Id = 'Microsoft.WindowsFeedbackHub';            Name = 'Feedback Hub';                    Default = $true }
    @{ Id = 'Microsoft.GetHelp';                       Name = 'Get Help';                        Default = $true }
    @{ Id = 'Microsoft.Getstarted';                    Name = 'Tips';                            Default = $true }
    @{ Id = 'Microsoft.StartExperiencesApp';           Name = 'Start menu promotions';           Default = $true }
    @{ Id = 'Microsoft.WindowsMaps';                   Name = 'Maps';                            Default = $true }
    @{ Id = 'Microsoft.WindowsAlarms';                 Name = 'Clock (alarms and timers)';       Default = $true }
    @{ Id = 'Microsoft.WindowsCamera';                 Name = 'Camera';                          Default = $true }
    @{ Id = 'Microsoft.WindowsSoundRecorder';          Name = 'Sound Recorder';                  Default = $true }
    @{ Id = 'Microsoft.ZuneMusic';                     Name = 'Media Player';                    Default = $true }
    @{ Id = 'Microsoft.ZuneVideo';                     Name = 'Movies & TV';                     Default = $true }
    @{ Id = 'MicrosoftCorporationII.MicrosoftFamily';  Name = 'Family Safety';                   Default = $true }
    @{ Id = 'MicrosoftCorporationII.QuickAssist';      Name = 'Quick Assist';                    Default = $true }
    @{ Id = 'Microsoft.549981C3F5F10';                 Name = 'Cortana';                         Default = $true }
    @{ Id = 'Microsoft.MixedReality.Portal';           Name = 'Mixed Reality Portal';            Default = $true }
    @{ Id = 'Microsoft.Wallet';                        Name = 'Wallet';                          Default = $true }
    @{ Id = 'Microsoft.SkypeApp';                      Name = 'Skype';                           Default = $true }
    @{ Id = 'Microsoft.WindowsStore';                  Name = 'Microsoft Store (no Store apps afterwards)'; Default = $false }
    @{ Id = 'Microsoft.StorePurchaseApp';              Name = 'Store purchases (remove with the Store)'; Default = $false }
    @{ Id = 'Microsoft.WindowsCalculator';             Name = 'Calculator';                      Default = $false }
    @{ Id = 'Microsoft.WindowsNotepad';                Name = 'Notepad';                         Default = $false }
    @{ Id = 'Microsoft.Windows.Photos';                Name = 'Photos';                          Default = $false }
    @{ Id = 'Microsoft.ScreenSketch';                  Name = 'Snipping Tool';                   Default = $false }
    @{ Id = 'Microsoft.Paint';                         Name = 'Paint';                           Default = $false }
    @{ Id = 'Microsoft.WindowsTerminal';               Name = 'Windows Terminal';                Default = $false }
    @{ Id = 'Microsoft.DesktopAppInstaller';           Name = 'App Installer / winget';          Default = $false }
  )

  # Optional components. Kind Capability matches by name prefix; Feature by exact name.
  Components = @(
    @{ Id = 'Browser.InternetExplorer';           Kind = 'Capability'; Name = 'Internet Explorer mode';           Default = $true }
    @{ Id = 'Microsoft.Windows.WordPad';          Kind = 'Capability'; Name = 'WordPad';                          Default = $true }
    @{ Id = 'Media.WindowsMediaPlayer';           Kind = 'Capability'; Name = 'Windows Media Player (legacy)';    Default = $true }
    @{ Id = 'MathRecognizer';                     Kind = 'Capability'; Name = 'Math Input Panel';                 Default = $true }
    @{ Id = 'App.StepsRecorder';                  Kind = 'Capability'; Name = 'Steps Recorder';                   Default = $true }
    @{ Id = 'App.Support.QuickAssist';            Kind = 'Capability'; Name = 'Quick Assist (legacy)';            Default = $true }
    @{ Id = 'Hello.Face';                         Kind = 'Capability'; Name = 'Windows Hello face sign-in';       Default = $true }
    @{ Id = 'Language.Handwriting';               Kind = 'Capability'; Name = 'Handwriting recognition';          Default = $true }
    @{ Id = 'Language.Speech';                    Kind = 'Capability'; Name = 'Speech recognition';               Default = $true }
    @{ Id = 'Language.TextToSpeech';              Kind = 'Capability'; Name = 'Text-to-speech voices (Narrator needs them)'; Default = $true }
    @{ Id = 'Microsoft.Windows.PowerShell.ISE';   Kind = 'Capability'; Name = 'PowerShell ISE';                   Default = $true }
    @{ Id = 'Print.Fax.Scan';                     Kind = 'Capability'; Name = 'Windows Fax and Scan';             Default = $true }
    @{ Id = 'Microsoft.Wallpapers.Extended';      Kind = 'Capability'; Name = 'Extra wallpapers';                 Default = $true }
    @{ Id = 'OneCoreUAP.OneSync';                 Kind = 'Capability'; Name = 'Mail/contacts sync engine';        Default = $true }
    @{ Id = 'DirectX.Configuration.Database';     Kind = 'Capability'; Name = 'DirectX game compatibility database'; Default = $true }
    @{ Id = 'Recall';                             Kind = 'Feature';    Name = 'Recall';                           Default = $true }
    @{ Id = 'WorkFolders-Client';                 Kind = 'Feature';    Name = 'Work Folders';                     Default = $true }
    @{ Id = 'Printing-XPSServices-Features';      Kind = 'Feature';    Name = 'XPS printing';                     Default = $true }
    @{ Id = 'MicrosoftWindowsPowerShellV2Root';   Kind = 'Feature';    Name = 'PowerShell 2.0 (old, insecure)';   Default = $true }
    @{ Id = 'OneDriveSetup';                      Kind = 'File';       Name = 'OneDrive (installer)';             Default = $true }
    @{ Id = 'Edge';                               Kind = 'Edge';       Name = 'Microsoft Edge browser'; Default = $true }
    @{ Id = 'EdgeWebView';                        Kind = 'Edge';       Name = 'Edge WebView2 (not recommended)'; Default = $false }
    @{ Id = 'WinRE';                              Kind = 'File';       Name = 'Recovery tools, Reset this PC (0.6 GB)'; Default = $false }
  )

  # On/off settings. Group decides where the GUI shows them.
  Tweaks = @(
    @{ Id = 'NoAds';            Group = 'Privacy';     Default = $true;  Name = 'No ads, tips or suggestions';       Info = 'Start, Settings, lock screen and File Explorer stop showing promotions, and apps stop installing themselves.' }
    @{ Id = 'NoTelemetry';      Group = 'Privacy';     Default = $true;  Name = 'Minimal telemetry';                 Info = 'Diagnostic data, error reporting and their background tasks off.' }
    @{ Id = 'NoCopilot';        Group = 'Privacy';     Default = $true;  Name = 'Turn off Copilot and Recall';       Info = 'Blocks them by policy, even if an update brings them back.' }
    @{ Id = 'NoWidgets';        Group = 'Privacy';     Default = $true;  Name = 'Turn off Widgets and news feed';    Info = '' }
    @{ Id = 'NoWebSearch';      Group = 'Privacy';     Default = $true;  Name = 'No web results in Start search';    Info = 'Start searches only your PC.' }
    @{ Id = 'NoActivity';       Group = 'Privacy';     Default = $true;  Name = 'No activity history or typing data collection'; Info = '' }
    @{ Id = 'CleanTaskbar';     Group = 'Desktop';     Default = $true;  Name = 'Tidy taskbar';                      Info = 'Hides the search box, Task View, Widgets, Chat and Copilot buttons.' }
    @{ Id = 'ShowExtensions';   Group = 'Desktop';     Default = $true;  Name = 'Show file extensions';              Info = 'Shows .exe, .pdf and so on, which also helps spot fake files.' }
    @{ Id = 'ExplorerThisPC';   Group = 'Desktop';     Default = $true;  Name = 'File Explorer opens to This PC';    Info = '' }
    @{ Id = 'LightEffects';     Group = 'Performance'; Default = $true;  Name = 'Lighter visual effects';            Info = 'Fewer animations and shadows. Rounded corners, Mica and the Windows 11 look stay.' }
    @{ Id = 'NoBackgroundApps'; Group = 'Performance'; Default = $true;  Name = 'Stop Store apps running in the background'; Info = 'Apps still work when open; some stop showing live notifications.' }
    @{ Id = 'NoGameDVR';        Group = 'Performance'; Default = $true;  Name = 'Turn off Game DVR recording';       Info = '' }
    @{ Id = 'TrimServices';     Group = 'Performance'; Default = $true;  Name = 'Turn off unneeded services';        Info = 'Xbox, maps, fax, phone, SysMain and diagnostics services.' }
    @{ Id = 'MemoryTweaks';     Group = 'Performance'; Default = $true;  Name = 'Low-memory tuning';                 Info = 'Runs Windows services together, limits the file cache and stops background logging. Saves the most memory. QuantOS Settings switches it back.' }
    @{ Id = 'NoReservedStorage';Group = 'Performance'; Default = $true;  Name = 'Free reserved storage (~7 GB)';     Info = 'Windows keeps this space for updates; big updates may then need you to free space.' }
    @{ Id = 'DesktopPowerPlan'; Group = 'Performance'; Default = $true;  Name = 'High performance power on desktops'; Info = 'Only on PCs without a battery. Laptops keep their power plan and hibernation.' }
    @{ Id = 'CleanupImage';     Group = 'Image';       Default = $true;  Name = 'Shrink the image (slower build)';   Info = 'Removes superseded components: a smaller install, but adds 10-30 minutes to the build.' }
    @{ Id = 'CompactOS';        Group = 'Image';       Default = $true;  Name = 'Compress Windows (Compact OS)';     Info = "Windows' own compression for small disks: saves 2-4 GB. Done at first sign-in, which then takes a few minutes longer." }
    @{ Id = 'NoHibernation';    Group = 'Image';       Default = $false; Name = 'No hibernation, laptops too';      Info = 'Frees a file about 40% the size of RAM. Laptops lose hibernate and Fast Startup. Desktops already skip it with the high-performance setting.' }
  )
}
