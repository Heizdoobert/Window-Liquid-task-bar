//! Drawing: Direct2D into premultiplied swap chains shown through DirectComposition (so the
//! glass behind each window shows where nothing is drawn), DirectWrite text in Figtree, WIC
//! image decoding on a worker thread (decoded at the size drawn, kept under a memory budget),
//! and Lucide icons built from their SVG paths. Taken from Sofa's renderer.

use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use crate::messages::{WM_BEHIND, WM_IMAGE};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW};
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

pub use crate::draw::{Align, Color, Fit, Rect};
use crate::draw::{PathSink, Pt, icon_path_data, walk_path};
use liquid_look::mode::GlassMode;
use liquid_look::motion::Curve;
use liquid_look::screen::{Edges, to_native, upright};
use liquid_look::watch::{self, Change};

/// Direct2D's form of a rectangle.
trait D2dRect {
    fn d2d(&self) -> D2D_RECT_F;
}

impl D2dRect for Rect {
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

/// Direct2D's form of a colour.
trait D2dColor {
    fn d2d(self) -> D2D1_COLOR_F;
}

impl D2dColor for Color {
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

// ---------- Images ----------

#[derive(Clone, PartialEq, Eq, Hash)]
struct ImageKey {
    path: PathBuf,
    w: u32,
    h: u32,
    cover: bool,
}

struct Decoded {
    key: ImageKey,
    pixels: Option<(u32, u32, Vec<u8>)>,
}

enum Slot {
    Loading,
    Ready { bmp: ID2D1Bitmap1, w: u32, h: u32, used: u64 },
    Failed,
}

/// Decodes images with WIC at the size they are drawn, off the UI thread.
fn decoder_thread(rx: Receiver<ImageKey>, tx: Sender<Decoded>, hwnd: isize) {
    // SAFETY: COM initialised once for this thread, before any WIC call.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    // SAFETY: plain COM object creation.
    let wic: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
    for key in rx {
        let pixels = wic.as_ref().and_then(|wic| decode(wic, &key).ok());
        if tx.send(Decoded { key, pixels }).is_err() {
            break;
        }
        // SAFETY: posting to our own window; a closed window just drops the message.
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_IMAGE, WPARAM(0), LPARAM(0));
        }
    }
    // Quitting: WIC goes before COM does on this thread.
    drop(wic);
    // SAFETY: pairs the CoInitializeEx above; nothing of COM's is used after it here.
    unsafe { CoUninitialize() };
}

fn decode(wic: &IWICImagingFactory, key: &ImageKey) -> Result<(u32, u32, Vec<u8>)> {
    // SAFETY: WIC calls on objects this function owns; buffers sized from the reported sizes.
    unsafe {
        let path = HSTRING::from(key.path.as_os_str());
        let decoder = wic.CreateDecoderFromFilename(&path, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh)?;
        if sw == 0 || sh == 0 {
            return Err(Error::from(E_FAIL));
        }
        // Never upscale: draw-time scaling handles small sources.
        let s = if key.cover { (key.w as f32 / sw as f32).max(key.h as f32 / sh as f32) } else { (key.w as f32 / sw as f32).min(key.h as f32 / sh as f32) };
        let s = s.min(1.0);
        let (w, h) = (((sw as f32 * s).round() as u32).max(1), ((sh as f32 * s).round() as u32).max(1));
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut)?;
        let stride = w * 4;
        let mut buf = vec![0u8; (stride * h) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut buf)?;
        Ok((w, h, buf))
    }
}

// ---------- Icons: SVG path data to Direct2D geometry ----------

struct PathBuilder {
    sink: ID2D1GeometrySink,
    open: bool,
    filled: bool,
}

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl PathSink for PathBuilder {
    fn begin(&mut self, p: Pt) {
        self.end(false);
        // SAFETY: the sink is open until `close`.
        unsafe { self.sink.BeginFigure(v(p.0, p.1), if self.filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW }) };
        self.open = true;
    }
    fn end(&mut self, closed: bool) {
        if self.open {
            // SAFETY: a figure is open.
            unsafe { self.sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN }) };
            self.open = false;
        }
    }
    fn line(&mut self, p: Pt) {
        // SAFETY: the sink is open until `close`.
        unsafe { self.sink.AddLine(v(p.0, p.1)) };
    }
    fn cubic(&mut self, c1: Pt, c2: Pt, p: Pt) {
        // SAFETY: the sink is open until `close`.
        unsafe { self.sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(c1.0, c1.1), point2: v(c2.0, c2.1), point3: v(p.0, p.1) }) };
    }
    fn quad(&mut self, c1: Pt, p: Pt) {
        // SAFETY: the sink is open until `close`.
        unsafe { self.sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(c1.0, c1.1), point2: v(p.0, p.1) }) };
    }
    fn arc(&mut self, _from: Pt, to: Pt, rx: f32, ry: f32, rotation: f32, large: bool, sweep: bool) {
        // SAFETY: the sink is open until `close`.
        unsafe {
            self.sink.AddArc(&D2D1_ARC_SEGMENT {
                point: v(to.0, to.1),
                size: D2D_SIZE_F { width: rx, height: ry },
                rotationAngle: rotation,
                sweepDirection: if sweep { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            })
        };
    }
}

// ---------- Renderer ----------

/// Text, size x10, weight, width, line count, alignment (+8 with letter spacing).
type LayoutKey = (String, u32, u32, u32, u32, u8);

/// One window Glassbar draws into: a premultiplied-alpha swap chain shown through
/// DirectComposition, so what is left transparent shows the window's blur behind it.
pub struct Surface {
    swapchain: IDXGISwapChain1,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    /// The visual's opacity, set on it only by `play` and `rest`. None when Windows refused
    /// one: the window is then drawn as ever and does not fade.
    effect: Option<IDCompositionEffectGroup>,
    bitmap: Option<ID2D1Bitmap1>,
    pub width: u32,
    pub height: u32,
}

/// A motion handed to Windows: (opacity, offset downwards in pixels) at its two ends.
pub struct Play {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub ms: f32,
}

pub struct Gfx {
    factory: ID2D1Factory1,
    dwrite: IDWriteFactory5,
    fonts: Option<IDWriteFontCollection>,
    family: HSTRING,
    d3d: ID3D11Device,
    device: ID2D1Device,
    d3d_context: ID3D11DeviceContext,
    dxgi: IDXGIDevice3,
    dcomp: IDCompositionDevice,
    dc: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle1,
    formats: HashMap<(u32, u32), IDWriteTextFormat>,
    layouts: HashMap<LayoutKey, (IDWriteTextLayout, u64)>,
    icons: HashMap<(&'static str, bool), ID2D1PathGeometry1>,
    images: HashMap<ImageKey, Slot>,
    /// Pictures handed over as pixels (tray icons, window icons), by key.
    raw: HashMap<String, ID2D1Bitmap1>,
    image_bytes: u64,
    requests: Sender<ImageKey>,
    decoded: Receiver<Decoded>,
    /// The `images` thread, joined when Glassbar quits.
    decoder: Option<std::thread::JoinHandle<()>>,
    frame: u64,
    /// Each pane's glass effects, by its map's key, made on first use.
    fx: HashMap<String, Effects>,
    /// The window told about decoded pictures and changes behind the docks.
    notify: isize,
    /// Drawn by the processor (WARP): no graphics driver, or it keeps failing.
    software: bool,
    /// The session is locked or disconnected: no screen is watched. Set it from
    /// `liquid_look::watch::session_away`, and drop every `Behind` when it turns true.
    pub away: bool,
}

/// What is made on the graphics device, and lost with it.
struct Devices {
    d3d: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    dxgi: IDXGIDevice3,
    device: ID2D1Device,
    dc: ID2D1DeviceContext,
    dcomp: IDCompositionDevice,
    brush: ID2D1SolidColorBrush,
    software: bool,
}

const LEVELS: [D3D_FEATURE_LEVEL; 4] = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];

