<h1 align="center">QuantOS (beta)</h1>

<p align="center"><b>Windows 11, minus the bloat.</b></p>

<p align="center">
  <a href="https://github.com/ykdotdev/QuantOS/releases/latest/download/QuantOS-Beta.exe"><img src="https://img.shields.io/badge/Download-QuantOS--Beta.exe-0A0A0A?style=for-the-badge" alt="Download QuantOS-Beta.exe" height="40"></a>
</p>

<p align="center">
  <a href="https://github.com/ykdotdev/QuantOS/releases/latest"><img src="https://img.shields.io/github/v/release/ykdotdev/QuantOS?style=flat-square&label=latest%20release&color=0A0A0A" alt="Latest release"></a>
  <a href="https://github.com/ykdotdev/QuantOS/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/ykdotdev/QuantOS/release.yml?branch=main&style=flat-square&label=build" alt="Build status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-555?style=flat-square" alt="MIT licence"></a>
</p>

<p align="center">
  <a href="https://github.com/ykdotdev/QuantOS/releases/latest">Release notes and checksums</a> ·
  <a href="#slim-the-windows-you-already-have">Slim this PC</a> ·
  <a href="#build-a-slim-iso">Make a slim ISO</a> ·
  <a href="#results">Results</a>
</p>

> [!WARNING]
> **This is a beta. Please don't install it on your main PC.** QuantOS is an ongoing project and can still break things. Try it in a virtual machine or on a spare PC, and back up your files first.

About **40% less RAM** at idle. Around **half the processes**. Copies thousands of small files **about 20× faster** than File Explorer on our test laptop, with the optional file manager. Still looks and works like Windows 11.

