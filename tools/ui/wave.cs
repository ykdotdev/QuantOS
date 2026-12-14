// wave.cs - the drawing used by theme.ps1. build.ps1 compiles it into the ISO as wave.dll; elsewhere
// theme.ps1 compiles it when the window opens.
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
using System.Windows; using System.Windows.Media; using System.Windows.Threading;
namespace QuantOSUi {
  public static class Dwm {
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h, int a, ref int v, int n);
    // title bar in the window's own colour (Windows 11), dark caption buttons (Windows 10 2004+)
    public static void Style(IntPtr h, bool dark, int colorref) {
      int d = dark ? 1 : 0; DwmSetWindowAttribute(h, 20, ref d, 4); DwmSetWindowAttribute(h, 35, ref colorref, 4);
    }
  }
  // Smooth 3D noise drawn as rows of characters. Cheap on purpose: a few thousand cells, at most 15
  // frames a second, still when the window is in the background or Windows animations are off, and for
  // good once it turns out to cost real processor time. That is measured, because Windows reports full
  // graphics support even when the processor does all the drawing (no graphics driver, some VMs).
  public class WaveField : FrameworkElement {
    const string Ramp = " .\u00B7:-~=+*";
    const double Cell = 14, RowH = 18.2, Scale = 0.06;
    readonly ushort[] glyphs = new ushort[Ramp.Length];
    readonly int[] perm = new int[512];
    bool still = (RenderCapability.Tier >> 16) == 0 || !SystemParameters.ClientAreaAnimation;
    readonly DispatcherTimer timer = new DispatcherTimer(DispatcherPriority.Background);
    const double MaxCpu = 0.2; // of one core
    int frames; TimeSpan cpu0; DateTime wall0;
    GlyphTypeface face; Brush ink; double t = 21.7, boost; DateTime last = DateTime.UtcNow; Window owner;
    public double Density = 0.5, BoostTarget = 0;
    /// Elements with text: the wave fades out around them, so it never lowers their contrast.
    public readonly List<FrameworkElement> Quiet = new List<FrameworkElement>();
    public void Refresh() { Dispatcher.BeginInvoke(DispatcherPriority.Loaded, new Action(InvalidateVisual)); }

    public WaveField(FontFamily font, Brush brush) {
      ink = brush; IsHitTestVisible = false; ClipToBounds = true;
      if (!new Typeface(font, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal).TryGetGlyphTypeface(out face))
        new Typeface("Consolas").TryGetGlyphTypeface(out face);
      for (int i = 0; i < Ramp.Length; i++) { ushort g; if (face != null && face.CharacterToGlyphMap.TryGetValue(Ramp[i], out g)) glyphs[i] = g; }
      var r = new Random(11); var p = new int[256];
      for (int i = 0; i < 256; i++) p[i] = i;
      for (int i = 255; i > 0; i--) { int j = r.Next(i + 1), x = p[i]; p[i] = p[j]; p[j] = x; }
      for (int i = 0; i < 512; i++) perm[i] = p[i & 255];
      timer.Interval = TimeSpan.FromMilliseconds((RenderCapability.Tier >> 16) >= 2 ? 66 : 160);
      timer.Tick += delegate { Step(); };
      Loaded += delegate {
        owner = Window.GetWindow(this);
        if (owner != null) { owner.Activated += Update; owner.Deactivated += Update; owner.StateChanged += Update; }
        Update(null, null);
      };
      Unloaded += delegate { timer.Stop(); };
      IsVisibleChanged += delegate { Update(null, null); };
    }
    void Update(object s, EventArgs e) {
      bool run = IsVisible && owner != null && owner.WindowState != WindowState.Minimized && (owner.IsActive || BoostTarget > 0) && !still;
      if (run && !timer.IsEnabled) { last = DateTime.UtcNow; frames = 0; timer.Start(); } else if (!run) timer.Stop();
    }
    public void SetBoost(double v) { BoostTarget = Math.Max(0, Math.Min(1, v)); if (still) { if (boost != BoostTarget) { boost = BoostTarget; InvalidateVisual(); } } else Update(null, null); }
    static TimeSpan Cpu() { using (var p = System.Diagnostics.Process.GetCurrentProcess()) return p.TotalProcessorTime; }
    void Step() {
      // the first second is the window opening; after that, check every 15 frames
      if (++frames % 15 == 0) {
        var c = Cpu(); var now = DateTime.UtcNow;
        if (frames > 15 && (c - cpu0).TotalSeconds > MaxCpu * (now - wall0).TotalSeconds) { still = true; timer.Stop(); return; }
        cpu0 = c; wall0 = now;
      }
      double dt = Math.Min(0.2, (DateTime.UtcNow - last).TotalSeconds); last = DateTime.UtcNow;
      boost += (BoostTarget - boost) * Math.Min(1, dt * 2.5); t += dt * (1 + boost * 0.9); InvalidateVisual();
    }
    static double Fade(double x) { return x * x * (3 - 2 * x); }
    static double Smooth(double a, double b, double x) { x = Math.Max(0, Math.Min(1, (x - a) / (b - a))); return Fade(x); }
    double Noise(double x, double y, double z) {
      int xi = (int)Math.Floor(x), yi = (int)Math.Floor(y), zi = (int)Math.Floor(z);
      double u = Fade(x - xi), v = Fade(y - yi), w = Fade(z - zi); xi &= 255; yi &= 255; zi &= 255;
      int a = perm[xi] + yi, b = perm[xi + 1] + yi;
      double n0 = Mix(Mix(V(a, zi), V(b, zi), u), Mix(V(a + 1, zi), V(b + 1, zi), u), v);
      double n1 = Mix(Mix(V(a, zi + 1), V(b, zi + 1), u), Mix(V(a + 1, zi + 1), V(b + 1, zi + 1), u), v);
      return Mix(n0, n1, w);
    }
    double V(int a, int z) { return perm[(perm[a & 511] + z) & 511] / 255.0; }
    static double Mix(double a, double b, double f) { return a + (b - a) * f; }
    protected override void OnRender(DrawingContext dc) {
      double w = ActualWidth, h = ActualHeight; if (face == null || w < 1 || h < 1) return;
      int cols = (int)(w / Cell) + 1, rows = (int)(h / RowH) + 1; double zt = t * 0.06, dens = Density + boost * 0.45;
      double ppd = VisualTreeHelper.GetDpi(this).PixelsPerDip;
      var calm = new List<Rect>();
      foreach (var q in Quiet) if (q.IsVisible && q.ActualWidth > 0) calm.Add(q.TransformToVisual(this).TransformBounds(new Rect(0, 0, q.ActualWidth, q.ActualHeight)));
      for (int j = 0; j < rows; j++) {
        var g = new List<ushort>(cols); var adv = new List<double>(cols); bool any = false;
        for (int i = 0; i < cols; i++) {
          double nx = i * Scale, ny = j * Scale * 1.3;
          double q = Noise(nx, ny, zt), r = Noise(nx + 5.2, ny + 1.3, zt + 3.1);
          double v = Noise(nx * 1.6 + q * 2.2, ny * 1.6 + r * 2.2, zt * 1.4);
          v = Smooth(0.2, 0.74, v) * (0.5 + dens * 0.9);
          double px = i * Cell + 5, py = j * RowH + 9;
          foreach (var c in calm) {
            double dx = Math.Max(0, Math.Max(c.Left - px, px - c.Right)), dy = Math.Max(0, Math.Max(c.Top - py, py - c.Bottom));
            v *= Smooth(14, 80, Math.Sqrt(dx * dx + dy * dy));
          }
          int k = Math.Min(Ramp.Length - 1, (int)(v * Ramp.Length)); if (k > 0) any = true;
          g.Add(glyphs[Math.Max(0, k)]); adv.Add(Cell);
        }
        if (any) dc.DrawGlyphRun(ink, new GlyphRun(face, 0, false, Cell * 0.92, (float)ppd, g, new Point(0, j * RowH + 13), adv, null, null, null, null, null, null));
      }
    }
  }
}