impl Devices {
    fn new(factory: &ID2D1Factory1) -> Result<Devices> {
        // SAFETY: D3D11/DXGI/Direct2D/DirectComposition creation with valid arguments; every
        // interface returned is owned by the struct.
        unsafe {
            let mut d3d: Option<ID3D11Device> = None;
            let mut created = Err(Error::from(E_FAIL));
            let mut software = false;
            for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                software = driver == D3D_DRIVER_TYPE_WARP;
                // Only the UI thread uses the device: single-threaded skips Direct3D's locking.
                created = D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED, Some(&LEVELS), D3D11_SDK_VERSION, Some(&mut d3d), None, None);
                if created.is_ok() {
                    break;
                }
            }
            created?;
            let d3d = d3d.ok_or_else(|| Error::from(E_FAIL))?;
            let dxgi: IDXGIDevice3 = d3d.cast()?;
            let d3d_context = d3d.GetImmediateContext()?;
            let device = factory.CreateDevice(&dxgi)?;
            let dc = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            dc.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = dc.CreateSolidColorBrush(&Color::hex(0xffffff).d2d(), None)?;
            Ok(Devices { d3d, d3d_context, dxgi, device, dc, dcomp, brush, software })
        }
    }
}

/// One pane's effect graph:
///
/// ```text
/// strip -> place -> core blur ------------------------------------> under \
///               \-> rim blur -> bend (map R, G) -> keep (map B) -> over  -> glass
/// ```
///
/// `glass` is cached by Direct2D, and inputs and properties are set only when they change, so
/// redrawing a button over an unchanged backdrop does not blur anything again.
struct Effects {
    place: ID2D1Effect,
    core: ID2D1Effect,
    rim: ID2D1Effect,
    bend: ID2D1Effect,
    weight: ID2D1Effect,
    glass: ID2D1Effect,
    /// What the graph was last given: strip, its version, map, and the numbers.
    strip: Option<(ID2D1Bitmap1, u64)>,
    map: Option<ID2D1Bitmap1>,
    values: Option<([f32; 6], [f32; 3])>,
}

impl Effects {
    fn new(dc: &ID2D1DeviceContext) -> Result<Effects> {
        // SAFETY: effects created on our own device context.
        unsafe {
            let make = |id: &GUID| dc.CreateEffect(id);
            let place = make(&CLSID_D2D12DAffineTransform)?;
            set_u32(&place, D2D1_2DAFFINETRANSFORM_PROP_BORDER_MODE.0 as u32, D2D1_BORDER_MODE_HARD.0 as u32)?;
            let blur = || -> Result<ID2D1Effect> {
                let b = make(&CLSID_D2D1GaussianBlur)?;
                set_u32(&b, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_BORDER_MODE_HARD.0 as u32)?;
                set_u32(&b, D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32, D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32)?;
                b.SetInput(0, Some(&place.GetOutput()?), true);
                Ok(b)
            };
            let (core, rim) = (blur()?, blur()?);
            let bend = make(&CLSID_D2D1DisplacementMap)?;
            set_u32(&bend, D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT.0 as u32, D2D1_CHANNEL_SELECTOR_R.0 as u32)?;
            set_u32(&bend, D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT.0 as u32, D2D1_CHANNEL_SELECTOR_G.0 as u32)?;
            bend.SetInput(0, Some(&rim.GetOutput()?), true);
            // The map's blue channel as alpha.
            let weight = make(&CLSID_D2D1ColorMatrix)?;
            let mut m = [0f32; 20];
            m[2 * 4 + 3] = 1.0;
            set_bytes(&weight, D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, &m)?;
            let keep = make(&CLSID_D2D1Composite)?;
            set_u32(&keep, D2D1_COMPOSITE_PROP_MODE.0 as u32, D2D1_COMPOSITE_MODE_DESTINATION_IN.0 as u32)?;
            keep.SetInput(0, Some(&bend.GetOutput()?), true);
            keep.SetInput(1, Some(&weight.GetOutput()?), true);
            let glass = make(&CLSID_D2D1Composite)?; // source over
            glass.SetInput(0, Some(&core.GetOutput()?), true);
            glass.SetInput(1, Some(&keep.GetOutput()?), true);
            set_bytes(&glass, D2D1_PROPERTY_CACHED.0 as u32, D2D1_PROPERTY_TYPE_BOOL, &[1u32])?;
            Ok(Effects { place, core, rim, bend, weight, glass, strip: None, map: None, values: None })
        }
    }

    /// The glass for `strip` at its `version`, seen through `map`. `matrix` puts the strip in the
    /// window; `[core, rim, scale]` are the two blurs and the displacement's scale.
    fn output(&mut self, strip: &ID2D1Bitmap1, version: u64, map: &ID2D1Bitmap1, matrix: [f32; 6], numbers: [f32; 3]) -> Result<ID2D1Image> {
        // SAFETY: inputs and properties of our own effects.
        unsafe {
            if self.strip.as_ref().is_none_or(|(b, v)| b != strip || *v != version) {
                self.place.SetInput(0, Some(&strip.cast::<ID2D1Image>()?), true);
                self.strip = Some((strip.clone(), version));
            }
            if self.map.as_ref() != Some(map) {
                let img: ID2D1Image = map.cast()?;
                self.bend.SetInput(1, Some(&img), true);
                self.weight.SetInput(0, Some(&img), true);
                self.map = Some(map.clone());
            }
            if self.values != Some((matrix, numbers)) {
                let float = |fx: &ID2D1Effect, prop: u32, v: f32| set_bytes(fx, prop, D2D1_PROPERTY_TYPE_FLOAT, &[v]);
                set_bytes(&self.place, D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_3X2, &matrix)?;
                float(&self.core, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, numbers[0])?;
                float(&self.rim, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, numbers[1])?;
                float(&self.bend, D2D1_DISPLACEMENTMAP_PROP_SCALE.0 as u32, numbers[2])?;
                self.values = Some((matrix, numbers));
            }
            self.glass.GetOutput()
        }
    }
}

/// Live copy of a strip of one screen, for the glass.
///
/// A thread of its own duplicates the screen and sleeps until something in the strip changes;
/// it then posts WM_BEHIND and waits until `behind_poll` has taken the picture. So nothing runs
/// while the screen is still, and nothing more is copied while nobody takes it (a hidden or
/// covered dock, a locked session).
pub struct Behind {
    watch: Arc<Watch>,
    thread: std::thread::Thread,
    /// The screen on the desktop, and its rotation in clockwise quarter turns.
    area: RECT,
    turns: u8,
    /// Pixels per DIP.
    scale: f32,
    /// The strip kept, in screen pixels.
    pub band: RECT,
    /// The strip as the duplication gives it: turned, on a rotated screen.
    tex: ID3D11Texture2D,
    bitmap: ID2D1Bitmap1,
    /// Counts pictures, so the glass is made again only for a new one.
    version: u64,
    /// The thread's texture, opened on our device, by its version.
    shared: Option<(u32, ID3D11Texture2D, IDXGIKeyedMutex)>,
    /// A frame has been copied, and the whole band is from one (not only the part kept from the
    /// band before).
    pub has_frame: bool,
    pub fresh: bool,
}

impl Drop for Behind {
    fn drop(&mut self) {
        // Not joined: it ends within its wait for a frame. A new thread for the same screen
        // retries until then.
        self.watch.stop.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

/// What a `Behind` and its thread share.
struct Watch {
    state: Mutex<WatchState>,
    /// A picture (or the end) is waiting for `behind_poll`. The thread touches the texture only
    /// while this is false, the UI thread only while it is true.
    ready: AtomicBool,
    stop: AtomicBool,
}

struct WatchState {
    /// The strip wanted, in the duplicated picture's own pixels.
    want: Edges,
    /// The strip the waiting picture shows, its texture's shared handle and version.
    got: Edges,
    handle: isize,
    version: u32,
    /// Why the thread gave up.
    lost: Option<HRESULT>,
}

impl Watch {
    fn state(&self) -> std::sync::MutexGuard<'_, WatchState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

fn edges(r: &RECT) -> Edges {
    [r.left, r.top, r.right, r.bottom]
}

fn texture_box(r: Edges) -> D3D11_BOX {
    D3D11_BOX { left: r[0].max(0) as u32, top: r[1].max(0) as u32, front: 0, right: r[2].max(0) as u32, bottom: r[3].max(0) as u32, back: 1 }
}

fn strip_desc(r: Edges, misc: D3D11_RESOURCE_MISC_FLAG) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: (r[2] - r[0]).max(1) as u32,
        Height: (r[3] - r[1]).max(1) as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | if misc.0 != 0 { D3D11_BIND_RENDER_TARGET.0 } else { 0 }) as u32,
        CPUAccessFlags: 0,
        MiscFlags: misc.0 as u32,
    }
}

