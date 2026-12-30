//! Read-only Windows display discovery. All FFI queries run off the UI,
//! capture callback and encoder threads. Monitor modes are local data only.
use crate::{
    screen::Target,
    video::{Color, Quality, RATES},
};
use windows_capture::monitor::Monitor;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}
impl Mode {
    pub fn size(self) -> (u32, u32) {
        (self.width, self.height)
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
struct Raw {
    current: Mode,
    primary: u32,
    hdr: u32,
    milli_hz: u32,
}
unsafe extern "C" {
    fn bw_display_modes(
        monitor: *mut std::ffi::c_void,
        out: *mut Raw,
        list: *mut Mode,
        capacity: u32,
    ) -> i32;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hdr {
    #[default]
    Unknown,
    Unsupported,
    Off,
    Active,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub milli_hz: u32,
    pub hdr: Hdr,
}
impl Limits {
    pub fn hdr_possible(self) -> bool {
        matches!(self.hdr, Hdr::Active | Hdr::Unknown)
    }

    pub fn supports_rate(self, fps: u32) -> bool {
        // 59.94 Hz (or a legacy integer 59) is a 60 FPS source.
        self.milli_hz <= 1000 || fps == RATES[0] || fps * 1000 <= self.milli_hz + 1000
    }

    pub fn apply(self, mut q: Quality) -> Quality {
        if q.color == Color::Hdr10 && !self.hdr_possible() {
            q.color = Color::Sdr10;
        }
        if !self.supports_rate(q.fps) {
            q.fps = RATES
                .into_iter()
                .rev()
                .find(|&v| self.supports_rate(v))
                .unwrap_or(RATES[0]);
        }
        q
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Display {
    pub current: Mode,
    pub primary: bool,
    pub limits: Limits,
    pub modes: Vec<Mode>,
}

impl Display {
    pub fn read(target: Target, enumerate: bool) -> Option<Self> {
        let monitor = match target {
            Target::Display(m) => m,
            Target::Window(window, _) => window.monitor()?,
            // When there is no selection, retain the previous settings convention.
            Target::Unavailable => Monitor::enumerate().ok()?.into_iter().max_by_key(|m| {
                (
                    m.height().unwrap_or_default(),
                    m.width().unwrap_or_default(),
                )
            })?,
        };
        let mut raw = Raw::default();
        let mut modes = if enumerate {
            vec![Mode::default(); 512]
        } else {
            Vec::new()
        };
        // SAFETY: the C++ bridge borrows the HMONITOR only during this call.
        // Raw and Mode are repr(C), and capacity is the writable element count.
        let n = unsafe {
            bw_display_modes(
                monitor.as_raw_hmonitor(),
                &mut raw,
                modes.as_mut_ptr(),
                modes.len() as u32,
            )
        };
        if n < 0 || raw.current.width == 0 || raw.current.height == 0 {
            return None;
        }
        modes.truncate(n as usize);
        modes.sort_unstable_by_key(|m| (m.height, m.width));
        let hdr = match raw.hdr {
            1 => Hdr::Unsupported,
            2 => Hdr::Off,
            3 => Hdr::Active,
            _ => Hdr::Unknown,
        };
        let milli_hz = if raw.milli_hz != 0 {
            raw.milli_hz
        } else if (2..=1000).contains(&raw.current.hz) {
            raw.current.hz * 1000
        } else {
            0
        };
        Some(Self {
            current: raw.current,
            primary: raw.primary != 0,
            limits: Limits { milli_hz, hdr },
            modes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_limit_preserves_preference_and_distinguishes_hdr_from_ten_bit() {
        let q = Quality {
            color: Color::Hdr10,
            ..Default::default()
        };
        for (rate, fps) in [
            (0, 60),
            (23976, 24),
            (30000, 30),
            (50000, 45),
            (59000, 60),
            (59940, 60),
            (144000, 60),
        ] {
            let limits = Limits {
                milli_hz: rate,
                hdr: Hdr::Off,
            };
            let actual = limits.apply(q);
            assert_eq!(actual.fps, fps);
            assert_eq!(actual.color, Color::Sdr10);
        }
        assert_eq!(Limits::default().apply(q), q);
        assert_eq!(
            Limits {
                milli_hz: 60000,
                hdr: Hdr::Active
            }
            .apply(q),
            q
        );
        assert!(
            !Limits {
                hdr: Hdr::Unsupported,
                ..Default::default()
            }
            .hdr_possible()
        );
        assert_eq!(size_of::<Raw>(), 24);
        assert_eq!(size_of::<Mode>(), 12);
    }
}
