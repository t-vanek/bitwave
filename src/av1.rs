use crate::video::{Color, VideoCodec};
use anyhow::{Result, bail, ensure};
use eframe::egui;
use eframe::egui_wgpu::RenderState;
use libloading::os::windows::Library;
use std::{ffi::c_void, ptr, sync::OnceLock};
use wgpu::hal::api::Dx12;
use windows58::{Win32::Graphics::Direct3D12::ID3D12Resource, core::Interface};

pub mod benchmark;
pub mod recording;
// Used only by the independent resolution inspector binary.
#[allow(dead_code)]
pub(crate) mod probe;

type Handle = *mut c_void;
type OpenEncoder = unsafe extern "C" fn(u32, u32, u32, u32, u32) -> Handle;
type OpenDecoder = unsafe extern "C" fn() -> Handle;
#[derive(Clone, Copy)]
struct PatchApi {
    begin: unsafe extern "C" fn(Handle, *const u32, u32) -> Handle,
    poll: unsafe extern "C" fn(Handle, *mut u8, u32) -> i32,
    release: unsafe extern "C" fn(Handle),
}
struct Api {
    ffmpeg: u32,
    probes: Option<PatchApi>,
    scene: Option<unsafe extern "C" fn(Handle, *const u8, u32, u32, u32) -> i32>,
    bind: unsafe extern "C" fn(Handle, Handle) -> i32,
    rebind: unsafe extern "C" fn(Handle, Handle) -> i32,
    unbind: unsafe extern "C" fn() -> i32,
    health: unsafe extern "C" fn() -> i32,
    stats: unsafe extern "C" fn(*mut u64),
    request_hdr: unsafe extern "C" fn(Handle, u32),
    encoder: OpenEncoder,
    backend: Option<unsafe extern "C" fn(Handle) -> u32>,
    preferred_encoder: Option<unsafe extern "C" fn(u32, u32, u32, u32, u32, u32, u32) -> Handle>,
    vendor_encoder: Option<unsafe extern "C" fn(u32, u32, u32, u32, u32, u32) -> Handle>,
    decoder: OpenDecoder,
    h26x_encoder: Option<unsafe extern "C" fn(u32, u32, u32, u32, u32, u32) -> Handle>,
    decoder_software: Option<unsafe extern "C" fn(Handle) -> i32>,
    h26x_decoder: Option<unsafe extern "C" fn(u32) -> Handle>,
    codec_rates: Option<unsafe extern "C" fn(u32, u32, u32, u32, u32) -> u32>,
    cpu_encoder: Option<OpenEncoder>,
    cpu_decoder: Option<OpenDecoder>,
    drop_encoder: unsafe extern "C" fn(Handle),
    drop_decoder: unsafe extern "C" fn(Handle),
    push: unsafe extern "C" fn(Handle, Handle, i32) -> i32,
    pop: unsafe extern "C" fn(Handle, *mut *const u8, *mut i32) -> i32,
    input: unsafe extern "C" fn(Handle, *const u8, i32, i32, u32, u32, u32) -> i32,
    output: unsafe extern "C" fn(Handle, *mut Handle, *mut Handle) -> i32,
    arm: unsafe extern "C" fn(Handle, i32, extern "C" fn(Handle), Handle) -> i32,
    metrics: unsafe extern "C" fn(*mut u64),
    memory: unsafe extern "C" fn(*mut u64),
    pressure: unsafe extern "C" fn() -> u32,
    #[cfg(test)]
    retain: unsafe extern "C" fn(Handle) -> Handle,
    rates: unsafe extern "C" fn(u32, u32, u32, u32) -> u32,
    hdr_active: unsafe extern "C" fn() -> u32,
    hdr_open: unsafe extern "C" fn(u32, u32) -> Handle,
    hdr_present: unsafe extern "C" fn(Handle, Handle, u64) -> i32,
    hdr_close: unsafe extern "C" fn(Handle),
    capture: unsafe extern "C" fn(Handle, u32, u32, u32) -> Handle,
    drop_capture: unsafe extern "C" fn(Handle),
    frame: unsafe extern "C" fn(Handle, Handle, u32, u32, *mut Handle, *mut i32) -> Handle,
    effect: Option<unsafe extern "C" fn(Handle, u32)>,
    drop_frame: unsafe extern "C" fn(Handle),
    #[cfg(test)]
    noise: unsafe extern "C" fn(u32) -> Handle,
    #[cfg(test)]
    pixel: unsafe extern "C" fn(Handle, u32, u32, *mut u8) -> i32,
    patches: Option<unsafe extern "C" fn(Handle, *const u32, u32, *mut u8, u32) -> i32>,
    _lib: Library,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let root = exe.parent()?;
        #[cfg(test)]
        let root = if root.ends_with("deps") {
            root.parent()?
        } else {
            root
        };
        let media = root.join("media");
        let path = media.join("BitWave.Media.dll");
        // SAFETY: the installed bridge is built from media/dx12.cpp. Resolve only
        // from its absolute location and System32, never the current directory.
        unsafe {
            let lib = Library::load_with_flags(&path, 0x100 | 0x800)
                .inspect_err(|_e| {
                    #[cfg(test)]
                    eprintln!("loading {path:?}: {_e}");
                })
                .ok()?;
            // The old native bridge uses a different rate-control ABI.
            let ffmpeg = lib
                .get::<unsafe extern "C" fn() -> u32>(b"bw_ffmpeg_av1")
                .ok()?();
            if ffmpeg == 0 {
                return None;
            }
            Some(Api {
                ffmpeg,
                bind: *lib.get(b"oz_set_device").ok()?,
                rebind: *lib.get(b"oz_rebind71").ok()?,
                unbind: *lib.get(b"oz_unbind71").ok()?,
                health: *lib.get(b"oz_health71").ok()?,
                stats: *lib.get(b"oz_stats71").ok()?,
                request_hdr: *lib.get(b"oz_hdr71").ok()?,
                encoder: *lib.get(b"bw_av1_encoder").ok()?,
                decoder: *lib.get(b"oz_decoder").ok()?,
                backend: lib.get(b"bw_encoder_backend").ok().map(|s| *s),
                preferred_encoder: lib.get(b"bw_preferred_encoder").ok().map(|s| *s),
                vendor_encoder: lib.get(b"bw_vendor_encoder").ok().map(|s| *s),
                h26x_encoder: lib.get(b"bw_h26x_encoder").ok().map(|s| *s),
                decoder_software: lib.get(b"bw_decoder_software").ok().map(|s| *s),
                h26x_decoder: lib.get(b"bw_h26x_decoder").ok().map(|s| *s),
                codec_rates: lib.get(b"bw_codec_rates").ok().map(|s| *s),
                cpu_encoder: lib.get(b"bw_cpu_encoder963").ok().map(|s| *s),
                cpu_decoder: lib.get(b"bw_cpu_decoder963").ok().map(|s| *s),
                drop_encoder: *lib.get(b"oz_drop_encoder").ok()?,
                drop_decoder: *lib.get(b"oz_drop_decoder").ok()?,
                push: *lib.get(b"bw_av1_push").ok()?,
                pop: *lib.get(b"oz_pop19").ok()?,
                input: *lib.get(b"oz_input19").ok()?,
                output: *lib.get(b"oz_output19").ok()?,
                arm: *lib.get(b"oz_arm19").ok()?,
                metrics: *lib.get(b"oz_metrics19").ok()?,
                memory: *lib.get(b"oz_memory70").ok()?,
                pressure: *lib.get(b"oz_pressure70").ok()?,
                #[cfg(test)]
                retain: *lib.get(b"oz_retain19").ok()?,
                rates: *lib.get(b"oz_rates18").ok()?,
                hdr_active: *lib.get(b"oz_hdr_active").ok()?,
                hdr_open: *lib.get(b"oz_hdr_open").ok()?,
                hdr_present: *lib.get(b"oz_hdr_present63").ok()?,
                hdr_close: *lib.get(b"oz_hdr_close").ok()?,
                capture: *lib.get(b"oz_capture17").ok()?,
                drop_capture: *lib.get(b"oz_drop_capture").ok()?,
                frame: *lib.get(b"oz_frame18").ok()?,
                effect: lib.get(b"bw_effect").ok().map(|s| *s),
                drop_frame: *lib.get(b"oz_drop_frame").ok()?,
                #[cfg(test)]
                noise: *lib.get(b"oz_noise18").ok()?,
                #[cfg(test)]
                pixel: *lib.get(b"oz_pixel").ok()?,
                scene: lib.get(b"oz_benchmark_scene899").ok().map(|symbol| *symbol),
                probes: (|| {
                    Some(PatchApi {
                        begin: *lib.get(b"oz_benchmark_begin898").ok()?,
                        poll: *lib.get(b"oz_benchmark_poll898").ok()?,
                        release: *lib.get(b"oz_benchmark_drop898").ok()?,
                    })
                })(),
                patches: lib.get(b"oz_benchmark_patches").ok().map(|symbol| *symbol),
                _lib: lib,
            })
        }
    })
    .as_ref()
}
pub fn rates(w: u32, h: u32, color: Color, encode: bool) -> u8 {
    api().map_or(0, |a| unsafe {
        (a.rates)(w, h, color as u32, encode as u32) as u8
    })
}
pub fn codec_rates(kind: VideoCodec, w: u32, h: u32, color: Color, encode: bool) -> u8 {
    if kind == VideoCodec::Av1 {
        return effective_rates(w, h, color, encode);
    }
    if !kind.supports(color) {
        return 0;
    }
    let Some(api) = api().filter(|a| a.h26x_encoder.is_some() && a.h26x_decoder.is_some()) else {
        return 0;
    };
    let mask = api.codec_rates.map_or(0, |f| unsafe {
        f(kind as u32, w, h, color as u32, encode as u32) as u8
    });
    if !encode
        && mask == 0
        && api.decoder_software.is_some()
        && matches!(kind, VideoCodec::H264 | VideoCodec::Hevc)
    {
        cpu_rates(w, h, color)
    } else {
        mask
    }
}
pub fn cpu_rates(w: u32, h: u32, color: Color) -> u8 {
    if color == Color::Sdr8
        && (16..=4096).contains(&w)
        && (16..=1080).contains(&h)
        && api().is_some_and(|a| a.cpu_encoder.is_some() && a.cpu_decoder.is_some())
        && !device_lost()
    {
        0b00111 // 15 / 24 / 30; the CPU path is never advertised as 4K HDR.
    } else {
        0
    }
}
pub fn effective_rates(w: u32, h: u32, color: Color, encode: bool) -> u8 {
    let hw = rates(w, h, color, encode);
    if hw == 0 { cpu_rates(w, h, color) } else { hw }
}
pub fn hdr_active() -> bool {
    api().is_some_and(|a| unsafe { (a.hdr_active)() != 0 })
}
pub fn bridge_loaded() -> bool {
    api().is_some()
}
static SUPPORTED: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
pub fn available() -> bool {
    if device_lost() {
        return false;
    }
    *SUPPORTED.lock().unwrap().get_or_insert_with(|| {
        // libavcodec negotiates hardware only on the first packet. Don't
        // advertise AV1 from a successfully allocated context alone.
        effective_rates(1920, 1080, Color::Sdr8, false) != 0 && Codec::decoder().is_some()
    })
}