/// Takes a keyed mutex. `AcquireSync` reports a timeout and an abandoned texture with codes that
/// count as success, and then nothing was taken: here they are errors, after which both sides
/// drop the texture and make a new one.
fn acquire(mutex: &IDXGIKeyedMutex) -> Result<()> {
    // SAFETY: the method called on its own live interface, as the generated wrapper does; that
    // one drops the code.
    match unsafe { (Interface::vtable(mutex).AcquireSync)(Interface::as_raw(mutex), 0, 1000) } {
        S_OK => Ok(()),
        e if e.is_err() => Err(Error::from(e)),
        code => Err(Error::from(HRESULT::from_win32(code.0 as u32))),
    }
}

/// Whether a screen shows HDR now.
fn hdr(out: &IDXGIOutput) -> bool {
    // SAFETY: a plain query.
    out.cast::<IDXGIOutput6>().and_then(|o| unsafe { o.GetDesc1() }).is_ok_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
}

/// The screen at `area` and the graphics adapter `luid` it hangs on, as they are now: a DXGI
/// factory, and every adapter that came from it, keeps the list of screens it was made with.
fn find_output(luid: LUID, area: RECT) -> Result<(IDXGIAdapter1, IDXGIOutput)> {
    // SAFETY: DXGI objects created here and owned by the result.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut n = 0;
        let adapter = loop {
            let a = factory.EnumAdapters1(n)?;
            if a.GetDesc1()?.AdapterLuid == luid {
                break a;
            }
            n += 1;
        };
        let mut n = 0;
        loop {
            let o = adapter.EnumOutputs(n)?;
            if o.GetDesc()?.DesktopCoordinates == area {
                return Ok((adapter, o));
            }
            n += 1;
        }
    }
}

/// A duplication of one screen, on a device of its own.
struct Duplication {
    dup: IDXGIOutputDuplication,
    d3d: ID3D11Device,
    context: ID3D11DeviceContext,
    /// The texture handed over, and the strip it was made for.
    out: Option<(Edges, ID3D11Texture2D, IDXGIKeyedMutex)>,
    /// A copy of the strip the processor can read, and the strip it was made for.
    probe: Option<(Edges, ID3D11Texture2D)>,
    /// The strip handed over last, as a number; None when it was not worked out.
    hash: Option<u64>,
}

impl Duplication {
    fn open(adapter: LUID, area: RECT) -> Result<Duplication> {
        // SAFETY: DXGI/D3D objects created here and owned by the result.
        unsafe {
            let (adapter, output) = find_output(adapter, area)?;
            if hdr(&output) {
                return Err(Error::from(DXGI_ERROR_UNSUPPORTED));
            }
            let (mut d3d, mut context) = (None, None);
            D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED, None, D3D11_SDK_VERSION, Some(&mut d3d), None, Some(&mut context))?;
            let (d3d, context) = (d3d.ok_or_else(|| Error::from(E_FAIL))?, context.ok_or_else(|| Error::from(E_FAIL))?);
            let dup = output.cast::<IDXGIOutput1>()?.DuplicateOutput(&d3d)?;
            Ok(Duplication { dup, d3d, context, out: None, probe: None, hash: None })
        }
    }

    /// Waits for the next frame and hands its strip over when it looks different, or is not the
    /// one `shown`. True when it did. `screen`: its place on the desktop and its rotation.
    fn step(&mut self, watch: &Watch, shown: Option<Edges>, screen: (RECT, u8)) -> Result<bool> {
        // SAFETY: the frame is released before returning.
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res: Option<IDXGIResource> = None;
            self.dup.AcquireNextFrame(watch::FRAME_WAIT.as_millis() as u32, &mut info, &mut res)?;
            // (Read after the wait: the strip wanted may have changed during it.)
            let want = watch.state().want;
            let change = if info.LastPresentTime == 0 {
                Change::None // only the pointer moved (or the duplication's empty first frame)
            } else if shown != Some(want) {
                Change::Theirs
            } else {
                watch::judge(changed(&self.dup, &info).as_deref(), want, || own_windows(screen))
            };
            let done = self.take(watch, want, change, res);
            self.dup.ReleaseFrame()?;
            done
        }
    }

    fn take(&mut self, watch: &Watch, want: Edges, change: Change, frame: Option<IDXGIResource>) -> Result<bool> {
        let Some(frame) = frame else { return Ok(false) };
        let hash = match change {
            Change::None => return Ok(false),
            Change::Theirs => None,
            Change::Ours => {
                let hash = self.hash_strip(want, &frame.cast()?)?;
                if self.hash == Some(hash) {
                    return Ok(false);
                }
                Some(hash)
            }
        };
        self.hand_over(watch, want, &frame.cast()?)?;
        self.hash = hash;
        Ok(true)
    }

    fn hash_strip(&mut self, want: Edges, frame: &ID3D11Texture2D) -> Result<u64> {
        let mut desc = strip_desc(want, D3D11_RESOURCE_MISC_FLAG(0));
        (desc.Usage, desc.BindFlags, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
        // SAFETY: textures of our own device; the rows are read while the texture is mapped, and
        // the slice ends with the last row's pixels.
        unsafe {
            if self.probe.as_ref().is_none_or(|(r, _)| *r != want) {
                let mut tex: Option<ID3D11Texture2D> = None;
                self.d3d.CreateTexture2D(&desc, None, Some(&mut tex))?;
                self.probe = tex.map(|t| (want, t));
            }
            let Some((_, tex)) = &self.probe else { return Err(Error::from(E_FAIL)) };
            self.context.CopySubresourceRegion(tex, 0, 0, 0, 0, frame, 0, Some(&texture_box(want)));
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(tex, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let (pitch, row, rows) = (map.RowPitch as usize, desc.Width as usize * 4, desc.Height as usize);
            let hash = watch::hash_rows(std::slice::from_raw_parts(map.pData.cast::<u8>(), pitch * (rows - 1) + row), pitch, row, rows);
            self.context.Unmap(tex, 0);
            Ok(hash)
        }
    }

    fn hand_over(&mut self, watch: &Watch, want: Edges, frame: &ID3D11Texture2D) -> Result<()> {
        // SAFETY: textures of our own device; the mutex is held around the copy, and `watch.ready`
        // is false, so the UI thread is not reading.
        unsafe {
            let new = self.out.as_ref().is_none_or(|(r, ..)| *r != want);
            if new {
                let mut tex: Option<ID3D11Texture2D> = None;
                self.d3d.CreateTexture2D(&strip_desc(want, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX), None, Some(&mut tex))?;
                let tex = tex.ok_or_else(|| Error::from(E_FAIL))?;
                self.out = Some((want, tex.clone(), tex.cast()?));
            }
            let Some((_, tex, mutex)) = &self.out else { return Err(Error::from(E_FAIL)) };
            acquire(mutex)?;
            self.context.CopySubresourceRegion(tex, 0, 0, 0, 0, frame, 0, Some(&texture_box(want)));
            mutex.ReleaseSync(0)?;
            let mut s = watch.state();
            if new {
                s.handle = tex.cast::<IDXGIResource>()?.GetSharedHandle()?.0 as isize;
                s.version += 1;
            }
            s.got = want;
            Ok(())
        }
    }
}

/// The `behind` thread. `every`: the shortest time between two looks at the screen; changes in
/// between add up in the next frame's rectangles, so none is missed.
fn watch_screen(watch: &Watch, adapter: LUID, screen: (RECT, u8), every: Duration, notify: isize) {
    let publish = || {
        watch.ready.store(true, Ordering::Release);
        crate::post(notify, WM_BEHIND, 0);
    };
    let mut dup: Option<Duplication> = None;
    // In a row: failures, and refusals because of the lock screen.
    let (mut failures, mut denied) = (0, 0);
    let mut shown: Option<Edges> = None;
    while !watch.stopped() {
        if watch.ready.load(Ordering::Acquire) {
            std::thread::park();
            continue;
        }
        let step = match &mut dup {
            Some(d) => {
                let r = d.step(watch, shown, screen);
                if r.as_ref().map_or_else(|e| e.code() == DXGI_ERROR_WAIT_TIMEOUT, |_| true) {
                    (failures, denied) = (0, 0);
                }
                r
            }
            None => Duplication::open(adapter, screen.0).map(|d| {
                dup = Some(d);
                // Whatever changed meanwhile is not in the new duplication's rectangles.
                shown = None;
                false
            }),
        };
        match step {
            Ok(new) => {
                if new {
                    shown = Some(watch.state().got);
                    publish();
                }
                // Not `park_timeout`: `behind_poll`'s wake-up would cut it short.
                std::thread::sleep(every);
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
            // The lock screen or an administrator prompt: until it goes, there is nothing to show.
            Err(e) if e.code() == E_ACCESSDENIED || e.code() == DXGI_ERROR_SESSION_DISCONNECTED => {
                dup = None;
                std::thread::park_timeout(watch::denied(denied));
                denied += 1;
            }
            Err(e) => {
                // Lost to a display change, a full-screen program or the driver: open it again.
                dup = None;
                failures += 1;
                if failures == watch::GIVE_UP {
                    watch.state().lost = Some(e.code());
                    publish();
                    return;
                }
                std::thread::park_timeout(watch::RETRY);
            }
        }
    }
}

/// The rectangles a duplicated frame changed (its own pixels), None when Windows does not say.
fn changed(dup: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO) -> Option<Vec<Edges>> {
    let n = info.TotalMetadataBufferSize;
    if n == 0 {
        return None;
    }
    let mut rects = vec![RECT::default(); (n as usize / std::mem::size_of::<RECT>()) + 1];
    let mut moves = vec![DXGI_OUTDUPL_MOVE_RECT::default(); (n as usize / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>()) + 1];
    let (mut dirty, mut moved) = (0u32, 0u32);
    // SAFETY: buffers sized from the frame's metadata size.
    unsafe {
        dup.GetFrameDirtyRects(n, rects.as_mut_ptr(), &mut dirty).ok()?;
        dup.GetFrameMoveRects(n, moves.as_mut_ptr(), &mut moved).ok()?;
    }
    rects.truncate(dirty as usize / std::mem::size_of::<RECT>());
    moves.truncate(moved as usize / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>());
    Some(rects.iter().chain(moves.iter().map(|m| &m.DestinationRect)).map(edges).collect())
}

/// This process's visible windows, in the duplicated picture of the screen (`area`, `turns`).
fn own_windows((area, turns): (RECT, u8)) -> Vec<Edges> {
    unsafe extern "system" fn add(h: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec below, alive for the enumeration; plain queries of a window.
        unsafe {
            let list = &mut *(data.0 as *mut Vec<RECT>);
            let (mut pid, mut r) = (0u32, RECT::default());
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == std::process::id() && IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() {
                list.push(r);
            }
        }
        TRUE
    }
    let mut list: Vec<RECT> = Vec::new();
    // SAFETY: the callback writes into `list`, which outlives the call.
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM((&mut list as *mut Vec<RECT>) as isize));
    }
    list.into_iter().map(|r| native(area, turns, r)).collect()
}