namespace QuantOSUi
{
    using System;
    using System.Runtime.InteropServices;

    /// What the QuantOS Panel asks Windows for several times a minute, without a WMI query each time.
    public static class Sys
    {
        [StructLayout(LayoutKind.Sequential)]
        struct Perf
        {
            public uint cb;
            public UIntPtr CommitTotal, CommitLimit, CommitPeak, PhysicalTotal, PhysicalAvailable, SystemCache, KernelTotal, KernelPaged, KernelNonpaged, PageSize;
            public uint Handles, Processes, Threads;
        }
        [DllImport("kernel32", EntryPoint = "K32GetPerformanceInfo")] static extern bool GetPerf(ref Perf p, uint cb);
        [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern uint GetCompressedFileSizeW(string file, out uint high);
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern bool SendNotifyMessageW(IntPtr w, uint msg, IntPtr wp, string lp);
        [DllImport("shell32")] static extern void SHChangeNotify(int what, uint flags, IntPtr a, IntPtr b);

        [DllImport("shell32", CharSet = CharSet.Unicode)] static extern int SetCurrentProcessExplicitAppUserModelID(string id);
        public static void OwnTaskbarButton(string id) { SetCurrentProcessExplicitAppUserModelID(id); }

        [DllImport("powrprof")] static extern bool GetPwrCapabilities(byte[] caps);
        /// Whether this PC can hibernate, and whether its hibernation file is there.
        public static bool[] Hibernation() { var c = new byte[256]; GetPwrCapabilities(c); return new[] { c[6] != 0, c[8] != 0 }; }

        /// Memory in use, memory installed (bytes), number of processes.
        public static double[] Memory()
        {
            var p = new Perf();
            p.cb = (uint)Marshal.SizeOf(typeof(Perf));
            GetPerf(ref p, p.cb);
            double page = p.PageSize.ToUInt64();
            return new[] { (p.PhysicalTotal.ToUInt64() - p.PhysicalAvailable.ToUInt64()) * page, p.PhysicalTotal.ToUInt64() * page, (double)p.Processes };
        }
        public static double SizeOnDisk(string file)
        {
            uint high;
            uint low = GetCompressedFileSizeW(file, out high);
            return ((ulong)high << 32) + low;
        }
        /// Open windows and the taskbar read their settings again.
        public static void SettingsChanged()
        {
            foreach (var what in new[] { "Policy", "TraySettings", "ShellState" }) SendNotifyMessageW(new IntPtr(0xffff), 0x1A, IntPtr.Zero, what);
            SHChangeNotify(0x08000000, 0, IntPtr.Zero, IntPtr.Zero);
        }
    }
}
