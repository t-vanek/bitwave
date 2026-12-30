//! Isolated hardware tests. Invoke once per adapter in a dedicated child
//! process only. Neither the desktop nor the inspector's renderer is rebound.
use super::{Codec, Color, Encoding, Filter, api, rates, unbind};
use crate::video::{Quality, RATES, VideoCodec};
use anyhow::{Context, Result, ensure};
use std::{
    ptr, thread,
    time::{Duration, Instant},
};
use windows58::{
    Win32::Graphics::{
        Direct3D::D3D_FEATURE_LEVEL_11_0,
        Direct3D12::{D3D12CreateDevice, ID3D12CommandQueue, ID3D12Device},
        Dxgi::{
            CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, IDXGIDevice,
            IDXGIFactory1,
        },
    },
    core::Interface,
};

fn until<T>(mut f: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(result) = f()? {
            return Ok(result);
        }
        ensure!(Instant::now() < deadline, "GPU neodpověděla do 5 s");
        thread::sleep(Duration::from_millis(2));
    }
}

fn loopback(w: u32, h: u32, color: Color, fps: u32, cpu_in: bool, cpu_out: bool) -> Result<()> {
    codec_loop(
        VideoCodec::Av1,
        w,
        h,
        color,
        fps,
        if cpu_in {
            Encoding::Cpu
        } else {
            Encoding::Auto
        },
        cpu_out,
    )
}
fn codec_loop(
    kind: VideoCodec,
    w: u32,
    h: u32,
    color: Color,
    fps: u32,
    path: Encoding,
    cpu_out: bool,
) -> Result<()> {
    let cpu_in = matches!(path, Encoding::Cpu);
    let vendor = matches!(path, Encoding::Vendor);
    let quality = Quality {
        codec: kind,
        height: h,
        fps,
        color,
        ..Default::default()
    };
    // On adapters without AV1 encode exercise the application's automatic
    // fallback. Force software only when hardware would win the selection.
    let mut enc = if cpu_in && rates(w, h, color, true) == 0 {
        Codec::encoder(quality, w, h, 96)
    } else {
        Codec::open_encoder(quality, w, h, 96, path)
    }
    .context("inicializace enkodéru")?;
    ensure!(
        enc.software == (cpu_in || matches!(kind, VideoCodec::Vp8 | VideoCodec::Vp9)),
        "nesprávný výběr enkodéru"
    );
    let mut dec = if cpu_out {
        Codec::open_decoder(true)
    } else {
        Codec::decoder_for(kind)
    }
    .context("inicializace dekodéru")?;
    let mut source = Filter::default();
    let mut delta = false;
    for seq in 0..4 {
        let input = until(|| Ok(source.run(ptr::null_mut(), (w, h), w, h, false, color)?.0))?;
        ensure!(
            enc.push(&input, seq == 0 || (vendor && seq == 3))?,
            "fronta enkodéru"
        );
        let packet = until(|| enc.pop(color, seq))?;
        ensure!(packet.len() > 9, "prázdný paket videa");
        let key = packet[4] & 1 != 0;
        ensure!(VideoCodec::parse(packet[4])? == (kind, color));
        ensure!(
            (seq != 0 && (!vendor || seq != 3)) || key,
            "chybí první klíčový snímek"
        );
        delta |= !key;
        ensure!(
            dec.input(&packet[9..], key, [w, h], color)?,
            "fronta dekodéru"
        );
        let image = until(|| dec.output([w, h], color))?;
        // SAFETY: the returned surface owns the D3D12 resource reference.
        let desc = unsafe { image.raw.GetDesc() };
        ensure!(
            desc.Width == w as u64 && desc.Height == h,
            "nesprávný rozměr výstupu"
        );
        type Pixel = unsafe extern "C" fn(super::Handle, u32, u32, *mut u8) -> i32;
        let mut pixel = [0u8; 4];
        // SAFETY: oz_pixel writes exactly one RGBA sample, while the
        // synthetic decoded surface and its device are still alive.
        unsafe {
            let read = api().unwrap()._lib.get::<Pixel>(b"oz_pixel")?;
            ensure!(
                read(image.raw.as_raw(), 16, 16, pixel.as_mut_ptr()) == 1,
                "čtení vzorku"
            );
        }
        let [r, g, b, _] = pixel;
        let matches = if color == Color::Hdr10 {
            r > 245 && g > 245 && b > 245
        } else {
            r.abs_diff(120) < 20 && g < 20 && b < 20
        };
        ensure!(matches, "neočekávaná barva RGB {r}/{g}/{b}");
    }
    if matches!(kind, VideoCodec::Vp8 | VideoCodec::Vp9) {
        println!(
            "{} · kódování CPU · dekódování {}",
            kind.label(),
            if dec.software { "CPU" } else { "D3D12VA" }
        );
    }
    println!(
        "{} · enkodér {}",
        kind.label(),
        super::backend_label(enc.backend())
    );
    ensure!(delta, "bez navazujícího snímku");
    Ok(())
}