static RENDER: std::sync::Mutex<Option<RenderState>> = std::sync::Mutex::new(None);
// A recovered renderer may have the same LUID. Probes belong to one binding,
// including any work that was still queued when the device was replaced.
static BINDING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) fn adapter_epoch() -> u64 {
    BINDING.load(std::sync::atomic::Ordering::Acquire)
}
fn binding_changed() {
    *SUPPORTED.lock().unwrap() = None;
    BINDING.fetch_add(1, std::sync::atomic::Ordering::Release);
}
fn render_state() -> Option<RenderState> {
    RENDER.lock().unwrap().clone()
}

// Called only after the old native window has been torn down and all video
// producers stopped. Leave the old owner intact while native users drain.
pub fn unbind() -> Result<()> {
    let Some(api) = api() else { return Ok(()) };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while unsafe { (api.unbind)() } != 1 {
        ensure!(
            std::time::Instant::now() < deadline,
            "Staré zařízení GPU stále používá video."
        );
        thread::sleep(std::time::Duration::from_millis(10));
    }
    let old = {
        let mut slot = RENDER.lock().unwrap();
        windows_capture::d3d11::clear_capture_adapter();
        binding_changed();
        slot.take()
    };
    drop(old);
    Ok(())
}
pub fn bind(render: &RenderState, recovering: bool) -> Result<()> {
    let api = api().ok_or_else(|| anyhow::anyhow!("Chybí modul videa DirectX 12."))?;
    // SAFETY: RENDER owns the native device and queue until oz_unbind71
    // confirms there are no remaining media clients.
    let mut slot = RENDER.lock().unwrap();
    ensure!(slot.is_none());
    unsafe {
        let d = render
            .device
            .as_hal::<Dx12>()
            .ok_or_else(|| anyhow::anyhow!("Vyžadováno DirectX 12"))?;
        let luid = d.raw_device().GetAdapterLuid();
        let attach = if recovering { api.rebind } else { api.bind };
        ensure!(
            attach(d.raw_device().as_raw(), d.raw_queue().as_raw()) == 1,
            "Nelze připojit video ke grafickému zařízení."
        );
        windows_capture::d3d11::set_capture_adapter(luid.LowPart, luid.HighPart);
    }
    *slot = Some(render.clone());
    binding_changed();
    Ok(())
}
pub struct Surface {
    pub codec: VideoCodec,
    pub captured: Option<u64>,
    #[cfg(test)]
    pub(crate) packet_seq: Option<u32>,
    pub received: Option<std::time::Instant>,
    pub color: Color,
    hdr: Option<ID3D12Resource>,
    raw: ID3D12Resource,
    pub size: [usize; 2],
    pub source_size: (u32, u32),
}
impl Surface {
    // SAFETY: Each returned texture pointer carries one owned COM reference.
    unsafe fn take(ptr: Handle, w: u32, h: u32, source_size: (u32, u32)) -> Self {
        Self {
            codec: VideoCodec::Av1,
            color: Color::Sdr8,
            hdr: None,
            received: None,
            captured: None,
            #[cfg(test)]
            packet_seq: None,
            raw: unsafe { ID3D12Resource::from_raw(ptr) },
            size: [w as usize, h as usize],
            source_size,
        }
    }
    #[cfg(test)]
    pub fn pixel(&self, x: u32, y: u32) -> egui::Color32 {
        let mut bytes = [0; 4];
        assert_eq!(
            unsafe { (api().unwrap().pixel)(self.raw.as_raw(), x, y, bytes.as_mut_ptr()) },
            1
        );
        egui::Color32::from_rgba_unmultiplied(bytes[0], bytes[1], bytes[2], bytes[3])
    }
}
// The window and swap chain are created and released on the UI thread.
pub struct HdrWindow(Handle);
impl Drop for HdrWindow {
    fn drop(&mut self) {
        unsafe { (api().unwrap().hdr_close)(self.0) }
    }
}
impl HdrWindow {
    pub fn open(texture: &Texture) -> Option<Self> {
        texture.hdr.as_ref()?;
        let handle = unsafe { (api()?.hdr_open)(texture.size.x as u32, texture.size.y as u32) };
        if handle.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }
    pub fn present(&self, texture: &Texture) -> i32 {
        let Some(image) = &texture.hdr else { return -1 };
        unsafe { (api().unwrap().hdr_present)(self.0, image.as_raw(), texture.serial) }
    }
}
// The native shader writes this resource on wgpu's own direct queue. Retain
// one registration across frames, release it on resize or when the view closes.
pub struct Texture {
    pub codec: VideoCodec,
    serial: u64,
    pub color: Color,
    hdr: Option<ID3D12Resource>,
    id: egui::TextureId,
    size: egui::Vec2,
    resource: usize,
    _texture: Option<wgpu::Texture>,
}
impl Texture {
    #[cfg(test)]
    pub fn stub() -> Self {
        Self {
            codec: VideoCodec::Av1,
            serial: 0,
            id: egui::TextureId::User(99),
            size: egui::vec2(160., 90.),
            resource: 0,
            color: Color::Sdr8,
            hdr: None,
            _texture: None,
        }
    }

