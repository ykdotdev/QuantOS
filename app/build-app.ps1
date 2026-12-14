# build-app.ps1 - builds dist\QuantOS-Beta.exe: the window, the engine, the fonts and the file manager in one
# file. Needs Rust. Build the file manager first (cd filemanager; cargo build --release), or pass -FileManager.
param([string]$FileManager, [string]$Out)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = Split-Path $here
if (-not $Out) { $Out = Join-Path $repo 'dist\QuantOS-Beta.exe' }
if (-not $FileManager) { $FileManager = @("$repo\filemanager\target\release\quantos.exe", "$repo\quantos.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1 }
if (-not $FileManager) { throw 'quantos.exe not found: build the file manager first.' }
$version = [regex]::Match([IO.File]::ReadAllText("$here\quantos-app.ps1"), "\`$Version = '([^']+)'").Groups[1].Value
$work = Join-Path $here 'launcher\target\payload'
New-Item -ItemType Directory -Force $work, (Split-Path $Out) | Out-Null

# the drawing code, compiled so the window opens at once
$dll = Join-Path $work 'wave.dll'
Remove-Item $dll -ErrorAction SilentlyContinue
powershell -NoProfile -Command "Add-Type -TypeDefinition ([IO.File]::ReadAllText('$repo\tools\ui\wave.cs')) -OutputAssembly '$dll' -ReferencedAssemblies PresentationFramework, PresentationCore, WindowsBase, System.Xaml"
if (-not (Test-Path $dll)) { throw 'wave.dll did not compile' }

# one file out of many: name length, name, data length, data
$files = [ordered]@{
  'quantos-app.ps1' = "$here\quantos-app.ps1"; 'engine.ps1' = "$here\engine.ps1"; 'tweaks.ps1' = "$here\tweaks.ps1"
  'tools\quantos.exe' = $FileManager; 'tools\files-on.cmd' = "$repo\tools\files-on.cmd"; 'tools\files-off.cmd' = "$repo\tools\files-off.cmd"
  'tools\ui\theme.ps1' = "$repo\tools\ui\theme.ps1"; 'tools\ui\wave.dll' = $dll
}
Get-ChildItem "$repo\tools\ui\fonts" -File | ForEach-Object { $files["tools\ui\fonts\$($_.Name)"] = $_.FullName }
$files['LICENSE'] = "$repo\LICENSE"
# "builder\..." is only unpacked for the ISO builder, next to the shared files above
foreach ($n in 'QuantOS-Builder.ps1', 'build.ps1', 'catalog.psd1') { $files["builder\$n"] = "$repo\$n" }
foreach ($d in 'image', 'tools') {
  Get-ChildItem "$repo\$d" -File -Recurse | ForEach-Object { $n = $_.FullName.Substring($repo.Length + 1); if (-not $files.Contains($n)) { $files["builder\$n"] = $_.FullName } }
}
$ms = New-Object IO.MemoryStream; $bw = New-Object IO.BinaryWriter $ms
foreach ($n in $files.Keys) {
  $d = [IO.File]::ReadAllBytes($files[$n])
  if ($n -match '\.psd?1$' -and -not ($d[0] -eq 0xEF -and $d[1] -eq 0xBB)) { $d = [byte[]](0xEF, 0xBB, 0xBF) + $d }   # Windows PowerShell reads a script without this mark in the PC's own code page
  foreach ($p in [Text.Encoding]::UTF8.GetBytes($n), $d) { $bw.Write([uint32]$p.Length); $bw.Write([byte[]]$p) }
}
[IO.File]::WriteAllBytes("$work\payload.bin", $ms.ToArray())

$env:QUANTOS_PAYLOAD = "$work\payload.bin"
Push-Location "$here\launcher"
# the first keeps the builder's user name out of the exe, the others put the C runtime inside it
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~", '-C', 'target-feature=+crt-static' -join [char]0x1f
try { cargo build --release --locked; if ($LASTEXITCODE) { throw 'cargo build failed' } } finally { Pop-Location }
Copy-Item "$here\launcher\target\release\quantos-app.exe" $Out -Force
# a clean Windows 11 has no VCRUNTIME140.dll, so an exe that needs it would not start there
foreach ($f in $FileManager, $Out) { if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($f)) -match '(?i)vcruntime\d+\w*\.dll') { throw "$f needs the Visual C++ runtime. Build it with target-feature=+crt-static." } }