/// Where the desktop rectangle `band` lies in the duplicated picture of the screen `area`.
fn native(area: RECT, turns: u8, band: RECT) -> Edges {
    let [l, t, r, b] = edges(&band);
    to_native([l - area.left, t - area.top, r - area.left, b - area.top], (area.right - area.left, area.bottom - area.top), turns)
}

/// Sets an effect property from plain values.
fn set_bytes<T: Copy>(fx: &ID2D1Effect, index: u32, kind: D2D1_PROPERTY_TYPE, v: &[T]) -> Result<()> {
    // SAFETY: the slice is viewed as the bytes it is made of, for the length of the call.
    unsafe {
        let bytes = std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v));
        fx.SetValue(index, kind, bytes)
    }
}

fn set_u32(fx: &ID2D1Effect, index: u32, v: u32) -> Result<()> {
    set_bytes(fx, index, D2D1_PROPERTY_TYPE_ENUM, &[v])
}

/// Decoded pixels kept as bitmaps: icons are small, 32 MB is plenty.
fn image_budget() -> u64 {
    32 * 1024 * 1024
}

impl Gfx {
    /// Quitting: the `images` thread ends after the picture it is decoding. Returns the thread
    /// to wait for.
    pub fn stop_decoder(&mut self) -> Option<std::thread::JoinHandle<()>> {
        // A sender whose receiver is already gone stands in; the real one is dropped here.
        self.requests = channel::<ImageKey>().0;
        self.decoder.take()
    }

