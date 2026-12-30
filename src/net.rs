use crate::room::*;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, RecvStream, SendStream, presets},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    sync::{Arc, mpsc as stdq},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::timeout,
};

const ALPN: &[u8] = b"bitwave/room/e2ee/6";
pub const MAX_FRAME: usize = 2_500_000;
pub const VOICE_BYTES: usize = 960 * 2;

// Native lock events can arrive while a modal window prevents the next UI
// update. Every capture and playback worker observes the same atomic gate.
pub(crate) fn media_blocked() -> bool {
    unsafe extern "C" {
        fn wr_media_blocked() -> i32;
    }
    // SAFETY: this reads a process-global atomic flag, without touching HWND.
    unsafe { wr_media_blocked() != 0 }
}

// Device-only temporary data. Never export these buffers to another client.
pub(crate) struct LockedDraft(Vec<u8>);
impl LockedDraft {
    pub fn protect(text: &str) -> Result<Self> {
        history::protect(text.as_bytes(), true).map(Self)
    }
    pub fn open(self) -> Result<String> {
        Ok(String::from_utf8(history::protect(&self.0, false)?)?)
    }
}
const CONTROL_MAX: usize = 64 * 1024;
type Key = [u8; 24];
type Frame = Arc<Vec<u8>>;

#[derive(Serialize, Deserialize)]
struct Ticket(Key, Route);

// First two postcard discriminants match the old Option<RelayUrl> wire format.
#[derive(Serialize, Deserialize)]
enum Route {
    Legacy,
    Relay(iroh::RelayUrl),
    Dht,
    Live,
    Public(PublicRoom),
    Protected(password::Envelope),
    Managed(Box<epoch::Access>),
    Members(Box<membership::Anchor>),
    Certified(Box<succession::Certificate>),
    // Contacts have no importable or exportable invitation.
    #[serde(skip)]
    Pair,
}
impl Ticket {
    fn direct(&self) -> bool {
        matches!(
            self.1,
            Route::Pair
                | Route::Dht
                | Route::Live
                | Route::Public(_)
                | Route::Protected(_)
                | Route::Managed(_)
                | Route::Members(_)
                | Route::Certified(_)
        )
    }
    fn live_only(&self) -> bool {
        matches!(self.1, Route::Live)
            || self.anchor().is_some_and(|a| a.live)
            || self.envelope().is_some_and(|e| e.live_only)
            || self.listing().is_some_and(|room| room.live_only)
    }
    fn listing(&self) -> Option<&PublicRoom> {
        if let Route::Public(room) = &self.1 {
            Some(room)
        } else {
            None
        }
    }
    fn code(&self) -> Result<String> {
        let prefix = if self.envelope().is_some() {
            password::LOCAL
        } else {
            self.share_prefix()
        };
        Ok(format!(
            "{prefix}{}",
            B64.encode(postcard::to_allocvec(self)?)
        ))
    }
}
pub(crate) mod autonet;
pub(crate) mod witnesses;
mod bootstrap;
pub(crate) mod content;
mod dht;
mod hybrid;
mod mapping;
mod punch;
mod security;
pub mod volunteer;

pub mod archive;
pub mod contacts;
mod continuity;
pub(crate) mod custom;
mod distribution;
pub(crate) mod durable;
pub(crate) mod epoch;
mod flow;
mod gossip;
pub mod history;
pub mod identity;
mod mesh;
pub(crate) mod membership;
pub(crate) mod succession;
pub mod nearby;
mod password;
mod public_rooms;
pub(crate) mod receipts;
pub mod social;
pub use password::{matches_locked_invite, needs_password, protected, remembered};
use public_rooms::PublicRoom;
pub use public_rooms::{RoomOptions, public_title, valid_title};

pub enum Input {
    Confirm(archive::Hash, Vec<receipts::Receipt>, bool),
    RetryPost(receipts::Revision),
    Settings(Box<custom::Edit>),
    Moderate(Box<custom::moderation::Command>),
    Membership(Box<membership::Command>),
    File(Box<crate::files::Request>, crate::files::Work),
    Social(Option<social::Profile>, social::Signal),
    Rotate(epoch::Request),
    Rename(String),
    Avatar(Vec<u8>),
    Browse(archive::Direction),
    Scan(archive::Scan),
    FileScan(archive::FileScan),
    FileSources(crate::files::Probe),
    Optimize,
    Attachment(archive::Hash),
    Change(archive::Change),
    Revoke(archive::Hash),
    #[cfg(test)]
    AgeAttachments,
    #[cfg(test)]
    SeedGraph(usize),
    #[cfg(test)]
    PruneTest(std::path::PathBuf),
    #[cfg(test)]
    DamageGraph(std::path::PathBuf),
    Do(Action),
    Forward(bool),
    #[cfg(test)]
    RouteChanged,
    #[cfg(test)]
    BlockDirect(Id, bool),
    Voice(Vec<u8>),
    Sound(Vec<u8>, u64),
    UpdatePeers(std::sync::mpsc::Sender<Vec<iroh::endpoint::Connection>>),