    pub fn has_hdr(&self) -> bool {
        self.hdr.is_some()
    }
    pub fn id(&self) -> egui::TextureId {
        self.id
    }
    pub fn size_vec2(&self) -> egui::Vec2 {
        self.size
    }
    pub fn show(target: &mut Option<Self>, image: &Surface) {
        let Some(render) = render_state() else { return };
        // A decoder slot may be reused even when the last UI update is
        // several frames old. Resource identity alone cannot detect a repaint.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        if let Some(t) = target
            && t.resource == image.raw.as_raw() as usize
            && t.color == image.color
        {
            t.serial = serial;
            t.codec = image.codec;
            t.hdr.clone_from(&image.hdr);
            return;
        }
        let [w, h] = image.size;
        let size = wgpu::Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let dimension = wgpu::TextureDimension::D2;
        // SAFETY: the GPU bridge initializes a single-sample, one-mip RGBA8
        // texture on this device before publishing it. The clone owns a COM ref.
        let texture = unsafe {
            let native = wgpu::hal::dx12::Device::texture_from_raw(
                image.raw.clone(),
                format,
                dimension,
                size,
                1,
                1,
            );
            render.device.create_texture_from_hal::<Dx12>(
                native,
                &wgpu::TextureDescriptor {
                    label: Some("AV1 DX12"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
            )
        };
        let view = texture.create_view(&Default::default());
        let id = render.renderer.write().register_native_texture(
            &render.device,
            &view,
            wgpu::FilterMode::Linear,
        );
        *target = Some(Self {
            codec: image.codec,
            serial,
            id,
            size: egui::vec2(w as f32, h as f32),
            color: image.color,
            hdr: image.hdr.clone(),
            resource: image.raw.as_raw() as usize,
            _texture: Some(texture),
        });
    }
}
impl Drop for Texture {
    fn drop(&mut self) {
        if self._texture.is_none() {
            return;
        }
        if let Some(render) = render_state() {
            render.renderer.write().free_texture(&self.id);
        }
    }
}
pub fn native_encoder() -> Option<crate::video::EncoderChoice> {
    use crate::video::EncoderChoice::*;
    match render_state()?.adapter.get_info().vendor {
        0x10de => Some(Nvenc),
        0x1002 => Some(Amf),
        0x8086 => Some(Qsv),
        _ => None,
    }
}
pub fn adapter_name() -> Option<String> {
    render_state().map(|r| r.adapter.get_info().name)
}

pub fn memory() -> [u64; 8] {
    let mut values = [0; 8];
    if let Some(api) = api() {
        // SAFETY: oz_memory70 writes exactly eight UINT64 values, synchronously.
        unsafe { (api.memory)(values.as_mut_ptr()) };
    }
    values
}

pub fn stats() -> [u64; 8] {
    let mut values = [0; 8];
    if let Some(api) = api() {
        // SAFETY: oz_stats71 writes eight UINT64 values synchronously.
        unsafe { (api.stats)(values.as_mut_ptr()) };
    }
    values
}
pub fn device_lost() -> bool {
    api().is_some_and(|api| unsafe { (api.health)() != 0 })
}
pub fn ffmpeg_version() -> Option<String> {
    let v = api()?.ffmpeg;
    Some(format!("{}.{}.{}", v >> 16, (v >> 8) & 255, v & 255))
}
pub fn memory_pressure() -> bool {
    api().is_some_and(|api| unsafe { (api.pressure)() != 0 })
}

pub fn timings() -> [u64; 9] {
    let mut values = [0; 9];
    if let Some(api) = api() {
        unsafe { (api.metrics)(values.as_mut_ptr()) };
    }
    values
}
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
struct Alarm {
    worker: thread::Thread,
    armed: AtomicBool,
}
extern "C" fn completed(context: Handle) {
    // Registration transfers exactly one strong reference. No pointer to a
    // stream crosses the callback boundary, even during cancellation.
    let alarm = unsafe { Arc::from_raw(context.cast::<Alarm>()) };
    alarm.armed.store(false, Ordering::Release);
    alarm.worker.unpark();
}
impl Alarm {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            worker: thread::current(),
            armed: AtomicBool::new(false),
        })
    }
}
pub struct Codec {
    pub(crate) kind: VideoCodec,
    pub(crate) software: bool,
    alarm: Arc<Alarm>,
    api: &'static Api,
    handle: Handle,
    size: (u32, u32),
}
// Only drained or not-yet-used encoders cross threads. DeviceUser owns
// the D3D12 lifetime and the encoder has its own internal FFmpeg thread.
// Never transfer a decoder or move the active worker's wake-up destination.
struct IdleEncoder(Codec);
unsafe impl Send for IdleEncoder {}