*Measured on our own test machines, with Defender off and Edge removed for the RAM and process numbers. [See the full results](#results).*

<a href="docs/copy-test-full.gif"><img src="docs/copy-test.gif" alt="Side-by-side recording of pasting the same 10,000 small files on one laptop. The QuantOS file manager finishes in 2.2 seconds, File Explorer in 49.2 seconds."></a>

*Pasting 10,000 small files on the same laptop. The middle of File Explorer's copy plays at 8× speed, and the timers show real seconds. [Watch it all in real time](docs/copy-test-full.gif).*

One download, **`QuantOS-Beta.exe`**, does both:

| | For | What you get |
|---|---|---|
| **[Slim this PC](#slim-the-windows-you-already-have)** | The Windows 11 you already have | Pick what goes, then switch any setting on or off in the **QuantOS Panel**. Every setting can be undone. No reinstall. |
| **[Make a slim ISO](#build-a-slim-iso)** | A clean install | Your own slim Windows 11 ISO, made from Microsoft's. It goes further. The numbers above are from this one. |

The builder is a script that takes the **official Windows 11 ISO you download from Microsoft** and builds a slimmer version of it. It removes the preinstalled apps, Microsoft Edge, ads, Copilot and Recall, and the background services most people never use. It keeps the normal Windows 11 look: Start, the taskbar, Settings, the Store and WebView2 all still work.

**The builder removes Edge by default, so a new install has no web browser until you add one.** Get one from the Microsoft Store, or run `winget install Mozilla.Firefox` in Terminal. To keep Edge, untick it under **Components** when you build.

> **This project does not distribute Windows.** There is no ISO to download here. You bring your own official ISO, and you need a valid licence for the edition you install. QuantOS is not affiliated with or endorsed by Microsoft. Windows is a trademark of Microsoft Corporation.

## Results

**Against stock Windows 11 Pro**, idle after sign-in, in a VirtualBox VM with 4 GB of RAM:

| | Stock Windows 11 | QuantOS |
|---|---|---|
| RAM in use | 2.1 GB | **1.25 GB** |
| Processes | 132 | **69** |
| Running services | 84 | **60** |

The QuantOS build had Defender turned off, search indexing off and updates set to manual. Those are options, not the defaults, so the default build will use more than this. Edge was removed, as it is by default. Stock Windows was measured once, QuantOS twice (averaged).

**Copying folders with many small files**, QuantOS file manager against Windows' own copying on the same PC:

| | Windows | QuantOS file manager | |
|---|---|---|---|
| 10,000 files of 4 KB, pasted with Ctrl+V in each window, laptop with an SSD | 41.9 s | **2.0 s** | about 20× faster |
| 3,000 files of 32 KB, laptop with an SSD | 5.4 s | **0.3 s** | 18× faster |
| 10,000 files of 4 KB, laptop with an SSD | 17.9 s | **1.0 s** | 18× faster |
| 3,000 files of 32 KB, virtual machine | 10.7 s | **1.7 s** | 6× faster |
| 10,000 files of 4 KB, virtual machine | 35.4 s | **5.6 s** | 6× faster |

The first row is File Explorer against the QuantOS file manager, timed from the paste to the last file, one run each. Three more runs each while recording the screen gave 49–51 s against 2.0–2.4 s. The other rows time only the copying itself, without the windows, so don't compare them with the first.

This is for many small files. One big file isn't faster. The file manager is off by default: turn it on in the builder.

These are small samples from one laptop and its virtual machines, so your results will differ. Please share yours in an issue.

## Slim the Windows you already have

![The QuantOS Panel: live memory, process and service counts, with pages for privacy, performance, desktop, updates and apps](docs/panel.png)

1. Download **`QuantOS-Beta.exe`** from [Releases](../../releases) and check its SHA-256 against `QuantOS-Beta.exe.sha256`. It isn't signed yet, so Windows SmartScreen may warn you before it opens.
2. Open it. Nothing has changed yet. Choose **Try the file manager** to open it once without installing anything, or **Slim this PC** to see the full list of changes.
3. Tick or untick what you like, then click **Slim this PC**. It makes a Windows restore point first.
4. Restart. **QuantOS Panel (beta)** is now in Start.

**The QuantOS Panel** shows memory, processes and services live, and has a switch for every setting. Changes apply as soon as you click; a few finish when you sign out or restart, and it tells you which. You can also remove more built-in apps there, or get removed ones back from the Microsoft Store.

**Undo everything** is in the Panel and in Settings > Apps. Before QuantOS changes a setting it writes down the value that was there, and undo puts exactly that back. If you changed the setting yourself afterwards, yours stays. Apps you removed have to be reinstalled from the Store, and the data they kept on the PC is gone.

**What it saves:** with the suggested choices, a stock Windows 11 Pro virtual machine with 4 GB of RAM went from **1.98 GB to 1.65 GB of memory in use (about 17% less)** and from **124 to 79 processes**, about 10 minutes after starting. Defender was on and Edge stayed. This is one virtual machine, so your PC will differ. The ISO saves more.

It is gentler than the ISO, because it runs on a PC somebody already uses:
- Your files, your other apps, Edge, OneDrive, printing, sharing, Xbox services, Windows Update and Defender are left alone unless you switch something yourself.
- **Defender:** the Panel can turn off its real-time protection, for test PCs only. Turn off Tamper Protection in Windows Security first; QuantOS doesn't try to get around it. Defender's program keeps running, so this saves almost no memory (1.65 GB before, 1.63 GB after in our virtual machine). Only the ISO can leave Defender off completely.
- Apps you have opened before are not ticked for removal.
- How your desktop looks stays the same unless you switch something on.
- It won't run on PCs managed by a work or school, or on Windows 10.

## Build a slim ISO

**You need:**
- A Windows 10 or 11 PC to build on, with an administrator account and about 20 GB of free disk space.
- The official Windows 11 ISO (x64) from https://www.microsoft.com/software-download/windows11.
- Microsoft's free ISO writer, `oscdimg`. Install the [Windows ADK](https://learn.microsoft.com/windows-hardware/get-started/adk-install) and tick only **Deployment Tools**.

**Steps:**
1. Download **`QuantOS-Beta.exe`** from [Releases](../../releases) and check its SHA-256 against `QuantOS-Beta.exe.sha256`.
2. Open it, choose **Make a slim ISO** and approve the admin prompt. **QuantOS Builder** opens. It changes nothing on the PC you build on.
3. On **Windows image**, choose your ISO and the edition your PC is licensed for (most laptops come with Home).
4. Go through the pages and tick what you want removed or changed: **Apps**, **Components**, **Privacy**, **Performance and desktop**, **Security and updates**, **Setup and extras**. Everything starts at the recommended choice, so you can also go straight to **Build**.
5. Click **Build ISO**. It takes 20–40 minutes, with progress shown in the window. The slim ISO is saved next to the original as `<name>-slim.iso` unless you choose another place.
6. Write it to a USB stick with [Rufus](https://rufus.ie) ("Standard Windows installation"; leave Rufus's own customisation options off), boot from it and install.

Setup still asks which disk to install to: nothing is wiped without you choosing it. It creates a local account (default name `User`) with no password. No Microsoft account is needed. At the first sign-in a welcome screen shows the last setup steps, which take a minute or two, and then asks you to set a password. You can skip that and run `set-password.ps1` later, but until then anyone can open the PC.

**Save settings...** on the Build page writes your choices to a file. Share it, or load it next time with **Load settings...**. The builder also reopens with your last choices.

Open the exe (or `Build.cmd`) from File Explorer, not from a terminal inside another app. Some apps run their terminals in a sandbox where Windows' image tool (DISM) can't open the image.

### Command line

Download `QuantOS.zip` instead: it has the builder as plain scripts (`Build.cmd` opens the same window). Everything the window does is also available from an admin PowerShell:

```powershell
.\build.ps1 -Iso D:\Win11.iso -Edition "Windows 11 Home"
.\build.ps1 -Config quantos-settings.json
.\build.ps1 -Config quantos-settings.json -ValidateOnly   # show what would be done, change nothing
.\build.ps1 -Iso D:\Win11.iso -Edition "Windows 11 Pro" -UserName Sam -Search NoIndexer -FileManager
```

`-Config` takes a settings file saved from the window. Options given on the command line override it. Every app, component and setting the window offers is listed in `catalog.psd1`.

| Option | Default | What it does |
|---|---|---|
| `-Defender Off` | Keep | Turns Windows Defender off. **This leaves the PC with no antivirus.** The firewall and the Windows Security app keep working. QuantOS Settings can switch Defender back on. |
| `-Updates Manual` | Auto | Windows only updates when you click "Check for updates". Security fixes stop arriving unless you do. |
| `-Search NoIndexer` | Full | No background file indexing. Start still finds apps; searching file contents is slower. |
| `-Search Off` | Full | Removes search from Start and the taskbar. |
| `-FileManager` | off | Installs the QuantOS file manager (beta, see below). |
| `-RemoveStore` | off | Removes the Microsoft Store. |
| `-UserName` | `User` | Name of the account setup creates. |
| `-NoHardwareBypass` | off | Keeps Windows 11's TPM 2.0, Secure Boot, CPU and RAM checks. By default they are skipped so the ISO installs on older PCs. |

## What changes

**Removed:** Microsoft Edge, Copilot, Recall, Widgets, Clipchamp, News, Weather, Solitaire, Xbox apps, Teams, new Outlook, Mail and Calendar, People, Phone Link, Dev Home, Feedback Hub, Get Help, Tips, Maps, Alarms, Camera, Sound Recorder, To Do, Sticky Notes, Power Automate, Family, Quick Assist, OneDrive setup, Internet Explorer mode, WordPad, Windows Media Player (legacy), Windows Hello face sign-in, and the handwriting, speech and text-to-speech packs (Narrator needs the last one). You can keep any of these by unticking it in the builder.

**Kept:** Start, taskbar, Settings, Microsoft Store, WebView2, Windows Terminal, Notepad, Calculator, Photos, Snipping Tool, winget, Windows Update and Windows Security (unless you choose otherwise).

**Turned off:**
- Ads, suggestions and "tips" in Start, Settings and the lock screen.
- Web results in Start search.
- Telemetry, error reporting and their scheduled tasks.
- Background apps and Game DVR.
- About 25 background services: Xbox, maps, Connected Devices, contacts and mail sync, the compatibility assistant, diagnostics, SysMain, Windows AI fabric and others.
- Diagnostic event loggers, stopped 30 seconds after each boot.
- Reserved storage (frees about 7 GB).

**Changed:**
- Svchost processes are grouped as on low-RAM PCs (about 40 fewer processes).
- The system file cache is capped at 64 MB (files still stay cached in standby memory).
- If you keep Edge, it doesn't run in the background.
- Printing and file sharing start only when needed.
- Desktops (not laptops) get the High performance power plan and no hibernation.

### Trade-offs

- **Printing:** the print spooler starts on demand. If a printer doesn't show up, run `Start-Service Spooler` as administrator, or set the Print Spooler service to Automatic.
- **Sharing:** sharing folders from this PC to others on your network is off until you turn it back on.
- **Gone:** Phone Link and "resume from phone", and the data-usage page in Settings.
- **Not available:** Copilot and Recall.
- **Big feature updates:** Windows may turn some services back on. Use **Low-memory tuning → QuantOS** in QuantOS Settings again afterwards.
- **Defender notice:** with `-Defender Off`, Windows Security reports that virus protection is off. The firewall stays on.

## Changing things back

This is for PCs installed from a QuantOS ISO. If you used `QuantOS-Beta.exe`, use the QuantOS Panel instead.

Open **QuantOS Settings** from Start. It lists each change QuantOS made, shows whether it's on, and switches it between **Windows default** and **QuantOS** with one click: Defender, the Windows Security app, automatic updates, the policies that make Settings say "managed by your organization", problem reports, telemetry, trimmed services, low-memory tuning and search indexing. Some changes finish after a restart; it tells you when, and asks before restarting.

The same folder, `C:\Program Files\QuantOS\Tools`, also has:

| Tool | What it does |
|---|---|
| `quantos-settings.ps1` | QuantOS Settings itself. `-List` prints the current states. |
| `set-password.ps1` | Set a password for your account, if you skipped it at the first sign-in. |
| `slim-mem-undo.ps1` | Run as administrator. Puts back the services, scheduled tasks and memory settings, then restart. |
| `updates-auto.cmd` / `updates-manual.cmd` | Switch Windows Update between automatic and manual. |
| `files-on.cmd` / `files-off.cmd` | Turn the QuantOS file manager on or off for your account. |

Removed apps can be reinstalled from the Microsoft Store.

## The QuantOS file manager (beta)

The file manager is an optional replacement for File Explorer windows, written in Rust. File Explorer still runs the taskbar, Start and desktop; only folder windows change. Folders, drives and Win+E open in it.

- **Copying folders with many files:** 100 or more files on local drives are copied by a built-in engine, several at a time on SSDs. Copying 3,000 small files took 0.3 s instead of 5.4 s on a laptop with an SSD, and 1.7 s instead of 10.7 s in a 2-core virtual machine. One big file isn't faster. These copies can't be undone with Undo; delete the copy instead.
- **Everything else:** moving, deleting, small copies, name conflicts, USB and network drives, cloud files, the right-click menu and Properties are handled by Windows itself, so you get the normal dialogs and your installed menu extensions.
- **Tested:** keyboard shortcuts, drag and drop, 50,000-file folders, odd file names, long paths, bad and network paths, and crash recovery. A stress test in a virtual machine (90 windows, then about 40,000 random key presses, clicks and right-clicks while files changed underneath) ran without a crash or a hang. It follows the Windows light/dark setting, contrast themes and text size. Screen readers are not supported yet: use File Explorer if you need one.
- **Not tested yet:** real network shares, OneDrive, multiple monitors and many third-party menu extensions.
- **Pinning it:** open a folder, right-click its taskbar button and choose **Pin to taskbar**. Then unpin the old File Explorer button.
- **Turning it off:** run `files-off.cmd` and everything goes back to File Explorer.

The source in `filemanager/` also contains an experimental replacement for the whole taskbar and Start menu (`quantos.exe` with no arguments). The builder doesn't use it: Settings and other built-in apps need File Explorer as the shell.

Build it yourself:

```powershell
cd filemanager
cargo build --release
```

## FAQ

**Will I still get updates?** Yes, by default. Windows Update is untouched unless you choose `-Updates Manual`.

**Does it work on PCs that don't meet Windows 11's requirements?** Setup is allowed to install without TPM 2.0, Secure Boot or a supported CPU. Microsoft doesn't support that configuration and may not offer feature updates on such PCs.

**Is my data sent anywhere?** No. The app and the builder both work offline and download nothing.

**Can I use it on my main PC?** Please don't yet. It's a beta: use a virtual machine or a spare PC.

## Licence

MIT, see [LICENSE](LICENSE). The Geist fonts in `tools/ui/fonts` are by Vercel and basement.studio, under the [SIL Open Font License](tools/ui/fonts/OFL.txt). Provided as is, with no warranty: back up your data before installing any operating system.