    #[cfg(test)]
    Stats(stdq::Sender<(usize, u64)>),
    #[cfg(test)]
    VideoBudget(Id, u64, bool),
    #[cfg(test)]
    HoldRecordingInfo(bool, stdq::Sender<()>),
    Screen(Frame),
    ScreenPair(Frame, Frame),
    Image(String, Frame),
    // Local confirmation after the signed post has been committed, not a wire message.
    DraftImage {
        text: String,
        bytes: Frame,
        reply: Option<archive::Hash>,
        done: std::sync::mpsc::Sender<Result<(), String>>,
    },
}
impl Input {
    // These are the only queue entries that can transmit local media or start
    // a device-backed stream. Leave chat, control stops and storage work alone.
    fn starts_or_carries_media(&self) -> bool {
        matches!(
            self,
            Self::File(..)
                | Self::DraftImage { .. }
                | Self::Voice(_)
                | Self::Sound(..)
                | Self::Screen(_)
                | Self::ScreenPair(..)
                | Self::Do(
                    Action::Call {
                        listening: true,
                        ..
                    } | Action::Share(true)
                        | Action::ShareWithSound
                )
        )
    }
}
pub enum Output {
    Membership(Arc<membership::View>),
    Settings(Arc<custom::Board>),
    Social(social::Profile, social::Signal),
    Rotated(String),
    Names(archive::names::Names),
    Page(Result<archive::Page, String>),
    Invite(String),
    Directory(String),
    Nat(String),
    Volunteer(String),
    LanError(String),
    PublicStatus(&'static str),

    Report(Event),
    Post(archive::Post),
    Receipt(receipts::Event),
    Evicted(Vec<archive::Hash>),
    Ledger(Box<identity::Status>),
    ChatError(String),

    Failed(String),
}
// Per-session and memory-only. Media controls must never wait behind a
// full queue of captured frames. A revision distinguishes a fresh, explicit
// request from stale state after a rejected or superseded share.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct MediaIntent {
    listening: bool,
    mic: bool,
    // Audio and recording permission belong to the same explicit request.
    share: Option<(bool, bool)>,
    recording_change: Option<(u64, u64, bool)>,
    share_revision: u64,
    locked: bool,
    lock_epoch: u64,
}

impl MediaIntent {
    // Cancel an unconfirmed request even while the old HWND is closing and
    // normal media actions are blocked. Never re-open the capture gate here.
    fn cancel_share(&mut self) -> bool {
        self.recording_change = None;
        if self.share.take().is_none() {
            return false;
        }
        self.share_revision = self.share_revision.wrapping_add(1);
        true
    }
}

#[test]
fn cancel_share_preserves_voice_and_never_opens_a_closed_gate() {
    let (intent, rx) = watch::channel(MediaIntent {
        locked: true,
        listening: true,
        share: Some((true, true)),
        share_revision: 9,
        ..Default::default()
    });
    let old = *rx.borrow();
    assert!(intent.send_if_modified(MediaIntent::cancel_share));
    let now = *rx.borrow();
    assert!(now.locked && now.listening && !now.mic);
    assert_eq!(now.share, None);
    assert_eq!(now.share_revision, old.share_revision + 1);
    assert!(!intent.send_if_modified(MediaIntent::cancel_share));
}

pub struct Session {
    media: watch::Sender<MediaIntent>,
    relays: bootstrap::Active,
    pub tx: mpsc::Sender<Input>,
    pub rx: stdq::Receiver<Output>,
    pub mixer: crate::audio::Mixer,
    pub metrics: Arc<crate::metrics::Metrics>,
    viewer: crate::video::VideoTx,
    pub latest: watch::Receiver<Option<crate::video::Preview>>,
    pub redraw: Arc<std::sync::Mutex<Option<eframe::egui::Context>>>,
    pub track: crate::app_sound::Track,
    cancel: Option<oneshot::Sender<()>>,
    done: stdq::Receiver<()>,
    stored: Option<stdq::Receiver<()>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop_network();
        // Release blocked page senders. A room with a writer must finish its
        // final checkpoint before the process exits or a backup starts.
        self.rx = stdq::channel().1;
        if let Some(stored) = self.stored.take() {
            let _ = stored.recv();
        }
        let _ = self.done.recv_timeout(Duration::from_millis(250));
    }
}

#[derive(Clone)]
struct Ui {
    pair: Option<(social::Profile, social::Profile)>,
    #[cfg(test)]
    pair_signer: Option<hybrid::Signer>,
    media: watch::Receiver<MediaIntent>,
    seeds: bootstrap::Seeds,
    persistent: bool,
    reopening: bool,
    require_member: bool,
    remember: bool,
    fallback: volunteer::Fallback,
    directory: dht::Directory,
    events: stdq::SyncSender<Output>,
    mixer: crate::audio::Mixer,
    metrics: Arc<crate::metrics::Metrics>,
    video: crate::video::VideoTx,
    track: crate::app_sound::Track,
}
type Commands = mpsc::Receiver<Input>;

impl Session {
    pub(crate) fn stop_network(&mut self) {
        if let Some(stop) = self.cancel.take() {
            let _ = stop.send(());
        }
    }