pub(super) struct PreparedEncoder {
    qindex: u32,
    slot: Arc<std::sync::Mutex<Option<IdleEncoder>>>,
    retire: std::sync::mpsc::SyncSender<()>,
    started: std::time::Instant,
}

impl PreparedEncoder {
    pub fn spawn(q: crate::video::Quality, (w, h): (u32, u32), qindex: u32) -> Option<Self> {
        use std::sync::mpsc::sync_channel;
        let slot = Arc::new(std::sync::Mutex::new(None));
        let shared = slot.clone();
        let (retire, done) = sync_channel(1);
        let alarm = Alarm::new();
        thread::Builder::new()
            .name("av1-prepare".into())
            .spawn(move || {
                if let Some(mut next) = Codec::encoder(q, w, h, qindex) {
                    next.alarm = alarm;
                    *shared.lock().unwrap() = Some(IdleEncoder(next));
                    // Bound residency even when a window is minimized or capture stops.
                    let _ = done.recv_timeout(std::time::Duration::from_millis(300));
                    let idle = shared.lock().unwrap().take();
                    drop(idle);
                }
            })
            .ok()?;
        Some(Self {
            qindex,
            slot,
            retire,
            started: std::time::Instant::now(),
        })
    }

    pub fn expired(&self) -> bool {
        self.started.elapsed() > std::time::Duration::from_millis(300)
    }

