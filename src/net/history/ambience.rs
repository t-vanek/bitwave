//! Private per-room preferences and ambience, separate from transferable backups and the room index.
use super::*;
use crate::audio::Soundscape;
use archive::Hash;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::Arc;

const FORMAT: &[u8] = b"BitWave/ambience/1\0";

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Inherit,
    Custom,
    Quiet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub mode: Mode,
    pub track: Soundscape,
    pub volume: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            mode: Mode::Inherit,
            track: Soundscape::Drift,
            volume: 28,
        }
    }
}
impl Choice {
    pub fn resolve(self, default: Self) -> Self {
        if self.mode == Mode::Inherit {
            default
        } else {
            self
        }
    }
}
const PERSONAL: &[u8] = b"BitWave/ambience/2\0";

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Midnight,
    Ocean,
    Plum,
    Graphite,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pattern {
    #[default]
    Plain,
    Lines,
    Dots,
    Lattice,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Mint,
    Blue,
    Amber,
    Rose,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Messages {
    #[default]
    All,
    Mentions,
    None,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Chime {
    #[default]
    Message,
    Join,
    Connect,
    Listen,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notices {
    pub messages: Option<Messages>,
    pub visuals: Option<bool>,
    pub previews: Option<bool>,
    pub presence: Option<bool>,
    pub presence_sound: Option<bool>,
    pub message_sound: Option<bool>,
    pub chime: Option<Chime>,
    pub volume: Option<u8>,
    pub ring: Option<bool>,
    pub share: Option<bool>,
    pub muted_until: u64,
}
impl Notices {
    pub fn muted(self) -> bool {
        self.muted_until > chrono::Utc::now().timestamp().max(0) as u64
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Personal {
    pub viewer_width: Option<u16>,
    pub ignore_style: bool,
    pub quiet_pack: bool,
    pub theme: Option<Theme>,
    pub pattern: Option<Pattern>,
    pub opacity: Option<u8>,
    pub auto_pip: Option<bool>,
    pub auto_listen: Option<bool>,
    pub accent: Option<Accent>,
    pub intensity: Option<u8>,
    pub compact: Option<bool>,
    pub reduced_motion: Option<bool>,
    pub notices: Notices,
    pub audio: crate::audio::RoomAudio,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub kbps: Option<u32>,
    pub color: Option<crate::video::Color>,
    pub codec: Option<crate::video::VideoCodec>,
    #[serde(default)]
    pub encoder: Option<crate::video::EncoderChoice>,
    pub adaptive: Option<bool>,
    pub rate_mode: Option<crate::metrics::RateMode>,
}
impl Personal {
    pub fn mode_override(self) -> Option<crate::metrics::RateMode> {
        match self.adaptive {
            Some(false) => Some(crate::metrics::RateMode::Manual),
            Some(true) => Some(self.rate_mode.unwrap_or_default()),
            None => self.rate_mode,
        }
    }
    pub fn set_mode_override(&mut self, mode: Option<crate::metrics::RateMode>) {
        self.adaptive = mode.map(|v| v != crate::metrics::RateMode::Manual);
        self.rate_mode = mode.filter(|v| *v != crate::metrics::RateMode::Manual);
    }
    pub fn quality(self, mut base: crate::video::Quality) -> crate::video::Quality {
        base.height = self.height.unwrap_or(base.height);
        base.fps = self.fps.unwrap_or(base.fps);
        base.kbps = self.kbps.unwrap_or(base.kbps);
        base.color = self.color.unwrap_or(base.color);
        base.codec = self.codec.unwrap_or(base.codec);
        base.encoder = self.encoder.unwrap_or(base.encoder);
        if let Some(mode) = self.mode_override() {
            base.set_mode(mode);
        }
        base
    }
    fn valid(self) -> bool {
        self.quality(Default::default()).validate().is_ok()
            && self.audio.microphone.unwrap_or(0) <= 200
            && [
                self.audio.volume,
                self.notices.volume,
                self.intensity,
                self.opacity,
            ]
            .into_iter()
            .flatten()
            .all(|n| n <= 100)
    }
}
// Keep the v2 JSON object layout intact. Older files lack the optional
// image. Personal remains a small Copy value for the audio and rendering paths.
#[derive(Clone, Default, Serialize, Deserialize)]
struct StoredRoom {
    #[serde(flatten)]
    personal: Personal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<RoomImage>,
}

#[derive(Clone)]
struct RoomImage(Arc<[u8]>);

impl Serialize for RoomImage {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(&self.0))
    }
}
impl<'de> Deserialize<'de> for RoomImage {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        use serde::de::Error;
        let encoded = String::deserialize(deserializer)?;
        let len = crate::picture::AVATAR_BYTES;
        if encoded.len() != len.div_ceil(3) * 4 {
            return Err(D::Error::custom("Neplatná velikost ikony místnosti."));
        }
        let bytes = STANDARD.decode(encoded).map_err(D::Error::custom)?;
        if bytes.len() != len {
            return Err(D::Error::custom("Neplatný obrázek místnosti."));
        }
        Ok(Self(bytes.into()))
    }
}

type StoredPreferences = (Vec<(Hash, Choice)>, Vec<(Hash, StoredRoom)>);
type Choices = BTreeMap<Hash, Choice>;
type Overrides = BTreeMap<Hash, StoredRoom>;
#[derive(Default)]
pub struct Ambiences {
    rooms: Choices,
    personal: Overrides,
    path: Option<PathBuf>,
    dirty: bool,
    pub error: Option<String>,
}
impl Ambiences {
    pub(super) fn open(path: PathBuf) -> Self {
        match Self::read(&path) {
            Ok((rooms, personal)) => Self {
                rooms,
                personal,
                path: Some(path),
                ..Self::default()
            },
            Err(_) => Self {
                error: Some(
                    "Osobní nastavení místností nelze načíst. Původní soubor zůstal zachovaný."
                        .into(),
                ),
                ..Self::default()
            },
        }
    }
    fn read(path: &Path) -> Result<(Choices, Overrides)> {
        if !path.try_exists()? {
            return Ok(Default::default());
        }
        ensure!(path.metadata()?.len() <= MAX_INDEX as u64);
        let plain = protect(&std::fs::read(path)?, false)?;
        if let Some(data) = plain.strip_prefix(PERSONAL) {
            let (choices, personal): StoredPreferences = serde_json::from_slice(data)?;
            ensure!(
                choices.iter().all(|(_, c)| c.volume <= 100)
                    && personal.iter().all(|(_, p)| p.personal.valid())
            );
            return Ok((
                choices.into_iter().collect(),
                personal.into_iter().collect(),
            ));
        }
        let data = plain
            .strip_prefix(FORMAT)
            .context("Neznámý formát zvukových pozadí.")?;
        let (rooms, tail) = postcard::take_from_bytes::<BTreeMap<Hash, Choice>>(data)?;
        ensure!(tail.is_empty() && rooms.values().all(|c| c.volume <= 100));
        Ok((rooms, Overrides::new()))
    }
    pub fn personal(&self, room: Hash) -> Personal {
        self.personal
            .get(&room)
            .map(|p| p.personal)
            .unwrap_or_default()
    }
    pub fn room_image(&self, room: Hash) -> Option<&Arc<[u8]>> {
        self.personal
            .get(&room)?
            .image
            .as_ref()
            .map(|image| &image.0)
    }
    pub fn save_personal(
        &mut self,
        room: Hash,
        prefs: Personal,
        choice: Choice,
        image_change: Option<&[u8]>,
    ) -> Result<()> {
        ensure!(
            prefs.valid() && choice.volume <= 100,
            "Neplatné nastavení místnosti."
        );
        ensure!(self.path.is_some(), "Úložiště nastavení není dostupné.");
        let mut next = self.personal.clone();
        let mut choices = self.rooms.clone();
        let image = match image_change {
            None => self.room_image(room).cloned().map(RoomImage),
            Some([]) => None,
            Some(pixels) => {
                ensure!(
                    pixels.len() == crate::picture::AVATAR_BYTES,
                    "Neplatný obrázek místnosti."
                );
                Some(RoomImage(Arc::from(pixels)))
            }
        };
        if prefs == Personal::default() && image.is_none() {
            next.remove(&room);
        } else {
            next.insert(
                room,
                StoredRoom {
                    personal: prefs,
                    image,
                },
            );
        }
        if choice.mode == Mode::Inherit {
            choices.remove(&room);
        } else {
            choices.insert(room, choice);
        }
        self.write(&choices, &next)?;
        self.personal = next;
        self.rooms = choices;
        self.dirty = false;
        self.error = None;
        Ok(())
    }
    fn write(&self, rooms: &Choices, personal: &Overrides) -> Result<()> {
        let path = self.path.as_deref().context("Chybí úložiště místností.")?;
        let mut plain = PERSONAL.to_vec();
        serde_json::to_writer(
            &mut plain,
            &(
                rooms.iter().collect::<Vec<_>>(),
                personal.iter().collect::<Vec<_>>(),
            ),
        )?;
        let data = protect(&plain, true)?;
        ensure!(
            data.len() <= MAX_INDEX,
            "Soubor nastavení místností je plný. Zkus odebrat obrázek jiné místnosti."
        );
        durable::atomic(path, &data)
    }
    pub fn get(&self, room: Hash) -> Option<Choice> {
        self.rooms.get(&room).copied()
    }
    pub fn change(&mut self, room: Hash, choice: Choice) {
        self.dirty |= self.rooms.insert(room, choice) != Some(choice);
    }
    pub(super) fn forget(&mut self, room: Hash) {
        self.dirty |= self.personal.remove(&room).is_some();
        self.dirty |= self.rooms.remove(&room).is_some();
        self.flush();
    }
    pub fn can_retry(&self) -> bool {
        self.path.is_some() && self.dirty
    }
    pub fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        if self.path.is_none() {
            return;
        }
        match self.write(&self.rooms, &self.personal) {
            Ok(()) => {
                self.dirty = false;
                self.error = None;
            }
            Err(_) => self.error = Some("Volbu pozadí se nepodařilo uložit.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_sound_selection_survives_rename_restart_and_forget() -> Result<()> {
        let d = tempfile::tempdir()?;
        let p = d.path().join("rooms.dpapi");
        let a = Ticket(rand::random(), Route::Dht).code()?;
        let b = Ticket(rand::random(), Route::Dht).code()?;
        let k = identity::room_id(&a).unwrap();
        let other = identity::room_id(&b).unwrap();
        let mut h = History::open(p.clone());
        h.remember(a.clone(), Some("Klub".into()), None);
        h.remember(b.clone(), Some("Klub".into()), None);
        let before = std::fs::read(&p)?;
        let choice = Choice {
            track: Soundscape::Neon,
            mode: Mode::Custom,
            volume: 19,
        };
        h.ambiences.change(k, choice);
        let quiet = Choice {
            mode: Mode::Quiet,
            ..choice
        };
        h.ambiences.change(other, quiet);
        h.ambiences.flush();
        assert_eq!(before, std::fs::read(&p)?);
        h.remember(a.clone(), Some("Přejmenováno".into()), None);
        let mut h = History::open(p.clone());
        assert_eq!(h.ambiences.get(k), Some(choice));
        assert_eq!(h.ambiences.get(other), Some(quiet));
        h.forget(nearby::room_tag(&a).unwrap());
        let h = History::open(p);
        assert!(h.ambiences.get(k).is_none());
        assert_eq!(h.ambiences.get(other), Some(quiet));
        Ok(())
    }
    #[test]
    fn migrate_legacy_choices_isolate_names_validate_and_forget() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("rooms.dpapi");
        let a = Ticket(rand::random(), Route::Dht).code()?;
        let b = Ticket(rand::random(), Route::Dht).code()?;
        let key = identity::room_id(&a).unwrap();
        let other = identity::room_id(&b).unwrap();
        let mut h = History::open(path.clone());
        for code in [&a, &b] {
            h.remember(code.clone(), Some("Klub".into()), None);
        }
        let choice = Choice {
            track: Soundscape::Brook,
            mode: Mode::Custom,
            volume: 22,
        };
        let mut legacy = FORMAT.to_vec();
        legacy.extend(postcard::to_allocvec(&Choices::from([(key, choice)]))?);
        let file = path.with_extension("ambience");
        std::fs::write(&file, protect(&legacy, true)?)?;
        let mut h = History::open(path.clone());
        assert_eq!(h.ambiences.get(key), Some(choice));
        let p = Personal {
            viewer_width: Some(386),
            theme: Some(Theme::Ocean),
            fps: Some(30),
            audio: crate::audio::RoomAudio {
                volume: Some(37),
                ..Default::default()
            },
            ..Default::default()
        };
        h.ambiences.save_personal(key, p, choice, None)?;
        let bytes = std::fs::read(&file)?;
        assert!(!bytes.windows(5).any(|s| s == b"Ocean"));
        assert!(
            h.ambiences
                .save_personal(
                    key,
                    Personal {
                        height: Some(1081),
                        ..p
                    },
                    choice,
                    None
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&file)?, bytes);
        let mut h = History::open(path.clone());
        assert_eq!(h.ambiences.personal(other), Personal::default());
        assert_eq!(h.ambiences.personal(key), p);
        assert_eq!(h.ambiences.get(key), Some(choice));
        h.forget(nearby::room_tag(&a).unwrap());
        assert_eq!(
            History::open(path).ambiences.personal(key),
            Personal::default()
        );
        Ok(())
    }
    #[test]
    fn room_image_survives_legacy_preferences_rename_and_removal() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("rooms.dpapi");
        let file = path.with_extension("ambience");
        let code = Ticket(rand::random(), Route::Dht).code()?;
        let room = identity::room_id(&code).unwrap();
        let other = [9; 32];
        let choice = Choice::default();
        let prefs = Personal {
            theme: Some(Theme::Graphite),
            ..Default::default()
        };
        let mut legacy = PERSONAL.to_vec();
        serde_json::to_writer(
            &mut legacy,
            &(Vec::<(Hash, Choice)>::new(), vec![(room, prefs)]),
        )?;
        std::fs::write(&file, protect(&legacy, true)?)?;
        let mut h = History::open(path.clone());
        h.remember(code.clone(), Some("První název".into()), None);
        assert_eq!(h.ambiences.personal(room), prefs);
        assert!(h.ambiences.room_image(room).is_none());
        let image = vec![32; crate::picture::AVATAR_BYTES];
        h.ambiences
            .save_personal(room, prefs, choice, Some(&image))?;
        let before = std::fs::read(&file)?;
        let encoded = STANDARD.encode(&image);
        assert!(!before.windows(20).any(|s| s == &encoded.as_bytes()[..20]));
        assert!(
            h.ambiences
                .save_personal(room, prefs, choice, Some(&image[..100]))
                .is_err()
        );
        assert_eq!(std::fs::read(&file)?, before);
        h.remember(code.clone(), Some("Přejmenováno".into()), None);
        h.ambiences
            .save_personal(room, Personal::default(), choice, None)?;
        let mut h = History::open(path.clone());
        assert_eq!(
            h.ambiences.room_image(room).map(|i| i.as_ref()),
            Some(image.as_slice())
        );
        assert!(h.ambiences.room_image(other).is_none());
        h.ambiences.save_personal(room, prefs, choice, Some(&[]))?;
        let mut h = History::open(path.clone());
        assert!(h.ambiences.room_image(room).is_none());
        assert_eq!(h.ambiences.personal(room), prefs);
        h.ambiences
            .save_personal(room, prefs, choice, Some(&image))?;
        h.forget(nearby::room_tag(&code).unwrap());
        assert!(History::open(path).ambiences.room_image(room).is_none());
        Ok(())
    }

    #[test]
    fn malformed_settings_leave_invitations_and_original_file_intact() -> Result<()> {
        let d = tempfile::tempdir()?;
        let p = d.path().join("rooms.dpapi");
        let code = Ticket(rand::random(), Route::Dht).code()?;
        History::open(p.clone()).remember(code.clone(), None, None);
        let file = p.with_extension("ambience");
        std::fs::write(&file, b"broken")?;
        let mut h = History::open(p);
        assert_eq!(h.entries[0].code, code);
        assert!(h.ambiences.error.is_some());
        h.ambiences.change([1; 32], Choice::default());
        h.ambiences.flush();
        assert_eq!(std::fs::read(&file)?, b"broken");
        Ok(())
    }
}