    // The watch channel has priority over the bounded capture queue. Advancing
    // the epoch also records locks that coincide with an immediate unlock.
    pub fn lock_media(&self) {
        self.media.send_modify(|m| {
            *m = MediaIntent {
                locked: true,
                lock_epoch: m.lock_epoch.wrapping_add(1),
                share_revision: m.share_revision.wrapping_add(1),
                ..Default::default()
            };
        });
        self.video_visible(false);
        self.track.clear();
        self.mixer.clear();
    }

    pub(crate) fn cancel_share(&self) {
        self.media.send_if_modified(MediaIntent::cancel_share);
    }

    pub fn unlock_media(&self) {
        self.media.send_modify(|m| m.locked = false);
    }

    pub fn action(&self, action: Action) -> bool {
        self.action_with_recording(action, false)
    }

    pub fn request_share(&self, sound: bool, recording_allowed: bool) -> bool {
        let action = if sound { Action::ShareWithSound } else { Action::Share(true) };
        self.action_with_recording(action, recording_allowed)
    }

    pub fn set_recording_allowed(&self, info: &RecordingInfo, allowed: bool) {
        self.media.send_if_modified(|intent| {
            if intent.locked || intent.share.is_none() {
                return false;
            }
            intent.recording_change = Some((info.stream, info.revision, allowed));
            true
        });
    }

    fn action_with_recording(&self, action: Action, recording_allowed: bool) -> bool {
        if self.tx.is_closed() {
            return false;
        }
        if (media_blocked() || self.media.borrow().locked) && !matches!(action, Action::Chat(_)) {
            return false;
        }
        match action {
            Action::Chat(_) => return self.tx.try_send(Input::Do(action)).is_ok(),
            Action::Call { listening, mic } => self.media.send_modify(|m| {
                m.listening = listening;
                m.mic = listening && mic;
            }),
            Action::Share(_) | Action::ShareWithSound => self.media.send_modify(|m| {
                m.recording_change = None;
                m.share_revision = m.share_revision.wrapping_add(1);
                m.share = match action {
                    Action::Share(true) => Some((false, recording_allowed)),
                    Action::ShareWithSound => Some((true, recording_allowed)),
                    _ => None,
                };
            }),
        }
        true
    }
    pub fn video_visible(&self, visible: bool) {
        let visible = visible && !self.media.borrow().locked;
        if let Some(source) = self.viewer.visible(visible) {
            self.metrics.video.request_repair(source);
        }
    }
    pub fn invitation(&self, canonical: &str) -> Result<String> {
        let ticket = parse_ticket(canonical)?;
        bootstrap::extend(&ticket, self.relays.get()).or_else(|_| ticket.share())
    }
    pub fn public_relays(&self) -> usize {
        self.relays.get().0.iter().flatten().count()
    }
    #[cfg(test)]
    pub fn start(name: String, invite: Option<String>) -> Self {
        Self::connect(name, invite, None)
    }
    #[cfg(test)]
    pub fn connect(name: String, invite: Option<String>, nearby: Option<nearby::Nearby>) -> Self {
        Self::configured(name, invite, nearby, false, false, false)
    }
    pub fn configured(
        name: String,
        invite: Option<String>,
        nearby: Option<nearby::Nearby>,
        public_network: impl Into<volunteer::Fallback>,
        remember: bool,
        options: impl Into<RoomOptions>,
    ) -> Self {
        Self::launch(
            name,
            invite,
            nearby,
            public_network,
            dht::Directory::default(),
            remember,
            options,
        )
    }
    fn launch(
        name: String,
        invite: Option<String>,
        nearby: Option<nearby::Nearby>,
        public_network: impl Into<volunteer::Fallback>,
        directory: dht::Directory,
        remember: bool,
        options: impl Into<RoomOptions>,
    ) -> Self {
        let (tx, cmd) = mpsc::channel(64);
        let (events, rx) = stdq::sync_channel(192);
        let redraw = Arc::new(std::sync::Mutex::new(None));
        let metrics = Arc::new(crate::metrics::Metrics::default());
        let (video, latest) = crate::video::player(redraw.clone(), metrics.clone());
        let track = crate::app_sound::Track::default();
        let (finish, done) = stdq::channel();
        let (storage_guard, stored) = stdq::channel();
        let mixer = crate::audio::Mixer::default();
        let relays = bootstrap::Active::default();
        let options = options.into();
        let (media, controls) = watch::channel(MediaIntent::default());
        let pair = match &options {
            RoomOptions::Pair { owner, peer, .. } => Some((*owner, *peer)),
            _ => None,
        };
        #[cfg(test)]
        let recovery_root=if remember && succession::storage(){succession::root().ok()}else{None};
        let ui = Ui {
            pair,
            #[cfg(test)]
            pair_signer: (pair.is_some()||recovery_root.is_some()).then(|| identity::profile_key().unwrap()),
            media: controls,
            seeds: bootstrap::Seeds {
                active: relays.clone(),
                ..Default::default()
            },
            persistent: remember,
            reopening: pair.is_some() || matches!(options, RoomOptions::Saved),
            require_member: nearby.is_some(),
            remember: remember && !cfg!(test),
            fallback: public_network.into(),
            directory,
            events,
            metrics: metrics.clone(),
            video: video.clone(),
            track: track.clone(),
            mixer: mixer.clone(),
        };
        let (cancel, stop) = oneshot::channel();
        std::thread::spawn(move || {
            #[cfg(test)]
            succession::test_storage(recovery_root);
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|rt| {
                    rt.block_on(async {
                        run(
                            name,
                            (invite, options),
                            nearby,
                            ui.clone(),
                            cmd,
                            stop,
                            storage_guard,
                        )
                        .await
                    })
                });
            if let Err(e) = result {
                let _ = ui.events.send(Output::Failed(format!("{e:#}")));
            }
            let _ = finish.send(());
        });
        Self {
            media,
            relays,
            tx,
            rx,
            cancel: Some(cancel),
            done,
            stored: remember.then_some(stored),
            mixer,
            viewer: video,
            latest,
            metrics,
            redraw,
            track,
        }
    }
}