    pub fn swap(self, active: &mut Option<Codec>, qindex: u32) -> bool {
        if self.qindex != qindex || self.expired() || device_lost() || memory_pressure() {
            return false;
        }
        let Ok(mut slot) = self.slot.try_lock() else {
            return false;
        };
        let Some(next) = slot.take() else {
            return false;
        };
        *slot = active.replace(next.0).map(IdleEncoder);
        drop(slot);
        let _ = self.retire.try_send(());
        true
    }
}
impl Drop for Codec {
    fn drop(&mut self) {
        unsafe {
            if self.size.0 == 0 {
                (self.api.drop_decoder)(self.handle)
            } else {
                (self.api.drop_encoder)(self.handle)
            }
        }
    }
}
pub fn backend_label(id: u32) -> &'static str {
    match id {
        0 => "D3D12VA",
        1 => "CPU",
        2 => "NVIDIA NVENC",
        3 => "AMD AMF",
        4 => "Intel QSV",
        _ => "Auto",
    }
}
enum Encoding {
    Auto,
    Cpu,
    Vendor,
    Preferred(crate::video::EncoderChoice),
}
impl Codec {
    pub fn backend(&self) -> u32 {
        debug_assert_ne!(self.size.0, 0);
        // Only query a live encoder. Older bridges expose the CPU flag only.
        self.api
            .backend
            .map_or(u32::from(self.software), |query| unsafe {
                query(self.handle)
            })
    }
    pub fn encoder(q: crate::video::Quality, w: u32, h: u32, qindex: u32) -> Option<Self> {
        use crate::video::EncoderChoice;
        if q.encoder != EncoderChoice::Auto && q.encoder.supports(q.codec) {
            let path = match q.encoder {
                EncoderChoice::Cpu if q.codec == VideoCodec::Av1 => Encoding::Cpu,
                EncoderChoice::Cpu => Encoding::Auto, // VP8 and VP9 always use libvpx.
                choice => Encoding::Preferred(choice),
            };
            if let Some(selected) = Self::open_encoder(q, w, h, qindex, path) {
                return Some(selected);
            }
        }
        Self::open_encoder(q, w, h, qindex, Encoding::Auto)
            .or_else(|| Self::open_encoder(q, w, h, qindex, Encoding::Cpu))
    }
    fn open_encoder(
        q: crate::video::Quality,
        w: u32,
        h: u32,
        qindex: u32,
        path: Encoding,
    ) -> Option<Self> {
        let software = matches!(path, Encoding::Cpu);
        let api = api()?;
        let kind = q.codec;
        if !kind.supports(q.color) {
            return None;
        }
        let handle = if let Encoding::Preferred(choice) = path {
            unsafe {
                (api.preferred_encoder?)(
                    choice as u32,
                    kind as u32,
                    w,
                    h,
                    q.fps,
                    qindex,
                    q.color as u32,
                )
            }
        } else if matches!(path, Encoding::Vendor) {
            unsafe { (api.vendor_encoder?)(kind as u32, w, h, q.fps, qindex, q.color as u32) }
        } else if software {
            if kind != VideoCodec::Av1 || q.fps > 30 || cpu_rates(w, h, q.color) == 0 {
                return None;
            }
            unsafe { (api.cpu_encoder?)(w, h, q.fps, qindex, q.color as u32) }
        } else if kind == VideoCodec::Av1 {
            unsafe { (api.encoder)(w, h, q.fps, qindex, q.color as u32) }
        } else {
            unsafe { (api.h26x_encoder?)(kind as u32, w, h, q.fps, qindex, q.color as u32) }
        };
        (!handle.is_null()).then(|| Self {
            kind,
            software: software || matches!(kind, VideoCodec::Vp8 | VideoCodec::Vp9),
            alarm: Alarm::new(),
            api,
            handle,
            size: (w, h),
        })
    }
    pub fn decoder() -> Option<Self> {
        Self::open_decoder(false)
    }
    pub fn decoder_for(kind: VideoCodec) -> Option<Self> {
        if kind == VideoCodec::Av1 {
            return Self::decoder();
        }
        let api = api()?;
        let handle = unsafe { (api.h26x_decoder?)(kind as u32) };
        (!handle.is_null()).then(|| Self {
            kind,
            software: false,
            alarm: Alarm::new(),
            api,
            handle,
            size: (0, 0),
        })
    }
    fn open_decoder(software: bool) -> Option<Self> {
        let api = api()?;
        let open = if software {
            api.cpu_decoder?
        } else {
            api.decoder
        };
        let handle = unsafe { open() };
        (!handle.is_null()).then(|| Self {
            kind: VideoCodec::Av1,
            software,
            alarm: Alarm::new(),
            api,
            handle,
            size: (0, 0),
        })
    }
    pub fn request_hdr(&mut self, enabled: bool) {
        debug_assert_eq!(self.size.0, 0);
        if self.size.0 == 0 {
            unsafe {
                (self.api.request_hdr)(self.handle, u32::from(enabled));
            }
        }
    }
    pub fn arm(&self) -> Result<()> {
        if self.alarm.armed.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let ptr = Arc::into_raw(self.alarm.clone()).cast_mut().cast();
        if unsafe { (self.api.arm)(self.handle, i32::from(self.size.0 == 0), completed, ptr) } == 0
        {
            completed(ptr);
            bail!("Nelze nastavit událost DirectX 12.");
        }
        Ok(())
    }
    pub fn push(&mut self, frame: &Pixels, force: bool) -> Result<bool> {
        ensure!(self.size.0 != 0 && self.size == (frame.width, frame.height));
        let rc = unsafe { (self.api.push)(self.handle, frame.raw, force.into()) };
        ensure!(
            rc >= 0,
            "Odeslání snímku do enkodéru {} selhalo.",
            self.kind.label()
        );
        Ok(rc == 1)
    }
    pub fn pop(&mut self, color: Color, seq: u32) -> Result<Option<Vec<u8>>> {
        let (w, h) = self.size;
        let mut data = ptr::null();
        let mut key = 0;
        let len = unsafe { (self.api.pop)(self.handle, &mut data, &mut key) };
        if len == 0 {
            return Ok(None);
        }
        // Empty means retry this same input at a higher AV1 qindex. Never send
        // a delta referencing a reconstruction that did not fit the wire.
        if len > (crate::net::MAX_FRAME - 9) as i32 {
            return Ok(Some(Vec::new()));
        }
        ensure!(
            len > 0 && !data.is_null(),
            "Selhalo kódování {} přes {}.",
            self.kind.label(),
            backend_label(self.backend())
        );
        // Header plus optional capture time. Avoid reallocating the entire
        // AV1 frame on the screen thread just to append eight bytes.
        let mut packet = Vec::with_capacity(len as usize + 9 + 8);
        packet.extend_from_slice(&seq.to_be_bytes());
        packet.push(self.kind.flags(color) | u8::from(key != 0));
        packet.extend_from_slice(&(w as u16).to_be_bytes());
        packet.extend_from_slice(&(h as u16).to_be_bytes());
        packet.extend_from_slice(unsafe { std::slice::from_raw_parts(data, len as usize) });
        Ok(Some(packet))
    }
    pub fn input(
        &mut self,
        data: &[u8],
        key: bool,
        [w, h]: [u32; 2],
        color: Color,
    ) -> Result<bool> {
        ensure!(self.size.0 == 0 && data.len() <= crate::net::MAX_FRAME);
        let rc = unsafe {
            (self.api.input)(
                self.handle,
                data.as_ptr(),
                data.len() as i32,
                key.into(),
                w,
                h,
                color as u32,
            )
        };
        ensure!(rc >= 0, "Neplatný snímek {}.", self.kind.label());
        Ok(rc == 1)
    }
    pub fn output(&mut self, [w, h]: [u32; 2], color: Color) -> Result<Option<Surface>> {
        let mut gpu = ptr::null_mut();
        let mut hdr = ptr::null_mut();
        let rc = unsafe { (self.api.output)(self.handle, &mut gpu, &mut hdr) };
        if rc == 0 {
            return Ok(None);
        }
        ensure!(
            rc == 1 && !gpu.is_null(),
            "Dekódování {} selhalo.",
            self.kind.label()
        );
        let mut surface = unsafe { Surface::take(gpu, w, h, (w, h)) };
        if let Some(query) = self.api.decoder_software {
            // The decoder handle stays live and is exclusively borrowed here.
            self.software = unsafe { query(self.handle) != 0 };
        }
        surface.codec = self.kind;
        surface.color = color;
        surface.hdr = (!hdr.is_null()).then(|| unsafe { ID3D12Resource::from_raw(hdr) });
        // An HDR input can be tone mapped directly to SDR. Queued frames
        // retain the display mode that was requested at submit time.
        ensure!(surface.hdr.is_none() || color == Color::Hdr10);
        Ok(Some(surface))
    }
}
pub struct Pixels {
    pub captured: Option<u64>,
    pub color: Color,
    raw: Handle,
    pub width: u32,
    pub height: u32,
}
#[cfg(test)]
impl Pixels {
    pub fn retained(&self) -> Self {
        let raw = unsafe { (api().unwrap().retain)(self.raw) };
        assert!(!raw.is_null());
        Self {
            raw,
            captured: self.captured,
            color: self.color,
            width: self.width,
            height: self.height,
        }
    }
}
// SAFETY: the capture fence travels with the picture across threads.
// The C++ pool cannot reuse this texture while this reference exists.
unsafe impl Send for Pixels {}
impl Drop for Pixels {
    fn drop(&mut self) {
        unsafe { (api().unwrap().drop_frame)(self.raw) }
    }
}
#[derive(Default)]
pub struct Filter {
    effect: u32,
    raw: Handle,
    size: (u32, u32, u32, u32, Color),
}
// SAFETY: the WGC callback serializes all operations on this object.
unsafe impl Send for Filter {}
impl Drop for Filter {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { (api().unwrap().drop_capture)(self.raw) }
        }
    }
}
impl Filter {
    pub fn process(
        &mut self,
        frame: &windows_capture::frame::Frame,
        w: u32,
        h: u32,
        preview: bool,
        color: Color,
        effect: u32,
    ) -> Result<(Option<Pixels>, Option<Surface>)> {
        self.effect = effect;
        use windows_core::Interface;
        self.run(
            frame.as_raw_texture().as_raw(),
            (frame.width(), frame.height()),
            w,
            h,
            preview,
            color,
        )
    }
    fn run(
        &mut self,
        tex: Handle,
        source: (u32, u32),
        w: u32,
        h: u32,
        preview: bool,
        color: Color,
    ) -> Result<(Option<Pixels>, Option<Surface>)> {
        let api = api().ok_or_else(|| anyhow::anyhow!("Chybí knihovna videa"))?;
        let (sw, sh) = source;
        let size = (sw, sh, w, h, color);
        if self.size != size || self.raw.is_null() {
            *self = Self {
                raw: unsafe { (api.capture)(tex, w, h, color as u32) },
                effect: self.effect,
                size,
            };
            ensure!(!self.raw.is_null(), "Nelze sdílet texturu s DirectX 12.");
        }
        let (tw, th) = if preview {
            thumbnail_size(sw, sh)
        } else {
            (0, 0)
        };
        let mut image = ptr::null_mut();
        let mut busy = 0;
        if let Some(set) = api.effect {
            unsafe { set(self.raw, self.effect) }
        } else {
            ensure!(
                self.effect == 0,
                "Filtry vyžadují aktualizaci BitWave.Media.dll."
            );
        }
        let raw = unsafe { (api.frame)(self.raw, tex, tw, th, &mut image, &mut busy) };
        let surface = (!image.is_null()).then(|| unsafe { Surface::take(image, tw, th, source) });
        let pixels = (!raw.is_null()).then(|| Pixels {
            captured: None,
            color,
            raw,
            width: w,
            height: h,
        });
        if busy == 0 && pixels.is_none() && surface.is_none() {
            bail!("GPU neposkytlo snímek.")
        }
        Ok((pixels, surface))
    }
}
fn thumbnail_size(w: u32, h: u32) -> (u32, u32) {
    let scale = (640. / w as f64).min(360. / h as f64).min(1.);
    (
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
}
#[cfg(test)]
pub fn sample(w: u32, h: u32) -> Pixels {
    sample_color(w, h, Color::Sdr8)
}
#[cfg(test)]
pub fn sample_color(w: u32, h: u32, color: Color) -> Pixels {
    Filter::default()
        .run(ptr::null_mut(), (w, h), w, h, false, color)
        .unwrap()
        .0
        .unwrap()
}
#[test]
fn preview_sizes() {
    assert_eq!(thumbnail_size(600, 1200), (180, 360));
    assert_eq!(thumbnail_size(3840, 2160), (640, 360));
}

#[cfg(test)]
pub fn noise(color: Color) -> Pixels {
    let raw = unsafe { (api().unwrap().noise)(color as u32) };
    assert!(!raw.is_null());
    Pixels {
        captured: None,
        raw,
        width: 3840,
        height: 2160,
        color,
    }
}

#[test]
#[ignore = "4K HDR lazy output, compositor mode changes and GPU event reuse"]
fn hardware_av1_hdr_demand() -> Result<()> {
    use crate::video::{Compressor, Quality};
    use std::time::{Duration, Instant};
    let color = Color::Hdr10;
    let input = sample_color(3840, 2160, color);
    let mut enc = Compressor::new(Quality {
        height: 2160,
        kbps: 45_000,
        color,
        ..Default::default()
    })?;
    let mut dec = Codec::decoder().unwrap();
    let before = stats();
    let started = Instant::now();
    for frame in 0..96 {
        let active = (16..32).contains(&frame) || (64..72).contains(&frame);
        dec.request_hdr(active);
        let packet = enc.encode(&input, frame == 0)?;
        ensure!(dec.input(&packet[9..], packet[4] & 1 != 0, [3840, 2160], color)?);
        let result = loop {
            if let Some(image) = dec.output([3840, 2160], color)? {
                break image;
            }
            ensure!(started.elapsed() < Duration::from_secs(12));
            dec.arm()?;
            thread::park_timeout(Duration::from_millis(20));
        };
        assert_eq!(result.hdr.is_some(), active);
        assert_eq!(result.color, color);
        if frame == 15 || frame == 63 || frame == 95 {
            assert_eq!(stats()[0], before[0]);
        }
    }
    let end = stats();
    println!(
        "96 HDR frames, {} SDR-only, {} created, {} released, {} new events, {} reused",
        end[3] - before[3],
        end[1] - before[1],
        end[2] - before[2],
        end[4] - before[4],
        end[5] - before[5]
    );
    assert_eq!(end[3] - before[3], 72);
    assert!(end[1] > before[1] && end[2] > before[2]);
    assert!(end[5] > before[5]);
    Ok(())
}