type Probe = unsafe extern "C" fn(u32, u32, u32, u32, *mut u8, u32) -> i32;

#[test]
#[ignore = "VPx screen sharing on a D3D12 adapter"]
fn vpx_pixels() -> Result<()> {
    for kind in [VideoCodec::Vp8, VideoCodec::Vp9] {
        codec_loop(kind, 1920, 1080, Color::Sdr8, 30, Encoding::Auto, false)?;
    }
    Ok(())
}

#[test]
#[ignore = "Requires native GPU encoder and matching hardware decoder"]
fn native_vendor_roundtrip() {
    let mut failed = Vec::new();
    for kind in [VideoCodec::Av1, VideoCodec::H264, VideoCodec::Hevc] {
        for color in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
            if kind.supports(color) {
                for (w, h, fps) in [(1920, 1080, 30), (3840, 2160, 60)] {
                    let r = codec_loop(kind, w, h, color, fps, Encoding::Vendor, false);
                    println!("{kind:?} {color:?} {h}p{fps} {r:?}");
                    if r.is_err() {
                        failed.push((kind, color, h));
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

fn matrix() -> Result<()> {
    let api = api().context("Chybí knihovna videa.")?;
    type Query = unsafe extern "C" fn(*mut u8, u32) -> i32;
    let mut caps = [0u8; 512];
    // SAFETY: the DLL borrows the buffer for one bounded synchronous call.
    unsafe {
        let query = api._lib.get::<Query>(b"bw_caps963")?;
        if query(caps.as_mut_ptr(), caps.len() as u32) == 1 {
            println!(
                "{}",
                std::ffi::CStr::from_bytes_until_nul(&caps)?.to_string_lossy()
            );
        }
    }
    // SAFETY: the DLL stays loaded for this process. The export only writes
    // within the supplied byte buffer during the synchronous call.
    let probe = unsafe { *api._lib.get::<Probe>(b"bw_probe963")? };
    let mut baseline = false;
    let mut tested = 0;
    let mut failed = 0;
    let mut details = String::new();
    let mut first_error = String::new();
    for (w, h) in [(1920, 1080), (1280, 720), (2560, 1440), (3840, 2160)] {
        for color in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
            let mut mask = 0u8;
            for (i, fps) in RATES.into_iter().enumerate() {
                let mut buf = [0u8; 2048];
                let ok =
                    unsafe { probe(w, h, fps, color as u32, buf.as_mut_ptr(), buf.len() as u32) };
                let log = String::from_utf8_lossy(
                    &buf[..buf.iter().position(|&b| b == 0).unwrap_or(buf.len())],
                );
                if h == 1080 && color == Color::Sdr8 && fps == 30 {
                    details = log.trim().to_owned();
                    baseline = ok == 1;
                }
                if ok == 1 {
                    mask |= 1 << i;
                } else if first_error.is_empty() {
                    first_error = format!("{w}×{h} {} {fps} FPS · {}", color.label(), log.trim());
                }
            }
            let dec = rates(w, h, color, false);
            println!("{w}×{h} · {} · enc={mask:02X} dec={dec:02X}", color.label());
            let fps = if h == 1080 { 30 } else { 60 };
            let bit = if fps == 30 { 4 } else { 16 };
            if (h == 1080 || h == 2160) && (mask & dec & bit) != 0 {
                tested += 1;
                let result = loopback(w, h, color, fps, false, false);
                if result.is_err() {
                    failed += 1;
                }
                println!(
                    "  Obraz → AV1 → obraz · {fps} FPS · {}",
                    match result {
                        Ok(()) => "OK (4 snímky, rozměry a barvy)".to_owned(),
                        Err(e) => format!("CHYBA · {e}"),
                    }
                );
            }
        }
    }
    if !details.is_empty() {
        println!("1080p SDR8 30 FPS · {details}");
    }
    if !first_error.is_empty() {
        println!("První odmítnutý režim · {first_error}");
    }
    println!("Obrazové testy AV1 na GPU · provedeno {tested} · chyb {failed}");
    let hw_dec = rates(1920, 1080, Color::Sdr8, false) & 4 != 0;
    for (send, recv) in [(true, true), (true, false), (false, true)] {
        if (!send && !baseline) || (!recv && !hw_dec) {
            continue;
        }
        let result = loopback(1920, 1080, Color::Sdr8, 30, send, recv);
        tested += 1;
        if result.is_err() {
            failed += 1
        }
        println!(
            "1080p SDR8 30 FPS · {} → {} · {}",
            if send { "CPU" } else { "GPU" },
            if recv { "CPU" } else { "GPU" },
            match result {
                Ok(()) => "OK (4 snímky, rozměry a barvy)".into(),
                Err(e) => format!("CHYBA · {e}"),
            }
        );
    }
    for kind in VideoCodec::ALL.into_iter().skip(1) {
        for color in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
            if !kind.supports(color) {
                continue;
            }
            for (w, h, fps, bit) in [(1920, 1080, 30, 4), (3840, 2160, 60, 16)] {
                let enc = super::codec_rates(kind, w, h, color, true);
                let dec = super::codec_rates(kind, w, h, color, false);
                let outcome = if enc & dec & bit == 0 {
                    "nedostupné".to_owned()
                } else {
                    tested += 1;
                    match codec_loop(kind, w, h, color, fps, Encoding::Auto, false) {
                        Ok(()) => "OK".to_owned(),
                        Err(e) => {
                            failed += 1;
                            format!("CHYBA · {e:#}")
                        }
                    }
                };
                println!(
                    "{} · {w}×{h} · {} · {fps} FPS · enc={enc:02X} dec={dec:02X} · {outcome}",
                    kind.label(),
                    color.label()
                );
            }
        }
    }
    if api.vendor_encoder.is_some() {
        for kind in [VideoCodec::Av1, VideoCodec::H264, VideoCodec::Hevc] {
            let result = codec_loop(kind, 1920, 1080, Color::Sdr8, 30, Encoding::Vendor, false);
            println!(
                "{} · nativní enkodér adaptéru · 1080p30 · {}",
                kind.label(),
                match result {
                    Ok(()) => "OK".to_owned(),
                    Err(e) => format!("nedostupné ({e:#})"),
                }
            );
        }
    }
    if !baseline {
        println!(
            "Hardwarový enkodér AV1 pro 1080p SDR8 při 30 FPS není k dispozici. Zkontroluj výsledek CPU výše."
        );
    }
    println!("Všechny obrazové testy · provedeno {tested} · chyb {failed}");
    ensure!(
        tested > 0 && failed == 0,
        "neúspěšný nebo nedostupný obrazový test"
    );
    Ok(())
}

#[test]
#[ignore = "Local CPU AV1, D3D12 synthetic frames only"]
fn cpu_av1_roundtrip() -> Result<()> {
    for (w, h) in [(640, 360), (1000, 700), (1920, 1080), (2580, 1080)] {
        loopback(w, h, Color::Sdr8, 30, true, true)?;
    }
    Ok(())
}

// Returns false only at the end of the DXGI list.
pub(crate) fn adapter(index: u32) -> Result<bool> {
    with_adapter(index, true, matrix)
}

// Keep the verified device and its queue alive for the entire job, including
// the gap between SDR and HDR. A requested benchmark must never silently
// fall back to the system default when that adapter is unavailable.
pub(super) fn with_adapter(
    index: u32,
    skip_software: bool,
    job: impl FnOnce() -> Result<()> + std::panic::UnwindSafe,
) -> Result<bool> {
    // SAFETY: Only local COM objects, with their lifetime spanning the probe
    // and all background work. The queue is created on this exact device.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let adapter = match factory.EnumAdapters1(index) {
            Ok(a) => a,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let desc = adapter.GetDesc1()?;
        let name = String::from_utf16_lossy(&desc.Description);
        println!(
            "GPU {index} · {} · PCI {:04X}:{:04X}",
            name.trim_end_matches('\0'),
            desc.VendorId,
            desc.DeviceId
        );
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            ensure!(skip_software, "Zvolený adaptér je softwarový.");
            println!("Softwarový adaptér · přeskočeno");
            return Ok(true);
        }
        if let Ok(v) = adapter.CheckInterfaceSupport(&IDXGIDevice::IID) {
            println!(
                "Ovladač DXGI · {}.{}.{}.{}",
                v >> 48,
                (v >> 32) & 65535,
                (v >> 16) & 65535,
                v & 65535
            );
        }
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
        let device = device.context("D3D12 není dostupné")?;
        let id = device.GetAdapterLuid();
        ensure!(
            id.HighPart == desc.AdapterLuid.HighPart && id.LowPart == desc.AdapterLuid.LowPart,
            "Zařízení D3D12 neodpovídá zvolenému adaptéru DXGI."
        );
        println!(
            "D3D12 · ověřený adaptér LUID {:08X}:{:08X}",
            id.HighPart, id.LowPart
        );
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&Default::default())?;
        let api = api().context("Chybí BitWave.Media.dll")?;
        ensure!(
            (api.bind)(device.as_raw(), queue.as_raw()) == 1,
            "Připojení adaptéru selhalo"
        );
        super::binding_changed();
        let result = std::panic::catch_unwind(job);
        if let Err(e) = unbind() {
            // On a stuck driver the parent terminates this disposable process.
            std::mem::forget((device, queue));
            return Err(e);
        }
        result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        Ok(true)
    }
}