    /// The renderer. `notify` is the window told (WM_IMAGE) when a picture is decoded.
    pub fn new(notify: HWND, font_woff2: &[u8]) -> Result<Gfx> {
        // SAFETY: Direct2D/DirectWrite/D3D11/DXGI/DirectComposition creation with valid
        // arguments; every interface returned is owned by the struct.
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&D2D1_FACTORY_OPTIONS::default()))?;
            let dwrite: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let Devices { d3d, d3d_context, dxgi, device, dc, dcomp, brush, software } = Devices::new(&factory)?;
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                    transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
                },
                None,
            )?;
            let fonts = load_font(&dwrite, font_woff2).ok();
            let family = HSTRING::from(if fonts.is_some() { "Figtree" } else { "Segoe UI" });
            let (requests, rx) = channel::<ImageKey>();
            let (tx, decoded) = channel::<Decoded>();
            let h = notify.0 as isize;
            let decoder = Some(std::thread::Builder::new().name("images".into()).spawn(move || decoder_thread(rx, tx, h)).map_err(|_| Error::from(E_FAIL))?);
            Ok(Gfx {
                factory,
                dwrite,
                fonts,
                family,
                d3d,
                device,
                d3d_context,
                dxgi,
                dcomp,
                dc,
                brush,
                round,
                formats: HashMap::new(),
                layouts: HashMap::new(),
                icons: HashMap::new(),
                images: HashMap::new(),
                raw: HashMap::new(),
                image_bytes: 0,
                requests,
                decoded,
                decoder,
                frame: 0,
                fx: HashMap::new(),
                notify: h,
                software,
                away: false,
            })
        }
    }

    /// Drawn by the processor: solid glass is all it should be asked for.
    pub fn software(&self) -> bool {
        self.software
    }

    /// Whether the processor draws although the graphics hardware answers (again): do what is
    /// done after `lost`. It makes a device to find out, so ask after a display change and
    /// otherwise at the pace of `liquid_look::watch::hardware`.
    pub fn hardware_back(&self) -> bool {
        // SAFETY: no device is asked for, only whether one could be made.
        self.software && unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&LEVELS), D3D11_SDK_VERSION, None, None, None) }.is_ok()
    }

    /// The graphics device is gone (driver update or crash, the adapter unplugged): every draw
    /// fails until `rebuild`.
    pub fn lost(&self) -> bool {
        // SAFETY: a plain query of our own device.
        unsafe { self.d3d.GetDeviceRemovedReason().is_err() }
    }

    /// New graphics after `lost`. Drop every `Surface` and `Behind` first: a window takes only
    /// one composition target. Raw pictures are forgotten (`has_raw`); fonts, text and icons
    /// stay. On an error (the driver is still starting) nothing changed: try again later.
    pub fn rebuild(&mut self) -> Result<()> {
        let d = Devices::new(&self.factory)?;
        self.fx.clear();
        self.raw.clear();
        self.images.clear();
        self.image_bytes = 0;
        (self.brush, self.dc, self.dcomp, self.device) = (d.brush, d.dc, d.dcomp, d.device);
        (self.dxgi, self.d3d_context, self.d3d, self.software) = (d.dxgi, d.d3d_context, d.d3d, d.software);
        Ok(())
    }

    /// A surface for `hwnd` (a window created with WS_EX_NOREDIRECTIONBITMAP).
    pub fn surface(&self, hwnd: HWND, width: u32, height: u32) -> Result<Surface> {
        let (width, height) = (width.max(1), height.max(1));
        // SAFETY: DXGI and DirectComposition objects created here and owned by the surface.
        unsafe {
            let adapter = self.dxgi.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swapchain = crate::part("surface", || dxgi_factory.CreateSwapChainForComposition(&self.d3d, &desc, None))?;
            let target = self.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.dcomp.CreateVisual()?;
            visual.SetContent(&swapchain)?;
            target.SetRoot(&visual)?;
            self.dcomp.Commit()?;
            let effect = self.dcomp.CreateEffectGroup().inspect_err(|e| crate::log(&format!("no fading: {e}"))).ok();
            Ok(Surface { swapchain, _target: target, visual, effect, bitmap: None, width, height })
        }
    }

    // ---------- Motion ----------

    /// Has Windows' compositor move and fade what `s` shows, along `curve`, in place of any
    /// motion still running. It commits. On an error `s` is put at rest, fully visible and in
    /// its place.
    pub fn play(&self, s: &Surface, p: Play, curve: &Curve) -> Result<()> {
        let played = self.start(s, &p, curve);
        if played.is_err() {
            let _ = self.rest(s, 1.0, 0.0);
        }
        played
    }

    fn start(&self, s: &Surface, p: &Play, curve: &Curve) -> Result<()> {
        let fade = self.animation(curve, p.from.0, p.to.0, p.ms)?;
        let slide = self.animation(curve, p.from.1, p.to.1, p.ms)?;
        if fade.is_none() && slide.is_none() {
            return self.rest(s, p.to.0, p.to.1);
        }
        let effect = s.effect.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
        // SAFETY: objects of our own composition device. Setting a property copies the
        // animation, and takes the place of an earlier one.
        unsafe {
            match &fade {
                Some(a) => effect.SetOpacity(a)?,
                None => effect.SetOpacity2(p.to.0)?,
            }
            match &slide {
                Some(a) => s.visual.SetOffsetY(a)?,
                None => s.visual.SetOffsetY2(p.to.1)?,
            }
            s.visual.SetEffect(effect)?;
            self.dcomp.Commit()
        }
    }

    /// `from` to `to` over `ms` along `curve`; None when nothing moves.
    fn animation(&self, curve: &Curve, from: f32, to: f32, ms: f32) -> Result<Option<IDCompositionAnimation>> {
        let pieces = curve.pieces(from, to, ms);
        if pieces.is_empty() {
            return Ok(None);
        }
        // SAFETY: a new animation of our own device; the pieces' offsets increase and end
        // before `ms`.
        unsafe {
            let a = self.dcomp.CreateAnimation()?;
            for p in pieces {
                // A polynomial of the seconds since the piece began.
                a.AddCubic(p.at_s, p.value, p.per_s, 0.0, 0.0)?;
            }
            // Without it the last piece runs on for ever.
            a.End(f64::from(ms) / 1000.0, to)?;
            Ok(Some(a))
        }
    }

    /// Stops any motion of `s` and leaves it at `opacity`, `offset` pixels below its place. It
    /// commits. An opacity or offset that cannot be set becomes 1 or 0.
    pub fn rest(&self, s: &Surface, opacity: f32, offset: f32) -> Result<()> {
        // SAFETY: objects of our own composition device. A plain value takes the place of an
        // animation; without the effect the visual is opaque.
        unsafe {
            let opaque = || s.visual.SetEffect(None::<&IDCompositionEffect>);
            let faded = if opacity >= 1.0 {
                opaque()
            } else {
                s.effect
                    .as_ref()
                    .ok_or_else(|| Error::from(E_FAIL))
                    .and_then(|e| {
                        e.SetOpacity2(opacity)?;
                        s.visual.SetEffect(e)
                    })
                    .inspect_err(|_| {
                        let _ = opaque();
                    })
            };
            let placed = s.visual.SetOffsetY2(offset).inspect_err(|_| {
                let _ = s.visual.SetOffsetY2(0.0);
            });
            let committed = self.dcomp.Commit();
            faded.and(placed).and(committed)
        }
    }

    /// Starts a frame on `s`, resized to `width` x `height` first when it changed. Cleared to
    /// transparent.
    pub fn begin(&mut self, s: &mut Surface, width: u32, height: u32) -> Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        // SAFETY: the target is released before the buffers are resized; the bitmap wraps our
        // own back buffer; BeginDraw is matched by `end`.
        unsafe {
            if (width, height) != (s.width, s.height) {
                self.dc.SetTarget(None);
                s.bitmap = None;
                crate::part("surface", || s.swapchain.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)))?;
                s.width = width;
                s.height = height;
            }
            // A flip-model buffer is only valid until the next Present: wrap it each frame.
            let surface: IDXGISurface = s.swapchain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: ManuallyDrop::new(None),
            };
            let target = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.dc.SetTarget(&target);
            s.bitmap = Some(target);
            self.frame += 1;
            self.dc.BeginDraw();
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        }
        Ok(())
    }

    /// Puts (0, 0) of what is drawn next at (`dx`, `dy`) in the window, in whole pixels: fills,
    /// strokes, text, pictures, icons and clips. It replaces the last origin and `begin` resets
    /// it. `clear` is not moved, and a clip already pushed stays where it was. Glass is given in
    /// window pixels: draw it before setting an origin.
    pub fn origin(&mut self, dx: f32, dy: f32) {
        // SAFETY: a plain setter on our device context.
        unsafe { self.dc.SetTransform(&Matrix3x2::translation(dx.round(), dy.round())) };
    }

    pub fn end(&mut self, s: &mut Surface) -> Result<()> {
        // SAFETY: matched with `begin`; the target is let go before Present.
        unsafe {
            let r = self.dc.EndDraw(None, None);
            self.dc.SetTarget(None);
            s.bitmap = None;
            r?;
            crate::part("present", || s.swapchain.Present(1, DXGI_PRESENT(0))).ok()?;
        }
        // Text layouts not drawn for a while are dropped.
        let frame = self.frame;
        if frame.is_multiple_of(300) {
            self.layouts.retain(|_, (_, used)| frame - *used < 600);
        }
        Ok(())
    }

    // ---------- What is behind a window ----------

    /// Starts watching the screen whose desktop rectangle is `area`, keeping the strip `band`
    /// (screen pixels) of it. None when the glass is not live, the session is away, or it cannot be on this screen: it
    /// belongs to another graphics adapter, or shows HDR, whose brightness the 8-bit copy loses.
    /// The caller falls back to the wallpaper.
    pub fn behind_open(&self, area: RECT, band: RECT) -> Option<Behind> {
        let style = crate::liquid::style();
        if style.mode != GlassMode::Live || self.software || self.away {
            return None;
        }
        // SAFETY: plain queries of DXGI objects owned here.
        let (luid, out, rotation) = unsafe {
            let luid = self.dxgi.GetAdapter().ok()?.GetDesc().ok()?.AdapterLuid;
            let (_, out) = find_output(luid, area).ok()?;
            let rotation = out.GetDesc().ok()?.Rotation;
            (luid, out, rotation)
        };
        if hdr(&out) {
            crate::log("HDR screen: using the wallpaper");
            return None;
        }
        let turns = match rotation {
            DXGI_MODE_ROTATION_ROTATE90 => 1,
            DXGI_MODE_ROTATION_ROTATE180 => 2,
            DXGI_MODE_ROTATION_ROTATE270 => 3,
            _ => 0,
        };
        let want = native(area, turns, band);
        let (tex, bitmap) = self.band_texture(want)?;
        let watch = Arc::new(Watch {
            state: Mutex::new(WatchState { want, got: [0; 4], handle: 0, version: 0, lost: None }),
            ready: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let (theirs, every, notify) = (watch.clone(), Duration::from_secs(1) / style.max_fps, self.notify);
        let thread = std::thread::Builder::new().name("behind".into()).spawn(move || watch_screen(&theirs, luid, (area, turns), every, notify)).ok()?.thread().clone();
        Some(Behind { watch, thread, area, turns, scale: crate::glass::scale_at(area), band, tex, bitmap, version: 0, shared: None, has_frame: false, fresh: false })
    }

    /// A texture for a strip of the duplicated picture and the Direct2D bitmap that reads it.
    fn band_texture(&self, strip: Edges) -> Option<(ID3D11Texture2D, ID2D1Bitmap1)> {
        // SAFETY: a texture and a bitmap over it, owned by the result.
        unsafe {
            let mut tex: Option<ID3D11Texture2D> = None;
            self.d3d.CreateTexture2D(&strip_desc(strip, D3D11_RESOURCE_MISC_FLAG(0)), None, Some(&mut tex)).ok()?;
            let tex = tex?;
            let surface: IDXGISurface = tex.cast().ok()?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                // The desktop's alpha means nothing: drawn as opaque.
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                colorContext: ManuallyDrop::new(None),
            };
            let bitmap = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props)).ok()?;
            Some((tex, bitmap))
        }
    }

    /// Keeps another band of the screen (the launcher or a panel opened, or closed). What the
    /// old band and the new one share is kept; the rest comes with the screen's next frame
    /// (`fresh` until then is false).
    pub fn behind_reband(&self, b: &mut Behind, band: RECT) -> bool {
        if b.band == band {
            return true;
        }
        let want = native(b.area, b.turns, band);
        let Some((tex, bitmap)) = self.band_texture(want) else { return false };
        let common = RECT { left: band.left.max(b.band.left), top: band.top.max(b.band.top), right: band.right.min(b.band.right), bottom: band.bottom.min(b.band.bottom) };
        if b.has_frame && common.right > common.left && common.bottom > common.top {
            let (common, had) = (native(b.area, b.turns, common), native(b.area, b.turns, b.band));
            let from = [common[0] - had[0], common[1] - had[1], common[2] - had[0], common[3] - had[1]];
            // SAFETY: both textures are ours, the box lies inside both.
            unsafe { self.d3d_context.CopySubresourceRegion(&tex, 0, (common[0] - want[0]) as u32, (common[1] - want[1]) as u32, 0, &b.tex, 0, Some(&texture_box(from))) };
        } else {
            b.has_frame = false;
        }
        b.tex = tex;
        b.bitmap = bitmap;
        b.band = band;
        b.fresh = false;
        b.watch.state().want = want;
        true
    }

    /// A picture of the band right away, from the screen through GDI (which leaves out windows
    /// kept from captures, as the duplication does): the duplication delivers a picture only once
    /// something on the screen changes, so on a still desktop the glass would wait for nothing.
    pub fn behind_seed(&self, b: &mut Behind) {
        let (w, h) = (b.band.right - b.band.left, b.band.bottom - b.band.top);
        // ponytail: a rotated screen waits for its first frame (the wallpaper shows until then);
        // turn the pixels here if that is seen to take long.
        if w <= 0 || h <= 0 || b.turns != 0 {
            return;
        }
        // (Without CAPTUREBLT: it hides and redraws the pointer for the copy, which shows as a
        // flicker or a stall. Other programs' layered windows are missing from this first picture
        // until the duplication's next frame.)
        use windows::Win32::Graphics::Gdi::*;
        // SAFETY: GDI objects created and released here; the bits are read while the section lives,
        // and the copy goes into our own texture with the section's row pitch.
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            if let Ok(dib) = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                && !bits.is_null()
            {
                let old = SelectObject(mem, dib.into());
                let ok = BitBlt(mem, 0, 0, w, h, Some(screen), b.band.left, b.band.top, SRCCOPY).is_ok();
                if ok {
                    self.d3d_context.UpdateSubresource(&b.tex, 0, None, bits, (w * 4) as u32, 0);
                    b.version += 1;
                    b.has_frame = true;
                    b.fresh = true;
                }
                SelectObject(mem, old);
                let _ = DeleteObject(dib.into());
            }
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
        }
    }

    /// Takes the picture the thread has ready, if any: call it on WM_BEHIND and before drawing.
    /// Ok(true) when the strip changed; Err when the screen can no longer be watched: drop `b`,
    /// use the wallpaper, and open it again after a display change.
    pub fn behind_poll(&mut self, b: &mut Behind) -> Result<bool> {
        if !b.watch.ready.load(Ordering::Acquire) {
            return Ok(false);
        }
        let taken = self.behind_take(b);
        b.watch.ready.store(false, Ordering::Release);
        b.thread.unpark();
        taken
    }

    fn behind_take(&self, b: &mut Behind) -> Result<bool> {
        let (got, handle, version) = {
            let s = b.watch.state();
            if let Some(e) = s.lost {
                return Err(Error::from(e));
            }
            (s.got, s.handle, s.version)
        };
        // Made for the band before: the next one is on its way.
        if got != native(b.area, b.turns, b.band) {
            return Ok(false);
        }
        // SAFETY: the thread leaves its texture alone while `ready` is set; the keyed mutex orders
        // the two devices' work; both textures have the strip's size.
        unsafe {
            if b.shared.as_ref().is_none_or(|(v, ..)| *v != version) {
                let mut tex: Option<ID3D11Texture2D> = None;
                self.d3d.OpenSharedResource(HANDLE(handle as *mut _), &mut tex)?;
                let tex = tex.ok_or_else(|| Error::from(E_FAIL))?;
                let mutex = tex.cast()?;
                b.shared = Some((version, tex, mutex));
            }
            let Some((_, tex, mutex)) = &b.shared else { return Ok(false) };
            acquire(mutex)?;
            self.d3d_context.CopyResource(&b.tex, tex);
            mutex.ReleaseSync(0)?;
        }
        b.version += 1;
        b.has_frame = true;
        b.fresh = true;
        Ok(true)
    }

    /// Draws what is behind a window as glass, cut to `outline` (window pixels): frosted in the
    /// core, bent along the rim by the map `map_key`, under the shadow, tint and rim light of
    /// `light_key` (see `liquid::glass_maps`). Everything else comes from the theme.
    ///
    /// (`x`, `y`): the window's corner in the band.
    pub fn draw_glass(&mut self, b: &Behind, x: f32, y: f32, outline: &[(f32, f32)], map_key: &str, light_key: &str) -> Result<()> {
        let (Some(map), Some(light)) = (self.raw.get(map_key), self.raw.get(light_key)) else { return Ok(()) };
        if outline.len() < 3 {
            return Ok(());
        }
        let style = crate::liquid::style();
        let glass = &style.theme.glass;
        // SAFETY: a plain query of our own bitmap.
        let size = unsafe { map.GetSize() };
        let s = b.scale;
        let bend = liquid_look::glass::bend(glass, s);
        // Upright, with the window's corner at (0, 0), and the map's rounding undone.
        let mut m = upright(((b.band.right - b.band.left) as f32, (b.band.bottom - b.band.top) as f32), b.turns);
        m[4] += bend.bias - x;
        m[5] += bend.bias - y;
        if !self.fx.contains_key(map_key) {
            self.fx.insert(map_key.to_owned(), Effects::new(&self.dc)?);
        }
        let Some(fx) = self.fx.get_mut(map_key) else { return Ok(()) };
        let image = fx.output(&b.bitmap, b.version, map, m, [glass.blur_core * s, glass.blur_rim * s, bend.scale])?;
        let shape = self.path(outline)?;
        // SAFETY: inside BeginDraw/EndDraw; brush and geometry belong to our device context.
        unsafe {
            let props = D2D1_IMAGE_BRUSH_PROPERTIES {
                sourceRectangle: D2D_RECT_F { left: 0.0, top: 0.0, right: size.width, bottom: size.height },
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            };
            let brush = self.dc.CreateImageBrush(&image, &props, None)?;
            self.dc.FillGeometry(&shape, &brush, None);
            self.dc.DrawBitmap(light, None, 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
        }
        Ok(())
    }

    /// A closed shape through `pts`.
    fn path(&self, pts: &[(f32, f32)]) -> Result<ID2D1Geometry> {
        // SAFETY: a path geometry built and closed here.
        unsafe {
            let p = self.factory.CreatePathGeometry()?;
            let sink = p.Open()?;
            sink.BeginFigure(v(pts[0].0, pts[0].1), D2D1_FIGURE_BEGIN_FILLED);
            let rest: Vec<Vector2> = pts[1..].iter().map(|&(x, y)| v(x, y)).collect();
            sink.AddLines(&rest);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            p.cast()
        }
    }
    /// A picture given as 32-bit premultiplied BGRA rows, kept under `key` until replaced.
    pub fn put_raw(&mut self, key: &str, w: u32, h: u32, px: &[u8]) {
        if w == 0 || h == 0 || px.len() < (w * h * 4) as usize {
            return;
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };
        // SAFETY: `px` holds `h` rows of `w * 4` bytes (checked above).
        if let Ok(bmp) = unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr().cast()), w * 4, &props) } {
            self.raw.insert(key.to_owned(), bmp);
        }
    }

    pub fn has_raw(&self, key: &str) -> bool {
        self.raw.contains_key(key)
    }

    /// A raw picture's size in pixels.
    pub fn raw_size(&self, key: &str) -> Option<(u32, u32)> {
        // SAFETY: reads the size of our own bitmap.
        self.raw.get(key).map(|b| unsafe { b.GetPixelSize() }).map(|s| (s.width, s.height))
    }

    pub fn drop_raw(&mut self, key: &str) {
        self.raw.remove(key);
    }

    /// Drops every raw picture whose key starts with `prefix`.
    pub fn drop_raws(&mut self, prefix: &str) {
        self.raw.retain(|key, _| !key.starts_with(prefix));
    }

    /// Draws a picture given with `put_raw`, fitted inside `r`. False when there is none.
    pub fn raw(&self, key: &str, r: Rect, opacity: f32) -> bool {
        let Some(bmp) = self.raw.get(key) else { return false };
        // SAFETY: inside BeginDraw/EndDraw; a bitmap of our device context.
        unsafe {
            let size = bmp.GetPixelSize();
            let (bw, bh) = (size.width as f32, size.height as f32);
            let s = (r.w / bw).min(r.h / bh);
            let (dw, dh) = (bw * s, bh * s);
            let dst = Rect::new(r.x + (r.w - dw) / 2.0, r.y + (r.h - dh) / 2.0, dw, dh);
            self.dc.DrawBitmap(bmp, Some(&dst.d2d()), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
        true
    }

    pub fn clear(&self, c: Color) {
        // SAFETY: inside BeginDraw/EndDraw.
        unsafe { self.dc.Clear(Some(&c.d2d())) };
    }

    fn color(&self, c: Color) -> &ID2D1SolidColorBrush {
        // SAFETY: a plain setter on our brush.
        unsafe { self.brush.SetColor(&c.d2d()) };
        &self.brush
    }

    pub fn fill(&self, r: Rect, c: Color, radius: f32) {
        // SAFETY: inside BeginDraw/EndDraw.
        unsafe {
            if radius > 0.0 {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, self.color(c));
            } else {
                self.dc.FillRectangle(&r.d2d(), self.color(c));
            }
        }
    }

    pub fn clip(&self, r: Rect) {
        // SAFETY: inside BeginDraw/EndDraw; matched by `unclip`.
        unsafe { self.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
    }

    pub fn unclip(&self) {
        // SAFETY: matches a `clip`.
        unsafe { self.dc.PopAxisAlignedClip() };
    }


    pub fn stroke(&self, r: Rect, c: Color, radius: f32, width: f32) {
        // SAFETY: inside BeginDraw/EndDraw.
        unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, self.color(c), width, None) };
    }

    /// A rounded shape filled (`stroke` None) or outlined with a vertical gradient: the glass's
    /// rim light and sheen. Stops are fractions of the shape's height.
    pub fn glass_gradient(&self, r: Rect, radius: f32, stops: &[(f32, Color)], stroke: Option<f32>) {
        let s: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2d() }).collect();
        // SAFETY: inside BeginDraw/EndDraw; brush resources live for this call.
        unsafe {
            let Ok(coll) = self.dc.CreateGradientStopCollection(&s, D2D1_COLOR_SPACE_SRGB, D2D1_COLOR_SPACE_SRGB, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_EXTEND_MODE_CLAMP, D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(r.x, r.y), endPoint: v(r.x, r.bottom()) };
            let Ok(b) = self.dc.CreateLinearGradientBrush(&props, None, &coll) else { return };
            let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
            match stroke {
                Some(w) => self.dc.DrawRoundedRectangle(&rr, &b, w, None),
                None => self.dc.FillRoundedRectangle(&rr, &b),
            }
        }
    }

    /// A drawn picture kept with `put_raw`, as an image to draw again (the lens).
    pub fn raw_image(&self, key: &str) -> Option<ID2D1Image> {
        self.raw.get(key).and_then(|b| b.cast().ok())
    }

    /// A linear gradient from `a` to `b` over `r` (vertical when `vertical`), with stops at
    /// fractions: used only as a scrim to keep text readable over art.
    pub fn gradient(&self, r: Rect, stops: &[(f32, Color)], vertical: bool) {
        let s: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2d() }).collect();
        // SAFETY: inside BeginDraw/EndDraw; brush resources live for this call.
        unsafe {
            let Ok(coll) = self.dc.CreateGradientStopCollection(&s, D2D1_COLOR_SPACE_SRGB, D2D1_COLOR_SPACE_SRGB, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_EXTEND_MODE_CLAMP, D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT) else { return };
            let (p0, p1) = if vertical { (v(r.x, r.y), v(r.x, r.bottom())) } else { (v(r.x, r.y), v(r.right(), r.y)) };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: p0, endPoint: p1 };
            if let Ok(b) = self.dc.CreateLinearGradientBrush(&props, None, &coll) {
                self.dc.FillRectangle(&r.d2d(), &b);
            }
        }
    }

    // ---------- Text ----------

    fn format(&mut self, size: f32, weight: u32) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0).round() as u32, weight);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        // SAFETY: DirectWrite object creation with valid arguments.
        let f = unsafe {
            self.dwrite.CreateTextFormat(
                &self.family,
                self.fonts.as_ref(),
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
        }
        .ok()?;
        self.formats.insert(key, f.clone());
        Some(f)
    }

    /// A cached text layout: `lines` 0 means one line, no wrap; otherwise wrap and cut to that
    /// many lines with an ellipsis. `tracking` is letter spacing in ems.
    #[allow(clippy::too_many_arguments)]
    fn layout(&mut self, text: &str, size: f32, weight: u32, width: f32, lines: u32, align: Align, tracking: f32) -> Option<IDWriteTextLayout> {
        let key = (text.to_owned(), (size * 10.0) as u32, weight, width as u32, lines, align as u8 + if tracking != 0.0 { 8 } else { 0 });
        if let Some((l, used)) = self.layouts.get_mut(&key) {
            *used = self.frame;
            return Some(l.clone());
        }
        let format = self.format(size, weight)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        // Wrapped text gets a fixed line height (1.2 em), so `lines` lines always fit.
        let line_h = size * 1.2;
        let max_h = if lines == 0 { size * 2.0 } else { line_h * lines as f32 + 1.0 };
        // SAFETY: DirectWrite calls on objects created here.
        let layout = unsafe {
            let l = self.dwrite.CreateTextLayout(&wide, &format, width.max(1.0), max_h).ok()?;
            let _ = l.SetWordWrapping(if lines == 0 { DWRITE_WORD_WRAPPING_NO_WRAP } else { DWRITE_WORD_WRAPPING_WRAP });
            if lines > 0 {
                let _ = l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line_h, line_h * 0.8);
            }
            let _ = l.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            if let Ok(sign) = self.dwrite.CreateEllipsisTrimmingSign(&format) {
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = l.SetTrimming(&trim, &sign);
            }
            if tracking != 0.0
                && let Ok(l1) = l.cast::<IDWriteTextLayout1>()
            {
                let _ = l1.SetCharacterSpacing(0.0, tracking * size, 0.0, DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 });
            }
            l
        };
        self.layouts.insert(key, (layout.clone(), self.frame));
        Some(layout)
    }

    /// Width and height of a single line of text.
    pub fn measure(&mut self, text: &str, size: f32, weight: u32) -> (f32, f32) {
        let Some(l) = self.layout(text, size, weight, 100_000.0, 0, Align::Left, 0.0) else { return (0.0, size) };
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: writes into a local struct.
        let _ = unsafe { l.GetMetrics(&mut m) };
        (m.widthIncludingTrailingWhitespace, m.height)
    }

    /// Height of wrapped text.
    pub fn text_height(&mut self, text: &str, size: f32, weight: u32, width: f32, lines: u32) -> f32 {
        let Some(l) = self.layout(text, size, weight, width, lines, Align::Left, 0.0) else { return size };
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: writes into a local struct.
        let _ = unsafe { l.GetMetrics(&mut m) };
        m.height
    }

    /// Draws text with its top-left at (x, y), within `width`.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, x: f32, y: f32, width: f32, size: f32, weight: u32, c: Color, align: Align, lines: u32, tracking: f32) {
        if s.is_empty() || c.3 <= 0.0 {
            return;
        }
        let Some(l) = self.layout(s, size, weight, width, lines, align, tracking) else { return };
        // SAFETY: inside BeginDraw/EndDraw.
        unsafe { self.dc.DrawTextLayout(v(x, y), &l, self.color(c), D2D1_DRAW_TEXT_OPTIONS_NONE) };
    }

    // ---------- Icons ----------

    fn icon_geometry(&mut self, name: &'static str, svg: &str, filled: bool) -> Option<ID2D1PathGeometry1> {
        if let Some(g) = self.icons.get(&(name, filled)) {
            return Some(g.clone());
        }
        // SAFETY: geometry built and closed here.
        let geom = unsafe {
            let geom = self.factory.CreatePathGeometry().ok()?;
            let sink = geom.Open().ok()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            let mut b = PathBuilder { sink, open: false, filled };
            walk_path(&icon_path_data(svg), &mut b);
            b.end(false);
            b.sink.Close().ok()?;
            geom
        };
        self.icons.insert((name, filled), geom.clone());
        Some(geom)
    }

    /// Draws a 24-unit icon into `r`: stroked (Lucide) or filled (brand marks).
    pub fn icon(&mut self, name: &'static str, svg: &str, r: Rect, c: Color, filled: bool, stroke: f32) {
        let Some(g) = self.icon_geometry(name, svg, filled) else { return };
        let s = r.w.min(r.h) / 24.0;
        let m = Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: r.x + (r.w - 24.0 * s) / 2.0, M32: r.y + (r.h - 24.0 * s) / 2.0 };
        // SAFETY: inside BeginDraw/EndDraw; the transform (`origin`'s) is restored after.
        unsafe {
            let mut base = Matrix3x2::identity();
            self.dc.GetTransform(&mut base);
            self.dc.SetTransform(&(m * base));
            if filled {
                self.dc.FillGeometry(&g, self.color(c), None);
                // An outline too (in the icon's 24-unit grid), for the shape's open lines.
                if stroke > 0.0 {
                    self.dc.DrawGeometry(&g, self.color(c), stroke, &self.round);
                }
            } else {
                self.dc.DrawGeometry(&g, self.color(c), stroke, &self.round);
            }
            self.dc.SetTransform(&base);
        }
    }

    // ---------- Images ----------

    /// Takes images the worker finished and turns them into bitmaps. Returns true when any
    /// arrived (the frame should be drawn again).
    pub fn take_decoded(&mut self) -> bool {
        let mut any = false;
        while let Ok(d) = self.decoded.try_recv() {
            any = true;
            let slot = match d.pixels {
                Some((w, h, px)) => {
                    let props = D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                        colorContext: ManuallyDrop::new(None),
                    };
                    // SAFETY: `px` holds `h` rows of `w * 4` bytes.
                    match unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr().cast()), w * 4, &props) } {
                        Ok(bmp) => {
                            self.image_bytes += u64::from(w) * u64::from(h) * 4;
                            Slot::Ready { bmp, w, h, used: self.frame }
                        }
                        Err(_) => Slot::Failed,
                    }
                }
                None => Slot::Failed,
            };
            self.images.insert(d.key, slot);
        }
        if self.image_bytes > image_budget() {
            self.evict();
        }
        any
    }

    fn evict(&mut self) {
        let mut ready: Vec<(u64, ImageKey, u64)> = self
            .images
            .iter()
            .filter_map(|(k, s)| match s {
                Slot::Ready { w, h, used, .. } => Some((*used, k.clone(), u64::from(*w) * u64::from(*h) * 4)),
                _ => None,
            })
            .collect();
        ready.sort_by_key(|(used, ..)| *used);
        for (used, key, bytes) in ready {
            if self.image_bytes <= image_budget() * 3 / 4 || used + 2 >= self.frame {
                break;
            }
            self.images.remove(&key);
            self.image_bytes -= bytes;
        }
    }

    /// Draws an image into `r` (requesting it when not decoded yet). Returns 1 once drawn,
    /// 0 while loading, or None when it cannot be loaded.
    pub fn image(&mut self, path: &Path, r: Rect, fit: Fit, radius: f32, opacity: f32) -> Option<f32> {
        self.image_sized(path, r, (r.w, r.h), fit, radius, opacity)
    }

    /// Like `image`, decoded at `base` size whatever size it is drawn at, so art that zooms
    /// (a focused tile, the hero settling) is decoded once.
    #[allow(clippy::too_many_arguments)]
    pub fn image_sized(&mut self, path: &Path, r: Rect, base: (f32, f32), fit: Fit, radius: f32, opacity: f32) -> Option<f32> {
        if r.w < 1.0 || r.h < 1.0 || base.0 < 1.0 || base.1 < 1.0 {
            return Some(0.0);
        }
        let cover = matches!(fit, Fit::Cover | Fit::CoverAt(_));
        let key = ImageKey { path: path.to_path_buf(), w: base.0.ceil() as u32, h: base.1.ceil() as u32, cover };
        // Close sizes share one decode (focus scaling changes the size by a few percent).
        let key = ImageKey { w: key.w.div_ceil(16) * 16, h: key.h.div_ceil(16) * 16, ..key };
        let frame = self.frame;
        match self.images.get_mut(&key) {
            None => {
                self.images.insert(key.clone(), Slot::Loading);
                let _ = self.requests.send(key);
                Some(0.0)
            }
            Some(Slot::Loading) => Some(0.0),
            Some(Slot::Failed) => None,
            Some(Slot::Ready { bmp, w, h, used }) => {
                *used = frame;
                let (bw, bh) = (*w as f32, *h as f32);
                let bmp = bmp.clone();
                // Source rectangle for cover, or destination for contain.
                let (src, dst) = match fit {
                    Fit::Cover | Fit::CoverAt(_) => {
                        let focal = if let Fit::CoverAt(f) = fit { f } else { 0.5 };
                        let s = (r.w / bw).max(r.h / bh);
                        let (sw, sh) = (r.w / s, r.h / s);
                        (Rect::new((bw - sw) / 2.0, (bh - sh) * focal, sw, sh), r)
                    }
                    Fit::Contain | Fit::ContainLeftBottom => {
                        let s = (r.w / bw).min(r.h / bh);
                        let (dw, dh) = (bw * s, bh * s);
                        let at = if fit == Fit::Contain { Rect::new(r.x + (r.w - dw) / 2.0, r.y + (r.h - dh) / 2.0, dw, dh) } else { Rect::new(r.x, r.bottom() - dh, dw, dh) };
                        (Rect::new(0.0, 0.0, bw, bh), at)
                    }
                };
                // SAFETY: inside BeginDraw/EndDraw.
                unsafe {
                    if radius > 0.0 {
                        let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                            extendModeX: D2D1_EXTEND_MODE_CLAMP,
                            extendModeY: D2D1_EXTEND_MODE_CLAMP,
                            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
                        };
                        if let Ok(brush) = self.dc.CreateBitmapBrush(&bmp, Some(&props), None) {
                            let s = dst.w / src.w;
                            brush.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: dst.h / src.h, M31: dst.x - src.x * s, M32: dst.y - src.y * (dst.h / src.h) });
                            brush.SetOpacity(opacity);
                            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: dst.d2d(), radiusX: radius, radiusY: radius }, &brush);
                        }
                    } else {
                        // Cubic when shrinking (icons decoded at their magnified size stay crisp).
                        let mode = if dst.w < src.w * 0.98 { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC } else { D2D1_INTERPOLATION_MODE_LINEAR };
                        self.dc.DrawBitmap(&bmp, Some(&dst.d2d()), opacity, mode, Some(&src.d2d()), None);
                    }
                }
                Some(1.0)
            }
        }
    }

    /// Gives memory back while nothing is shown for a while: decoded pictures and text layouts
    /// go, Direct2D drops its caches and the driver trims (IDXGIDevice3::Trim). Everything is
    /// rebuilt on the next frame.
    pub fn release(&mut self) {
        self.images.clear();
        self.image_bytes = 0;
        self.layouts.clear();
        // SAFETY: plain calls on our own devices, outside BeginDraw/EndDraw.
        unsafe {
            self.device.ClearResources(0);
            self.d3d_context.ClearState();
            self.d3d_context.Flush();
            self.dxgi.Trim();
        }
    }

    /// Gives the glass's graphics memory back while the docks are away: the effects and
    /// Direct2D's caches go and the driver trims. Icons stay (they would blink coming back).
    pub fn release_glass(&mut self) {
        self.fx.clear();
        // SAFETY: plain calls on our own devices, outside BeginDraw/EndDraw.
        unsafe {
            self.device.ClearResources(0);
            self.d3d_context.ClearState();
            self.d3d_context.Flush();
            self.dxgi.Trim();
        }
    }

    /// Forgets images that could not be loaded, so files written since are tried again.
    pub fn retry_failed(&mut self) {
        self.images.retain(|_, s| !matches!(s, Slot::Failed));
    }
}