/// Only classify a complete external invitation. Password envelopes still need
/// authentication at join time. Local saved credentials are never invitations.
pub fn invitation_mode(code: &str) -> Option<bool> {
    let code = code.trim();
    if code.starts_with(epoch::PREFIX) {
        epoch::invitation_mode(code)
    } else if needs_password(code) {
        password::mode(code)
    } else {
        parse_invite(code)
            .ok()
            .map(|(ticket, _)| ticket.live_only())
    }
}

#[cfg(test)]
pub(crate) fn test_home_room() -> String {
    Ticket([7; 24], Route::Dht).code().unwrap()
}

#[test]
fn home_invitation_modes() {
    for (route, mode) in [(Route::Dht, false), (Route::Live, true)] {
        let code = Ticket([42; 24], route).code().unwrap();
        assert_eq!(invitation_mode(&code), Some(mode));
        assert_eq!(invitation_mode(&code[..code.len() - 4]), None);
    }
    for code in ["", "oz5-", "bw1-test", "bw2-test", password::LOCAL] {
        assert_eq!(invitation_mode(code), None);
    }
}

pub fn live_only(code: &str) -> bool {
    if needs_password(code) {
        return password::mode(code).unwrap_or(false);
    }
    parse_ticket(code).is_ok_and(|t| t.live_only())
}
fn parse_ticket(text: &str) -> Result<Ticket> {
    if let Some(raw) = text.strip_prefix(password::LOCAL) {
        ensure!(raw.len() <= epoch::MAX_CODE);
        let bytes = B64.decode(raw)?;
        let (ticket, rest) = postcard::take_from_bytes::<Ticket>(&bytes)?;
        ensure!(rest.is_empty() && ticket.envelope().is_some());
        if let Some(a) = ticket.access() {
            a.validate(&ticket.0)?;
        }
        return Ok(ticket);
    }
    Ok(parse_invite(text)?.0)
}
fn parse_invite(text: &str) -> Result<(Ticket, volunteer::Catalog)> {
    ensure!(text.len() <= succession::MAX_CODE, "Pozvánka je příliš dlouhá.");
    let text = text.trim();
    let code = text
        .strip_prefix("oz5-")
        .or_else(|| text.strip_prefix("oz4-"))
        .context("Vlož celou pozvánku do místnosti BitWave.")?;
    let (ticket, group) = bootstrap::decode(&B64.decode(code)?)?;
    if let Some(a) = ticket.anchor() { ensure!(a.key()? == ticket.0, "Neplatná žádost o vstup."); }
    succession::verify(&ticket)?;
    ensure!(
        ticket.envelope().is_none(),
        "Použij chráněnou pozvánku bw1-."
    );
    if let Some(room) = ticket.listing() {
        ensure!(
            room.ticket()?.0 == ticket.0,
            "Nesouhlasí údaje veřejné místnosti."
        );
    }
    ensure!(
        ticket.direct() == text.starts_with("oz5-"),
        "Nesouhlasí režim místnosti."
    );
    Ok((ticket, group))
}

