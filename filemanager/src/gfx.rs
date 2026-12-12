//! Direct2D / DirectWrite / WIC drawing helpers. Every window owns a Canvas; all
//! coordinates are in DIPs (96 = 100%), the render target does the DPI scaling.
#![allow(static_mut_refs)]

use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Foundation::Numerics::Matrix3x2;

pub const TEXT_FONT: &str = "Segoe UI Variable Text";
pub const DISPLAY_FONT: &str = "Segoe UI Variable Display";
pub const ICON_FONT: &str = "Segoe Fluent Icons";

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
    pub wic: IWICImagingFactory,
    formats: HashMap<(String, u32, u32, bool), IDWriteTextFormat>,
}

static mut GFX: Option<Gfx> = None;

pub fn init() -> Result<()> {
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        GFX = Some(Gfx { d2d, dw, wic, formats: HashMap::new() });
    }
    Ok(())
}

pub fn g() -> &'static mut Gfx {
    unsafe { GFX.as_mut().unwrap() }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// 0xRRGGBB + alpha → D2D colour
pub fn col(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a,
    }
}

pub fn rf(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn format(family: &str, size: f32, weight: u32, wrap: bool) -> Option<IDWriteTextFormat> {
    let key = (family.to_string(), (size * 10.0) as u32, weight, wrap);
    let gx = g();
    if let Some(f) = gx.formats.get(&key) {
        return Some(f.clone());
    }
    unsafe {
        let f = gx
            .dw
            .CreateTextFormat(
                &HSTRING::from(family),
                None,
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
            .ok()?;
        if !wrap {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        } else {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        }
        if let Ok(sign) = gx.dw.CreateEllipsisTrimmingSign(&f) {
            let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            let _ = f.SetTrimming(&t, &sign);
        }
        gx.formats.insert(key, f.clone());
        Some(f)
    }
}

pub fn measure(text: &str, family: &str, size: f32, weight: u32) -> (f32, f32) {
    let Some(f) = format(family, size, weight, false) else { return (0.0, 0.0) };
    let w: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        if let Ok(l) = g().dw.CreateTextLayout(&w, &f, 10000.0, 1000.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if l.GetMetrics(&mut m).is_ok() {
                return (m.widthIncludingTrailingWhitespace, m.height);
            }
        }
    }
    (0.0, 0.0)
}

pub struct Canvas {
    pub hwnd: HWND,
    hwnd_rt: Option<ID2D1HwndRenderTarget>,
    dc_rt: Option<ID2D1DCRenderTarget>,
    rt: Option<ID2D1RenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    bitmaps: HashMap<String, Option<ID2D1Bitmap>>,
    pub scale: f32,
    /// Layered = per-pixel-alpha popup with our own rounded corners, border and shadow
    /// (Windows only rounds windows itself when a GPU is present).
    pub layered: bool,
    pub margin: f32,
    pub radius: f32,
    memdc: HDC,
    dib: HBITMAP,
    dib_size: (i32, i32),
}

impl Canvas {
    pub fn new(hwnd: HWND) -> Canvas {
        Canvas {
            hwnd,
            hwnd_rt: None,
            dc_rt: None,
            rt: None,
            brush: None,
            bitmaps: HashMap::new(),
            scale: crate::dpi_scale(hwnd),
            layered: false,
            margin: 0.0,
            radius: 0.0,
            memdc: HDC::default(),
            dib: HBITMAP::default(),
            dib_size: (0, 0),
        }
    }

    pub fn new_layered(hwnd: HWND, radius: f32) -> Canvas {
        let mut c = Canvas::new(hwnd);
        c.layered = true;
        c.margin = 16.0;
        c.radius = radius;
        c
    }

    fn px_size(&self) -> (i32, i32) {
        unsafe {
            let mut rc = RECT::default();
            if self.layered {
                let _ = GetWindowRect(self.hwnd, &mut rc);
            } else {
                let _ = GetClientRect(self.hwnd, &mut rc);
            }
            ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
        }
    }

    pub fn margin_px(&self) -> i32 {
        (self.margin * crate::dpi_scale(self.hwnd)).round() as i32
    }

    fn props(&self) -> D2D1_RENDER_TARGET_PROPERTIES {
        let dpi = 96.0 * self.scale;
        D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: dpi,
            dpiY: dpi,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        }
    }

    fn free_dib(&mut self) {
        unsafe {
            if !self.memdc.is_invalid() {
                let _ = DeleteDC(self.memdc);
                self.memdc = HDC::default();
            }
            if !self.dib.is_invalid() {
                let _ = DeleteObject(self.dib);
                self.dib = HBITMAP::default();
            }
        }
        self.dib_size = (0, 0);
    }

    fn ensure(&mut self) -> bool {
        let (w, h) = self.px_size();
        if self.layered && self.rt.is_some() && self.dib_size != (w, h) {
            self.drop_target();
        }
        if self.rt.is_some() {
            return true;
        }
        self.scale = crate::dpi_scale(self.hwnd);
        unsafe {
            let props = self.props();
            let rt: ID2D1RenderTarget = if self.layered {
                self.free_dib();
                let bi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let Ok(dib) = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else { return false };
                let memdc = CreateCompatibleDC(None);
                SelectObject(memdc, dib);
                self.dib = dib;
                self.memdc = memdc;
                self.dib_size = (w, h);
                let Ok(dc) = g().d2d.CreateDCRenderTarget(&props) else { return false };
                if dc.BindDC(memdc, &RECT { left: 0, top: 0, right: w, bottom: h }).is_err() {
                    return false;
                }
                self.dc_rt = Some(dc.clone());
                dc.cast().unwrap()
            } else {
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: self.hwnd,
                    pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                };
                let Ok(hr) = g().d2d.CreateHwndRenderTarget(&props, &hp) else { return false };
                self.hwnd_rt = Some(hr.clone());
                hr.cast().unwrap()
            };
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.brush = rt.CreateSolidColorBrush(&col(0, 1.0), None).ok();
            self.rt = Some(rt);
            self.bitmaps.clear();
            true
        }
    }

    fn drop_target(&mut self) {
        self.rt = None;
        self.hwnd_rt = None;
        self.dc_rt = None;
        self.brush = None;
        self.bitmaps.clear();
    }

    /// Call on WM_SIZE and WM_DPICHANGED.
    pub fn resize(&mut self) {
        let s = crate::dpi_scale(self.hwnd);
        if (s - self.scale).abs() > 0.001 {
            self.drop_target();
            return;
        }
        if let Some(rt) = &self.hwnd_rt {
            let (w, h) = self.px_size();
            unsafe {
                let _ = rt.Resize(&D2D_SIZE_U { width: w as u32, height: h as u32 });
            }
        }
    }

    /// Size of the drawable content in DIPs (inside the shadow margin for layered windows).
    pub fn size(&self) -> (f32, f32) {
        let (w, h) = self.px_size();
        let s = crate::dpi_scale(self.hwnd);
        (w as f32 / s - 2.0 * self.margin, h as f32 / s - 2.0 * self.margin)
    }

    /// Mouse position (client LPARAM) → content DIPs.
    pub fn mouse(&self, lp: LPARAM) -> (f32, f32) {
        let (x, y) = crate::mouse_dip(self.hwnd, lp);
        (x - self.margin, y - self.margin)
    }

    pub fn begin(&mut self) -> bool {
        if !self.ensure() {
            return false;
        }
        unsafe {
            let rt = self.rt.as_ref().unwrap();
            rt.BeginDraw();
            if self.layered {
                rt.SetTransform(&Matrix3x2::identity());
                rt.Clear(Some(&col(0, 0.0)));
                let (w, h) = self.size();
                let m = self.margin;
                // soft shadow
                for i in 0..10 {
                    let e = 10.0 - i as f32;
                    let rr = D2D1_ROUNDED_RECT {
                        rect: rf(m - e, m - e + 3.0, w + 2.0 * e, h + 2.0 * e),
                        radiusX: self.radius + e,
                        radiusY: self.radius + e,
                    };
                    rt.FillRoundedRectangle(&rr, self.b(col(0, 0.012 + i as f32 * 0.004)));
                }
                rt.SetTransform(&Matrix3x2::translation(m, m));
                let rr = D2D1_ROUNDED_RECT { rect: rf(0.0, 0.0, w, h), radiusX: self.radius, radiusY: self.radius };
                if let (Ok(geo), Ok(layer)) = (g().d2d.CreateRoundedRectangleGeometry(&rr), rt.CreateLayer(None)) {
                    let params = D2D1_LAYER_PARAMETERS {
                        contentBounds: rf(-1e6, -1e6, 2e6, 2e6),
                        geometricMask: std::mem::ManuallyDrop::new(geo.cast().ok()),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS_NONE,
                    };
                    rt.PushLayer(&params, &layer);
                    let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
                }
            }
        }
        true
    }

    pub fn end(&mut self) {
        let Some(rt) = self.rt.clone() else { return };
        unsafe {
            if self.layered {
                rt.PopLayer();
                let (w, h) = self.size();
                let th = crate::theme();
                let bc = if th.dark { col(0x000000, 0.55) } else { col(0x000000, 0.22) };
                let rr = D2D1_ROUNDED_RECT { rect: rf(0.5, 0.5, w - 1.0, h - 1.0), radiusX: self.radius, radiusY: self.radius };
                rt.DrawRoundedRectangle(&rr, self.b(bc), 1.0, None);
                if th.dark {
                    let rr2 = D2D1_ROUNDED_RECT { rect: rf(1.5, 1.5, w - 3.0, h - 3.0), radiusX: self.radius - 1.0, radiusY: self.radius - 1.0 };
                    rt.DrawRoundedRectangle(&rr2, self.b(col(0xFFFFFF, 0.08)), 1.0, None);
                }
                rt.SetTransform(&Matrix3x2::identity());
            }
            if let Err(e) = rt.EndDraw(None, None) {
                if e.code() == D2DERR_RECREATE_TARGET {
                    self.drop_target();
                    crate::invalidate(self.hwnd);
                }
                return;
            }
            if self.layered {
                let (w, h) = self.dib_size;
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let _ = UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    None,
                    Some(&SIZE { cx: w, cy: h }),
                    self.memdc,
                    Some(&POINT { x: 0, y: 0 }),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
            }
        }
    }

    fn b(&self, c: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
        let b = self.brush.as_ref().unwrap();
        unsafe { b.SetColor(&c) };
        b
    }

    fn rt(&self) -> &ID2D1RenderTarget {
        self.rt.as_ref().unwrap()
    }

    /// Fill the whole surface (inside the rounded clip for layered windows).
    pub fn clear(&self, c: D2D1_COLOR_F) {
        if self.layered {
            let (w, h) = self.size();
            unsafe { self.rt().FillRectangle(&rf(0.0, 0.0, w, h), self.b(c)) }
        } else {
            unsafe { self.rt().Clear(Some(&c)) }
        }
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, c: D2D1_COLOR_F) {
        unsafe { self.rt().FillRectangle(&rf(x, y, w, h), self.b(c)) }
    }

    pub fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: D2D1_COLOR_F) {
        let rr = D2D1_ROUNDED_RECT { rect: rf(x, y, w, h), radiusX: r, radiusY: r };
        unsafe { self.rt().FillRoundedRectangle(&rr, self.b(c)) }
    }

    pub fn rrect_stroke(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: D2D1_COLOR_F, width: f32) {
        let hw = width / 2.0;
        let rr = D2D1_ROUNDED_RECT { rect: rf(x + hw, y + hw, w - width, h - width), radiusX: r, radiusY: r };
        unsafe { self.rt().DrawRoundedRectangle(&rr, self.b(c), width, None) }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: D2D1_COLOR_F, width: f32) {
        unsafe {
            self.rt().DrawLine(D2D_POINT_2F { x: x1, y: y1 }, D2D_POINT_2F { x: x2, y: y2 }, self.b(c), width, None)
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r };
        unsafe { self.rt().FillEllipse(&e, self.b(c)) }
    }

    pub fn circle_stroke(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F, w: f32) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r };
        unsafe { self.rt().DrawEllipse(&e, self.b(c), w, None) }
    }


    /// Filled polygon; `halo` > 0 first strokes it in `halo_c` (used to cut the bolt out of the battery).
    pub fn polygon(&self, pts: &[(f32, f32)], c: D2D1_COLOR_F, halo: f32, halo_c: D2D1_COLOR_F) {
        unsafe {
            let Ok(geo) = g().d2d.CreatePathGeometry() else { return };
            let Ok(sink) = geo.Open() else { return };
            let v: Vec<D2D_POINT_2F> = pts.iter().map(|&(x, y)| D2D_POINT_2F { x, y }).collect();
            sink.BeginFigure(v[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&v[1..]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_err() {
                return;
            }
            if halo > 0.0 {
                self.rt().DrawGeometry(&geo, self.b(halo_c), halo, None);
            }
            self.rt().FillGeometry(&geo, self.b(c), None);
        }
    }

    /// Windows 11 battery: outline, level fill (green while charging) and a centred bolt.
    pub fn battery(&self, cx: f32, cy: f32, pct: u8, charging: bool, fg: D2D1_COLOR_F, bg: D2D1_COLOR_F) {
        let (w, h) = (18.4, 10.4);
        self.rrect_stroke(cx - w / 2.0, cy - h / 2.0, w, h, 2.6, fg, 1.2);
        self.rrect(cx + w / 2.0, cy - 2.0, 1.4, 4.0, 0.6, fg);
        let fw = 14.8 * (pct.min(100) as f32 / 100.0);
        let fill = if charging { col(0x107C10, 1.0) } else if pct <= 10 { col(0xC42B1C, 1.0) } else { fg };
        if fw > 0.3 {
            self.rrect(cx - 7.4, cy - 2.8, fw, 5.6, 1.0, fill);
        }
        if charging {
            let b = [(cx + 0.9, cy - 8.2), (cx - 2.8, cy - 2.6), (cx - 0.3, cy - 2.6), (cx - 0.9, cy + 1.4), (cx + 2.8, cy - 4.3), (cx + 0.3, cy - 4.3)];
            self.polygon(&b, fg, 2.0, bg);
        }
    }

    pub fn clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { self.rt().PushAxisAlignedClip(&rf(x, y, w, h), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn unclip(&self) {
        unsafe { self.rt().PopAxisAlignedClip() }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_ex(
        &self, s: &str, x: f32, y: f32, w: f32, h: f32, family: &str, size: f32, weight: u32, c: D2D1_COLOR_F, ha: Align,
        va: Align, wrap: bool,
    ) {
        let Some(f) = format(family, size, weight, wrap) else { return };
        unsafe {
            let _ = f.SetTextAlignment(match ha {
                Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = f.SetParagraphAlignment(match va {
                Align::Start => DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                Align::Center => DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                Align::End => DWRITE_PARAGRAPH_ALIGNMENT_FAR,
            });
            let wide: Vec<u16> = s.encode_utf16().collect();
            self.rt().DrawText(
                &wide,
                &f,
                &rf(x, y, w, h),
                self.b(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Single line of UI text.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, weight: u32, c: D2D1_COLOR_F, ha: Align) {
        self.text_ex(s, x, y, w, h, TEXT_FONT, size, weight, c, ha, Align::Center, false)
    }

    /// One Segoe Fluent Icons glyph centred on (cx, cy).
    pub fn glyph(&self, ch: u32, cx: f32, cy: f32, size: f32, c: D2D1_COLOR_F) {
        let s = char::from_u32(ch).map(|c| c.to_string()).unwrap_or_default();
        let box_ = size * 2.0;
        self.text_ex(&s, cx - box_ / 2.0, cy - box_ / 2.0, box_, box_, ICON_FONT, size, 400, c, Align::Center, Align::Center, false)
    }

    /// Draw a WIC bitmap (already PBGRA), cached per key for this render target.
    pub fn image(&mut self, key: &str, src: Option<&IWICBitmap>, x: f32, y: f32, w: f32, h: f32, opacity: f32) {
        if self.rt.is_none() {
            return;
        }
        if !self.bitmaps.contains_key(key) {
            let bmp = src.and_then(|s| unsafe { self.rt().CreateBitmapFromWicBitmap(s, None).ok() });
            self.bitmaps.insert(key.to_string(), bmp);
        }
        if let Some(Some(b)) = self.bitmaps.get(key) {
            unsafe {
                self.rt().DrawBitmap(b, Some(&rf(x, y, w, h)), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
        }
    }

    pub fn forget(&mut self, key: &str) {
        self.bitmaps.remove(key);
    }

    pub fn forget_all(&mut self) {
        self.bitmaps.clear();
    }

    /// Windows 11 logo: four squares with the blue gradient.
    pub fn win_logo(&self, cx: f32, cy: f32, size: f32, pressed: bool) {
        let gap = (size / 20.0).max(1.0);
        let t = (size - gap) / 2.0;
        let x0 = cx - size / 2.0;
        let y0 = cy - size / 2.0;
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: col(0x52CFFE, 1.0) },
                D2D1_GRADIENT_STOP { position: 1.0, color: col(0x0078D4, 1.0) },
            ];
            let Ok(coll) = self.rt().CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: x0, y: y0 },
                endPoint: D2D_POINT_2F { x: x0 + size, y: y0 + size },
            };
            let Ok(br) = self.rt().CreateLinearGradientBrush(&props, None, &coll) else { return };
            if pressed {
                br.SetOpacity(0.85);
            }
            for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let r = rf(x0 + i * (t + gap), y0 + j * (t + gap), t, t);
                let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: size / 40.0, radiusY: size / 40.0 };
                self.rt().FillRoundedRectangle(&rr, &br);
            }
        }
    }
}

/// Any WIC source → cached PBGRA IWICBitmap.
pub fn to_pbgra(src: &IWICBitmapSource) -> Option<IWICBitmap> {
    unsafe {
        let gx = g();
        let conv = gx.wic.CreateFormatConverter().ok()?;
        conv.Initialize(src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .ok()?;
        gx.wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()
    }
}

pub fn from_hicon(h: HICON) -> Option<IWICBitmap> {
    unsafe {
        let b = g().wic.CreateBitmapFromHICON(h).ok()?;
        to_pbgra(&b.cast().ok()?)
    }
}

pub fn from_hbitmap(h: HBITMAP) -> Option<IWICBitmap> {
    unsafe {
        let b = g().wic.CreateBitmapFromHBITMAP(h, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok()?;
        to_pbgra(&b.cast().ok()?)
    }
}

/// Load an image file scaled to cover w×h pixels (for the wallpaper).
pub fn load_cover(path: &str, w: u32, h: u32) -> Option<IWICBitmap> {
    unsafe {
        let gx = g();
        let dec = gx
            .wic
            .CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut iw, mut ih) = (0u32, 0u32);
        frame.GetSize(&mut iw, &mut ih).ok()?;
        if iw == 0 || ih == 0 {
            return None;
        }
        let s = (w as f32 / iw as f32).max(h as f32 / ih as f32);
        let (sw, sh) = (((iw as f32 * s).ceil() as u32).max(w), ((ih as f32 * s).ceil() as u32).max(h));
        let scaler = gx.wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant).ok()?;
        let clip = gx.wic.CreateBitmapClipper().ok()?;
        let r = WICRect { X: ((sw - w) / 2) as i32, Y: ((sh - h) / 2) as i32, Width: w as i32, Height: h as i32 };
        clip.Initialize(&scaler, &r).ok()?;
        to_pbgra(&clip.cast().ok()?)
    }
}

#[allow(dead_code)]
pub fn destroy_icon(h: HICON) {
    unsafe {
        let _ = DestroyIcon(h);
    }
}