# ---------- icon, version and manifest, added afterwards so no resource compiler is needed ----------
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase
if (-not ('QuantOSBuild.Res' -as [type])) {
  Add-Type @'
using System; using System.IO; using System.Text; using System.Runtime.InteropServices;
namespace QuantOSBuild { public static class Res {
  [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr BeginUpdateResourceW(string f, bool clear);
  [DllImport("kernel32", SetLastError = true)] static extern bool UpdateResourceW(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] d, int n);
  [DllImport("kernel32", SetLastError = true)] static extern bool EndUpdateResourceW(IntPtr h, bool discard);
  static byte[] Node(string key, byte[] val, int valLen, bool text, params byte[][] kids) {
    var m = new MemoryStream(); var w = new BinaryWriter(m);
    w.Write((ushort)0); w.Write((ushort)valLen); w.Write((ushort)(text ? 1 : 0)); w.Write(Encoding.Unicode.GetBytes(key + "\0"));
    while (m.Length % 4 != 0) w.Write((byte)0);
    w.Write(val);
    foreach (var k in kids) { while (m.Length % 4 != 0) w.Write((byte)0); w.Write(k); }
    var b = m.ToArray(); b[0] = (byte)b.Length; b[1] = (byte)(b.Length >> 8); return b;
  }
  static byte[] Str(string k, string v) { return Node(k, Encoding.Unicode.GetBytes(v + "\0"), v.Length + 1, true); }
  public static byte[] Version(int a, int b, int c, string text, string[] pairs) {
    var m = new MemoryStream(); var w = new BinaryWriter(m);
    uint hi = (uint)(a << 16 | b), lo = (uint)(c << 16);
    foreach (uint x in new uint[] { 0xFEEF04BD, 0x10000, hi, lo, hi, lo, 0x3F, 2, 0x40004, 1, 0, 0, 0 }) w.Write(x);   // flag 2: pre-release
    var kids = new byte[pairs.Length / 2][]; for (int i = 0; i < kids.Length; i++) kids[i] = Str(pairs[2 * i], pairs[2 * i + 1]);
    return Node("VS_VERSION_INFO", m.ToArray(), 52, false, Node("StringFileInfo", new byte[0], 0, true, Node("040904b0", new byte[0], 0, true, kids)),
      Node("VarFileInfo", new byte[0], 0, true, Node("Translation", new byte[] { 9, 4, 0xB0, 4 }, 4, false)));
  }
  public static void Write(string exe, byte[][] png, int[] size, byte[] version, byte[] manifest) {
    var h = BeginUpdateResourceW(exe, false); if (h == IntPtr.Zero) throw new Exception("resources: " + Marshal.GetLastWin32Error());
    var m = new MemoryStream(); var w = new BinaryWriter(m); w.Write((ushort)0); w.Write((ushort)1); w.Write((ushort)png.Length);
    bool ok = true;
    for (int i = 0; i < png.Length; i++) {
      byte s = (byte)(size[i] >= 256 ? 0 : size[i]); w.Write(s); w.Write(s); w.Write((ushort)0); w.Write((ushort)1); w.Write((ushort)32); w.Write(png[i].Length); w.Write((ushort)(i + 1));
      ok &= UpdateResourceW(h, (IntPtr)3, (IntPtr)(i + 1), 1033, png[i], png[i].Length);
    }
    var g = m.ToArray(); ok &= UpdateResourceW(h, (IntPtr)14, (IntPtr)1, 1033, g, g.Length);
    ok &= UpdateResourceW(h, (IntPtr)16, (IntPtr)1, 1033, version, version.Length); ok &= UpdateResourceW(h, (IntPtr)24, (IntPtr)1, 1033, manifest, manifest.Length);
    if (!EndUpdateResourceW(h, !ok) || !ok) throw new Exception("resources: " + Marshal.GetLastWin32Error());
  }
} }
'@
}
$env:QUANTOS_THEME = 'light'   # the mark as a black tile with a white ring: readable on light and dark taskbars
. "$repo\tools\ui\theme.ps1"
$sizes = 16, 24, 32, 48, 64, 256
$pngs = foreach ($n in $sizes) {
  $v = [Windows.Markup.XamlReader]::Parse((Expand-Ui "<!--mark $n-->").Replace('<Viewbox ', '<Viewbox xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" '))
  $v.Measure((New-Object Windows.Size $n, $n)); $v.Arrange((New-Object Windows.Rect 0, 0, $n, $n)); $v.UpdateLayout()
  $bmp = New-Object Windows.Media.Imaging.RenderTargetBitmap $n, $n, 96, 96, ([Windows.Media.PixelFormats]::Pbgra32); $bmp.Render($v)
  $e = New-Object Windows.Media.Imaging.PngBitmapEncoder; $e.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp)); $s = New-Object IO.MemoryStream; $e.Save($s)
  , $s.ToArray()
}
Remove-Item Env:\QUANTOS_THEME
$vn = [version]($version -replace '-.*$')
$info = [QuantOSBuild.Res]::Version($vn.Major, $vn.Minor, $vn.Build, $version, [string[]]('CompanyName', 'QuantOS project', 'FileDescription', 'QuantOS (beta)', 'FileVersion', $version, 'ProductName', 'QuantOS (beta)', 'ProductVersion', $version, 'OriginalFilename', 'QuantOS-Beta.exe', 'LegalCopyright', 'MIT licence'))
$manifest = [Text.Encoding]::UTF8.GetBytes('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo><compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility><application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness></windowsSettings></application></assembly>')
[QuantOSBuild.Res]::Write($Out, [byte[][]]$pngs, [int[]]$sizes, $info, $manifest)
(Get-FileHash $Out -Algorithm SHA256).Hash | Set-Content "$Out.sha256"
"{0}  {1:N2} MB  {2}" -f $Out, ((Get-Item $Out).Length / 1MB), $version