async fn run(
    name: String,
    (invite, options): (Option<String>, RoomOptions),
    nearby: Option<nearby::Nearby>,
    mut ui: Ui,
    cmd: Commands,
    mut stop: oneshot::Receiver<()>,
    storage_guard: stdq::Sender<()>,
) -> Result<()> {
    // This runs on the session thread before opening the mesh, DHT or archive.
    let joining = nearby.is_some() || invite.is_some();
    ensure!(ui.pair.is_none() || !joining);
    let capacity = if joining {
        RoomCapacity::default()
    } else {
        options.capacity()
    };
    ensure!(capacity.valid(), "Neplatná kapacita místnosti.");
    let (ticket, hint) = if let Some(target) = nearby {
        target.join()?
    } else if let Some(code) = invite {
        let saved = matches!(options, RoomOptions::Saved);
        let (ticket, hints) = if needs_password(&code) {
            password::unlock(&code, options)?
        } else if saved && protected(&code) {
            (parse_ticket(&code)?, volunteer::Catalog::default())
        } else {
            ensure!(
                !matches!(
                    options,
                    RoomOptions::Password { .. } | RoomOptions::Remembered(_)
                ),
                "Použij chráněnou pozvánku bw1-."
            );
            parse_invite(&code).context("Neplatná pozvánka")?
        };
        ui.require_member = ticket.listing().is_some() && !saved;
        if matches!(ui.fallback, volunteer::Fallback::Discover) {
            ui.seeds.initial = hints;
        }
        (ticket, None)
    } else {
        (options.ticket()?, None)
    };
    if !matches!(stop.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
        return Ok(());
    }
    let mut ticket = ticket;
    let opening = if joining {
        None
    } else {
        custom::create(&mut ticket)?
    };
    if ui.remember && joining && ticket.access().is_some() {
        epoch::check(&ticket)?;
        epoch::resume(&mut ticket)?;
    }
    epoch::admit(&ticket, ui.remember)?;
    let control_lock = succession::lock(&ticket)?;
    succession::resume(&mut ticket)?;
    mesh::run(
        name,
        (ticket, joining, opening, capacity),
        hint,
        ui,
        cmd,
        stop,
        (control_lock,storage_guard),
    )
    .await
}

async fn write<T: Serialize>(s: &mut SendStream, value: &T) -> Result<()> {
    let data = postcard::to_allocvec(value)?;
    ensure!(data.len() <= CONTROL_MAX);
    s.write_all(&(data.len() as u32).to_be_bytes()).await?;
    s.write_all(&data).await?;
    Ok(())
}

async fn read<T: DeserializeOwned>(s: &mut RecvStream) -> Result<T> {
    Ok(postcard::from_bytes(&read_bytes(s).await?)?)
}
async fn read_bytes(s: &mut RecvStream) -> Result<Vec<u8>> {
    let mut size = [0; 4];
    s.read_exact(&mut size).await?;
    let len = u32::from_be_bytes(size) as usize;
    ensure!(len <= CONTROL_MAX);
    let mut data = vec![0; len];
    s.read_exact(&mut data).await?;
    Ok(data)
}

