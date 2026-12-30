//! Desktop-wide video preferences. A running stream always keeps its own
//! negotiated format and its original user-selected ceiling.
use std::sync::atomic::{AtomicU8, Ordering};
pub(crate) static PREPARE_ENCODER: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Profile {
    #[default]
    Auto,
    Desktop,
    Gaming,
    Cinema,
    Economy,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Priority {
    #[default]
    Fixed,
    Smooth,
    Resolution,
}

static POLICY: AtomicU8 = AtomicU8::new(0);

impl Profile {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Desktop,
        Self::Gaming,
        Self::Cinema,
        Self::Economy,
    ];
    pub fn configure(self, priority: Priority) {
        POLICY.store(self as u8 | ((priority as u8) << 4), Ordering::Relaxed);
    }
}
impl Priority {
    pub const ALL: [Self; 3] = [Self::Fixed, Self::Smooth, Self::Resolution];
}
pub fn profile() -> Profile {
    Profile::ALL[(POLICY.load(Ordering::Relaxed) & 0x0f) as usize]
}
pub fn priority() -> Priority {
    Priority::ALL[(POLICY.load(Ordering::Relaxed) >> 4) as usize]
}