/// Loads Figtree (a WOFF2 variable font) into a DirectWrite font collection.
fn load_font(dwrite: &IDWriteFactory5, woff2: &[u8]) -> Result<IDWriteFontCollection> {
    // SAFETY: DirectWrite unpacks the WOFF2 bytes into a stream we copy out of; the in-memory
    // loader copies the data (no owner object), so nothing borrowed outlives this call.
    unsafe {
        let stream = dwrite.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, woff2.as_ptr().cast(), woff2.len() as u32)?;
        let size = stream.GetFileSize()?;
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut ctx: *mut std::ffi::c_void = std::ptr::null_mut();
        stream.ReadFileFragment(&mut ptr, 0, size, &mut ctx)?;
        let bytes = std::slice::from_raw_parts(ptr as *const u8, size as usize).to_vec();
        stream.ReleaseFileFragment(ctx);
        let loader = dwrite.CreateInMemoryFontFileLoader()?;
        dwrite.RegisterFontFileLoader(&loader)?;
        let file = loader.CreateInMemoryFontFileReference(dwrite, bytes.as_ptr().cast(), bytes.len() as u32, None)?;
        let builder = dwrite.CreateFontSetBuilder()?;
        builder.AddFontFile(&file)?;
        let set = builder.CreateFontSet()?;
        dwrite.CreateFontCollectionFromFontSet(&set)?.cast()
    }
}