// Keep media and controls independent. Never wait for an ACK per video frame.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Feedback {
    // One score per direct neighbor. No addresses, identity keys or profiles.
    costs: Vec<(Id, u16)>,
    upload: u32,
    busy: bool,
    loss: u16,
    stream: u64,
    forwarding: bool,
    prefer_tcp: bool,
}
impl Feedback {
    fn decode(tail: &[u8]) -> Option<Self> {
        let data = tail.strip_prefix(b"QOS1")?;
        if data.len() > 32 + 8 * (CAPACITY - 1) || *data.first()? as usize >= CAPACITY {
            return None;
        }
        let (report, rest) = postcard::take_from_bytes::<Self>(data).ok()?;
        (rest.is_empty() && report.loss <= 1000 && report.upload <= 1_000_000).then_some(report)
    }
}
// Separate optional extension. Older clients still get their QOS1 report.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
struct Delivery {
    stream: u64,
    sample: u64,
    millis: u16,
    frames: u16,
    bytes: u64,
}
impl Delivery {
    fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 40 {
            return None;
        }
        let (r, rest) = postcard::take_from_bytes::<Self>(bytes).ok()?;
        (rest.is_empty()
            && r.sample > 0
            && (500..=3000).contains(&r.millis)
            && r.frames <= 600
            && r.bytes >= 6 * u64::from(r.frames)
            && r.bytes <= MAX_FRAME as u64 * u64::from(r.frames))
        .then_some(r)
    }
}
// Optional companion to VRC1. A cursor only has meaning together with
// a receipt from the same authenticated viewer and sampling interval.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
struct VideoCursor {
    stream: u64,
    sample: u64,
    next: u64,
}
impl VideoCursor {
    fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 30 {
            return None;
        }
        let (r, rest) = postcard::take_from_bytes::<Self>(bytes).ok()?;
        (rest.is_empty() && r.next > 0 && r.sample > 0).then_some(r)
    }
}
enum Extension {
    RecordingReady,
    RecordingStopped(u64, u64),
    RecordingInfo(RecordingInfo),
    RecordingActivity(u64, u64, u64, RecordingAction),
    PreferCodec(crate::video::VideoCodec),
    CodecRates(crate::video::VideoCodec, [u8; 8]),
    Opus,
    TimedMedia,
    Clock(crate::metrics::clock::Pulse),
    Economy(u64),
    VideoCursor(VideoCursor),
    Delivery(Delivery),
    Receipts(Vec<receipts::Receipt>),
    Settings(Arc<custom::Record>),
    Moderation(Vec<u8>),
    Membership(Vec<u8>),
    Social(social::Signal),
    Quality(Feedback),
    Hybrid(Vec<iroh::EndpointId>),
    Avatar(Arc<archive::names::Avatar>),
    Name(String),
    Names(Vec<archive::names::Record>),
}
const RELAY_PREFIX: &[u8; 4] = b"OZR1";
const SCREEN_LIMIT: usize = 4 + MAX_FRAME + distribution::OVERHEAD;
#[derive(Default)]
struct VoicePriority {
    until: std::sync::atomic::AtomicU64,
    yields: std::sync::atomic::AtomicU64,
}
impl VoicePriority {
    fn congested(&self, now: u64) {
        self.until.store(
            now.saturating_add(120_000),
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    fn active(&self, now: u64) -> bool {
        now < self.until.load(std::sync::atomic::Ordering::Relaxed)
    }
}
struct Link<T> {
    voice_priority: Arc<VoicePriority>,
    audio: content::AudioSender,
    history: Arc<content::History>,
    ctrl: mpsc::Sender<(T, Option<Extension>)>,
    // Only local captures carry a lock epoch. Relayed packets belong to a
    // different presenter and must not be stranded by the viewer's lock.
    video: flow::Queue,
    // Completed video-stream writes only, never file, chat or audio traffic.
    writes: Arc<flow::Writes>,
    video_written: Arc<std::sync::atomic::AtomicU64>,
    #[cfg(test)]
    budget: Arc<std::sync::Mutex<(u64, bool)>>,
    conn: Connection,
}
#[test]
fn pressure_expires_and_screen_pairs_are_guarded() {
    let priority = VoicePriority::default();
    assert!(!priority.active(10));
    priority.congested(10);
    assert!(priority.active(120_009));
    assert!(!priority.active(120_010));
    assert!(Input::ScreenPair(Default::default(), Default::default()).starts_or_carries_media());
    assert!(matches!(
        Extension::decode(b"AV93"),
        Some(Extension::TimedMedia)
    ));
    assert!(Extension::decode(b"AV93x").is_none());
    assert!(Extension::decode(b"REC1").is_none());
    assert!(Extension::decode(b"REC4").is_none());
    assert!(Extension::decode(b"RCA4").is_none());
}
impl<T> Link<T> {
    fn control(&self, msg: T) {
        self.control_with(msg, None)
    }
    fn control_with(&self, msg: T, name: Option<Extension>) {
        if self.ctrl.try_send((msg, name)).is_err() {
            self.conn.close(1u32.into(), b"slow peer");
        }
    }
    fn voice(&mut self, tag: Id, pcm: &[u8]) {
        match self.audio.packet(tag, pcm) {
            Ok(bytes) => {
                if !media_blocked() {
                    let microphone = pcm.len() == crate::audio::opus::LEGACY
                        || (pcm.len() <= crate::audio::opus::MAX
                            && pcm.first() == Some(&crate::audio::opus::VOICE));
                    let low = microphone
                        && (self.conn.datagram_send_buffer_space() < bytes.len() + 2 * 1200
                            || self.video.capacity() <= 1
                            || self.writes.load().urgent.is_some());
                    let failed = self.conn.send_datagram(bytes.into()).is_err();
                    if microphone && (low || failed) {
                        self.voice_priority
                            .congested(crate::metrics::clock::micros());
                    }
                }
            }
            Err(_) => self.conn.close(35u32.into(), b"audio encryption"),
        }
    }
}

fn link<T: Serialize + Send + Sync + 'static>(
    conn: Connection,
    mut stream: SendStream,
    mut keys: content::Send,
    media: watch::Receiver<MediaIntent>,
) -> Link<T> {
    let (ctrl, mut messages) = mpsc::channel::<(T, Option<Extension>)>(64);
    let (video, mut frames) = flow::Queue::channel();
    let c = conn.clone();
    tokio::spawn(async move {
        while let Some((msg, extra)) = messages.recv().await {
            let encoded = match extra {
                Some(Extension::PreferCodec(kind)) => postcard::to_allocvec(&(msg, *b"VCP1", kind)),
                Some(Extension::CodecRates(kind, rates)) => {
                    postcard::to_allocvec(&(msg, *b"VCR1", kind, rates))
                }
                Some(Extension::RecordingReady) => postcard::to_allocvec(&(msg, *b"RCR4")),
                Some(Extension::RecordingStopped(stream, revision)) =>
                    postcard::to_allocvec(&(msg, *b"RCS4", stream, revision)),
                Some(Extension::RecordingInfo(info)) => postcard::to_allocvec(&(msg, *b"REC4", info)),
                Some(Extension::RecordingActivity(stream, revision, turn, action)) => {
                    postcard::to_allocvec(&(msg, *b"RCA4", stream, revision, turn, action))
                }
                Some(Extension::Opus) => postcard::to_allocvec(&(msg, *b"OPU1")),
                Some(Extension::TimedMedia) => postcard::to_allocvec(&(msg, *b"AV93")),
                Some(Extension::Membership(payload))=>{
                    let mut bytes=postcard::to_allocvec(&(msg,*b"MBR1")).unwrap();
                    bytes.extend(payload);
                    Ok(bytes)
                }
                Some(Extension::Moderation(payload)) => {
                    let mut bytes=postcard::to_allocvec(&(msg,*b"MOD1")).unwrap();
                    bytes.extend(payload);
                    Ok(bytes)
                }
                Some(Extension::Clock(pulse)) => postcard::to_allocvec(&(msg, *b"CLK1", pulse)),
                Some(Extension::Settings(record)) => {
                    postcard::to_allocvec(&(msg, *b"RMS1", record.as_ref()))
                }
                Some(Extension::Receipts(items)) => postcard::to_allocvec(&(msg, *b"ACK1", items)),
                Some(Extension::Social(signal)) => postcard::to_allocvec(&(msg, *b"SOC1", signal)),
                Some(Extension::Economy(stream)) => {
                    postcard::to_allocvec(&(msg, *b"VLT1", stream.to_be_bytes()))
                }
                Some(Extension::VideoCursor(cursor)) => {
                    postcard::to_allocvec(&(msg, *b"VLS1", cursor))
                }
                Some(Extension::Delivery(report)) => {
                    postcard::to_allocvec(&(msg, *b"VRC1", report))
                }
                Some(Extension::Quality(report)) => postcard::to_allocvec(&(msg, *b"QOS1", report)),
                Some(Extension::Hybrid(peers)) => postcard::to_allocvec(&(msg, *b"PQ01", peers)),
                Some(Extension::Avatar(record)) => {
                    postcard::to_allocvec(&(msg, *b"AVA1", record.as_ref()))
                }
                Some(Extension::Names(records)) => postcard::to_allocvec(&(msg, *b"NAM1", records)),
                Some(Extension::Name(name)) => postcard::to_allocvec(&(msg, *b"NCK1", name)),
                None => postcard::to_allocvec(&msg),
            };
            let Ok(bytes) = encoded else {
                break;
            };
            if keys
                .control
                .write(&mut stream, bytes, CONTROL_MAX)
                .await
                .is_err()
            {
                break;
            }
        }
        c.close(0u32.into(), b"bye");
    });
    let video_written = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let written = video_written.clone();
    let writes = Arc::new(flow::Writes::default());
    let meter = writes.clone();
    let voice_priority = Arc::new(VoicePriority::default());
    let priority = voice_priority.clone();
    #[cfg(test)]
    let budget = Arc::new(std::sync::Mutex::new((0u64, false)));
    #[cfg(test)]
    let test_budget = budget.clone();
    let c = conn.clone();
    tokio::spawn(async move {
        let Ok(mut s) = c.open_uni().await else {
            return;
        };
        // Control streams outrank video, which still outranks downloads.
        let _ = s.set_priority(-2);
        while let Some((id, frame, epoch)) = frames.recv().await {
            if priority.active(crate::metrics::clock::micros()) {
                priority
                    .yields
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            meter.begin();
            #[cfg(test)]
            {
                // Historical replay caps the delay per frame. The strict
                // scenario charges all bytes, including large keyframes.
                let mut remaining = frame.len() as u64 * 8_000;
                while remaining > 0 {
                    let (kbps, strict) = *test_budget.lock().unwrap();
                    if kbps == 0 {
                        break;
                    }
                    let micros =
                        remaining
                            .div_ceil(kbps)
                            .min(if strict { 50_000 } else { 250_000 });
                    let start = tokio::time::Instant::now();
                    tokio::time::sleep(Duration::from_micros(micros)).await;
                    if !strict {
                        break;
                    }
                    remaining = remaining
                        .saturating_sub((start.elapsed().as_micros() as u64).saturating_mul(kbps));
                }
            }
            if let Some(epoch) = epoch {
                let current = *media.borrow();
                if media_blocked() || current.locked || current.lock_epoch != epoch {
                    meter.finish(0);
                    continue;
                }
            }
            let mut payload = Vec::with_capacity(4 + frame.len() + content::TAG);
            payload.extend_from_slice(&frame);
            payload.extend(id.to_be_bytes());
            if keys
                .screen
                .write(&mut s, payload, SCREEN_LIMIT)
                .await
                .is_err()
            {
                c.close(35u32.into(), b"screen stream");
                break;
            }
            meter.finish(frame.len());
            written.fetch_add(frame.len() as u64, std::sync::atomic::Ordering::Relaxed);
        }
    });
    Link {
        voice_priority,
        ctrl,
        video_written,
        writes,
        #[cfg(test)]
        budget,
        video,
        conn,
        audio: keys.audio,
        history: keys.history,
    }
}

// The optional tail has exactly one tag. Keep the same representation on
// receive and send, instead of reserving every payload in every packet.
type ControlExtra = Option<Extension>;
impl Extension {
    fn decode(tail: &[u8]) -> ControlExtra {
        let (tag, bytes) = tail.split_at_checked(4)?;
        match tag {
            b"VCP1" | b"VCR1" => {
                let (&id, tail) = bytes.split_first()?;
                let kind = match id {
                    1 => crate::video::VideoCodec::H264,
                    2 => crate::video::VideoCodec::Hevc,
                    3 => crate::video::VideoCodec::Vp8,
                    4 => crate::video::VideoCodec::Vp9,
                    _ => return None,
                };
                match tag {
                    b"VCP1" if tail.is_empty() => Some(Self::PreferCodec(kind)),
                    b"VCR1" if tail.iter().all(|r| *r <= 31) => {
                        Some(Self::CodecRates(kind, tail.try_into().ok()?))
                    }
                    _ => None,
                }
            }
            b"RCR4" if bytes.is_empty() => Some(Self::RecordingReady),
            b"RCS4" if bytes.len() <= 20 => {
                let ((stream, revision), rest) = postcard::take_from_bytes::<(u64, u64)>(bytes).ok()?;
                rest.is_empty().then_some(Self::RecordingStopped(stream, revision))
            }
            b"REC4" if bytes.len() <= 38 => {
                let (info, rest) = postcard::take_from_bytes::<RecordingInfo>(bytes).ok()?;
                (rest.is_empty() && (info.allowed || info.recorder.is_none()) && (!info.waiting || info.recorder.is_some()))
                    .then_some(Self::RecordingInfo(info))
            }
            b"RCA4" if bytes.len() <= 32 => {
                let ((stream, revision, turn, action), rest) = postcard::take_from_bytes::<(u64, u64, u64, RecordingAction)>(bytes).ok()?;
                rest.is_empty().then_some(Self::RecordingActivity(stream, revision, turn, action))
            }
            b"OPU1" if bytes.is_empty() => Some(Self::Opus),
            b"AV93" if bytes.is_empty() => Some(Self::TimedMedia),
            b"CLK1" => crate::metrics::clock::Pulse::decode(bytes).map(Self::Clock),
            b"RMS1" => custom::Record::decode(bytes).map(|r| Self::Settings(Arc::new(r))),
            b"MBR1" => Some(Self::Membership(bytes.to_vec())),
            b"MOD1" => Some(Self::Moderation(bytes.to_vec())),
            b"ACK1" => receipts::Receipt::decode(bytes).map(Self::Receipts),
            b"SOC1" => social::Signal::decode(tail).map(Self::Social),
            b"VRC1" => Delivery::decode(bytes).map(Self::Delivery),
            b"VLT1" => Some(Self::Economy(u64::from_be_bytes(bytes.try_into().ok()?))),
            b"VLS1" => VideoCursor::decode(bytes).map(Self::VideoCursor),
            b"QOS1" => Feedback::decode(tail).map(Self::Quality),
            b"NCK1" => {
                let (name, rest) = postcard::take_from_bytes::<&str>(bytes).ok()?;
                (rest.is_empty() && valid_name(name)).then(|| Self::Name(name.trim().to_owned()))
            }
            b"NAM1" => {
                if bytes.first().copied()? as usize > archive::names::BATCH {
                    return None;
                }
                let (names, rest) =
                    postcard::take_from_bytes::<Vec<archive::names::Record>>(bytes).ok()?;
                (rest.is_empty() && !names.is_empty()).then_some(Self::Names(names))
            }
            b"PQ01" => {
                if bytes.len() > 1 + 32 * (CAPACITY - 1) || usize::from(*bytes.first()?) >= CAPACITY
                {
                    return None;
                }
                let (peers, rest) =
                    postcard::take_from_bytes::<Vec<iroh::EndpointId>>(bytes).ok()?;
                rest.is_empty().then_some(Self::Hybrid(peers))
            }
            b"AVA1" => {
                let (avatar, rest) =
                    postcard::take_from_bytes::<archive::names::Avatar>(bytes).ok()?;
                rest.is_empty().then(|| Self::Avatar(Arc::new(avatar)))
            }
            _ => None,
        }
    }
}
async fn receive<T: DeserializeOwned, F: Future<Output = Result<()>>>(
    conn: &Connection,
    mut reader: RecvStream,
    mut keys: content::Receive,
    mut control: impl FnMut(T, ControlExtra) -> F,
    voice: impl Fn(Id, Vec<u8>),
    auxiliary: impl Fn(&[u8]),
    frame: impl Fn(Id, Frame),
) -> Result<()> {
    // Keep partial reads alive when data arrives on another transport.
    let controls = async {
        loop {
            let bytes = keys.control.read(&mut reader, CONTROL_MAX).await?;
            let (msg, tail) = postcard::take_from_bytes::<T>(&bytes)?;
            control(msg, Extension::decode(tail)).await?;
        }
    };
    let audio = async {
        loop {
            let bytes = conn.read_datagram().await?;
            if bytes.starts_with(RELAY_PREFIX) {
                auxiliary(&bytes);
            } else if let Some((tag, pcm)) = keys.audio.packet(&bytes) {
                voice(tag, pcm);
            }
        }
    };
    let screens = async {
        let mut s = conn.accept_uni().await?;
        loop {
            let mut data = keys.screen.read(&mut s, SCREEN_LIMIT).await?;
            ensure!(data.len() >= 4 + distribution::OVERHEAD + 6);
            let end = data.len() - 4;
            let source = Id::from_be_bytes(data[end..].try_into()?);
            data.truncate(end);
            frame(source, Arc::new(data));
        }
    };
    tokio::select! { r=controls=>r, r=audio=>r, r=screens=>r }
}
