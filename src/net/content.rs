//! Mandatory per-connection application records. The TLS exporter is fresh
//! for each handshake, including a new path after reconnect. The room secret
//! is independent of TLS. Direction and purpose select disjoint HKDF keys.
use super::*;
use ring::{aead, hkdf};
use zeroize::Zeroizing;

pub(crate) const TAG: usize = 16;
const AUDIO: u8 = 0xa1;
const PREFIX: usize = 9;
const SUITE: &aead::Algorithm = &aead::CHACHA20_POLY1305;

struct Cipher(aead::LessSafeKey, Option<witnesses::Guard>);

impl Cipher {
    fn nonce(seq: u64) -> aead::Nonce {
        let mut bytes = [0; 12];
        bytes[4..].copy_from_slice(&seq.to_be_bytes());
        aead::Nonce::assume_unique_for_key(bytes)
    }
    fn seal(&self, seq: u64, mut bytes: Vec<u8>) -> Result<Vec<u8>> {
        if let Some(q) = &self.1 {
            q.check()?;
        }
        self.0
            .seal_in_place_append_tag(Self::nonce(seq), aead::Aad::empty(), &mut bytes)
            .map_err(|_| anyhow::anyhow!("Šifrování obsahu selhalo."))?;
        Ok(bytes)
    }
    fn open(&self, seq: u64, mut bytes: Vec<u8>) -> Result<Vec<u8>> {
        if let Some(q) = &self.1 {
            q.check()?;
        }
        let n = self
            .0
            .open_in_place(Self::nonce(seq), aead::Aad::empty(), &mut bytes)
            .map_err(|_| anyhow::anyhow!("Obsah se nepodařilo ověřit."))?
            .len();
        bytes.truncate(n);
        Ok(bytes)
    }
}

// One owner per ordered QUIC stream, no cloned counters. A failed record
// terminates that stream. Its sequence number is never reused.
pub(super) struct Ordered {
    key: Cipher,
    next: u64,
}
impl Ordered {
    fn advance(&mut self) -> Result<u64> {
        let seq = self.next;
        self.next = seq.checked_add(1).context("Vyčerpáno pořadí paketů.")?;
        Ok(seq)
    }
    pub(super) async fn write(
        &mut self,
        stream: &mut SendStream,
        data: Vec<u8>,
        limit: usize,
    ) -> Result<()> {
        ensure!(data.len() <= limit);
        let seq = self.advance()?;
        let sealed = self.key.seal(seq, data)?;
        stream
            .write_all(&u32::try_from(sealed.len())?.to_be_bytes())
            .await?;
        stream.write_all(&sealed).await?;
        Ok(())
    }
    pub(super) async fn read(&mut self, stream: &mut RecvStream, limit: usize) -> Result<Vec<u8>> {
        let mut size = [0; 4];
        stream.read_exact(&mut size).await?;
        let n = u32::from_be_bytes(size) as usize;
        ensure!((TAG..=limit + TAG).contains(&n));
        let mut data = vec![0; n];
        stream.read_exact(&mut data).await?;
        let seq = self.advance()?;
        self.key.open(seq, data)
    }
}

pub(super) struct AudioSender(Ordered);
impl AudioSender {
    pub(super) fn packet(&mut self, tag: Id, pcm: &[u8]) -> Result<Vec<u8>> {
        let seq = self.0.advance()?;
        let mut data = Vec::with_capacity(4 + pcm.len() + TAG);
        data.extend(tag.to_be_bytes());
        data.extend(pcm);
        let encrypted = self.0.key.seal(seq, data)?;
        let mut out = Vec::with_capacity(PREFIX + encrypted.len());
        out.push(AUDIO);
        out.extend(seq.to_be_bytes());
        out.extend(encrypted);
        Ok(out)
    }
}
pub(super) struct AudioReceiver {
    key: Cipher,
    top: u64,
    seen: u128,
}
impl AudioReceiver {
    pub(super) fn packet(&mut self, bytes: &[u8]) -> Option<(Id, Vec<u8>)> {
        let len = bytes.len().checked_sub(PREFIX + TAG + 4)?;
        use crate::audio::opus;
        if bytes[0] != AUDIO
            || !matches!(len, 2..=opus::MAX | opus::LEGACY | crate::app_sound::LEGACY)
        {
            return None;
        }
        let seq = u64::from_be_bytes(bytes[1..PREFIX].try_into().ok()?);
        let back = self.top.saturating_sub(seq);
        if seq <= self.top && (back >= 128 || self.seen & (1 << back) != 0) {
            return None;
        }
        let data = self.key.open(seq, bytes[PREFIX..].to_vec()).ok()?;
        if len <= opus::MAX
            && !matches!(data[4], opus::VOICE | opus::SOUND)
            && !(data[4] == opus::TIMED_SOUND && len >= 10)
        {
            return None;
        }
        // Never advance the receive window on an unauthenticated datagram.
        if seq > self.top {
            let shift = seq - self.top;
            self.seen = if shift >= 128 { 0 } else { self.seen << shift };
            self.top = seq;
        }
        self.seen |= 1 << back;
        Some((
            Id::from_be_bytes(data[..4].try_into().ok()?),
            data[4..].to_vec(),
        ))
    }
}

// A history transfer has exactly one request and one reply per bidirectional
// stream. The QUIC stream index is unique per initiator. Separate keys for
// request/reply and each direction let concurrent transfers finish out of order.
pub(crate) struct History {
    request: Cipher,
    reply: Cipher,
}
impl History {
    pub(super) fn request(&self, index: u64, ids: &[[u8; 32]]) -> Result<Vec<u8>> {
        ensure!((1..=archive::PAGE).contains(&ids.len()));
        self.request.seal(index, ids.as_flattened().to_vec())
    }
    pub(crate) fn read_request(&self, index: u64, data: Vec<u8>) -> Result<Vec<[u8; 32]>> {
        let plain = self.request.open(index, data)?;
        ensure!(
            !plain.is_empty()
                && plain.len() <= archive::PAGE * 32
                && plain.len().is_multiple_of(32)
        );
        Ok(plain.as_chunks::<32>().0.to_vec())
    }
    pub(crate) fn reply(&self, index: u64, data: Vec<u8>) -> Result<Vec<u8>> {
        self.reply.seal(index, data)
    }
    pub(super) fn read_reply(&self, index: u64, data: Vec<u8>) -> Result<Vec<u8>> {
        self.reply.open(index, data)
    }
}

pub(super) struct Send {
    pub control: Ordered,
    pub screen: Ordered,
    pub audio: AudioSender,
    pub history: Arc<History>,
}
pub(super) struct Receive {
    pub control: Ordered,
    pub screen: Ordered,
    pub audio: AudioReceiver,
    pub history: Arc<History>,
}

#[cfg(test)]
fn derive(exporter: &[u8; 32], secret: &Key, outgoing: bool) -> Result<(Send, Receive)> {
    derive_guarded(exporter, secret, outgoing, None)
}
fn derive_guarded(
    exporter: &[u8; 32],
    secret: &Key,
    outgoing: bool,
    guard: Option<&witnesses::Guard>,
) -> Result<(Send, Receive)> {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, exporter).extract(secret);
    let key = |out: bool, purpose: &[u8]| -> Result<Cipher> {
        let info: &[&[u8]] = &[b"BitWave/content/1", &[u8::from(out)], purpose];
        let okm = prk
            .expand(info, SUITE)
            .map_err(|_| anyhow::anyhow!("Nelze odvodit klíč."))?;
        Ok(Cipher(
            aead::LessSafeKey::new(aead::UnboundKey::from(okm)),
            guard.cloned(),
        ))
    };
    let stream = |out, purpose: &[u8]| -> Result<Ordered> {
        Ok(Ordered {
            key: key(out, purpose)?,
            next: 0,
        })
    };
    let history = |initiator| -> Result<History> {
        Ok(History {
            request: key(initiator, b"history-request")?,
            reply: key(!initiator, b"history-reply")?,
        })
    };
    Ok((
        Send {
            control: stream(outgoing, b"control")?,
            screen: stream(outgoing, b"screen")?,
            audio: AudioSender(stream(outgoing, b"audio")?),
            history: Arc::new(history(outgoing)?),
        },
        Receive {
            control: stream(!outgoing, b"control")?,
            screen: stream(!outgoing, b"screen")?,
            audio: AudioReceiver {
                key: key(!outgoing, b"audio")?,
                top: 0,
                seen: 0,
            },
            history: Arc::new(history(!outgoing)?),
        },
    ))
}

#[cfg(test)]
pub(super) fn session(
    conn: &Connection,
    ticket: &Ticket,
    outgoing: bool,
) -> Result<(Send, Receive)> {
    session_with_key(conn, ticket, outgoing, &ticket.0, None)
}
pub(super) fn session_with_key(
    conn: &Connection,
    ticket: &Ticket,
    outgoing: bool,
    key: &Key,
    guard: Option<&witnesses::Guard>,
) -> Result<(Send, Receive)> {
    ensure!(
        guard.is_some() == ticket.witnesses().is_some(),
        "Chybí nezávislé ověření."
    );
    ensure!(security::verified(conn), "Chybí hybridní výměna klíčů.");
    let mut exporter = Zeroizing::new([0u8; 32]);
    conn.export_keying_material(
        exporter.as_mut(),
        b"EXPORTER-BitWave-content-v1",
        &archive::scope(ticket),
    )
    .map_err(|_| anyhow::anyhow!("Nelze získat materiál pro šifrování obsahu."))?;
    derive_guarded(&exporter, key, outgoing, guard)
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXPORTER: [u8; 32] = [1; 32];
    const ROOM: Key = [2; 24];

    #[test]
    fn encrypted_control_and_screen_are_bound_to_session_direction_and_purpose() -> Result<()> {
        let (a, reverse) = derive(&EXPORTER, &ROOM, true)?;
        let (_, b) = derive(&EXPORTER, &ROOM, false)?;
        let (_, different) = derive(&EXPORTER, &[3; 24], false)?;
        let (_, reconnect) = derive(&[4; 32], &ROOM, false)?;
        let clear = "Zpráva s přílohou".as_bytes().to_vec();
        let data = a.control.key.seal(0, clear.clone())?;
        assert_eq!(data.len(), clear.len() + TAG);
        assert_ne!(&data[..clear.len()], clear);
        assert_eq!(b.control.key.open(0, data.clone())?, clear);
        for wrong in [
            &reverse.control.key,
            &different.control.key,
            &reconnect.control.key,
            &b.screen.key,
            &b.audio.key,
        ] {
            assert!(wrong.open(0, data.clone()).is_err());
        }
        assert!(b.control.key.open(1, data.clone()).is_err());
        assert!(b.control.key.open(0, clear).is_err());
        let mut bad = data;
        bad[0] ^= 1;
        assert!(b.control.key.open(0, bad).is_err());
        let image = vec![7; SCREEN_LIMIT];
        let mut sealed = a.screen.key.seal(0, image.clone())?;
        assert_eq!(b.screen.key.open(0, sealed.clone())?, image);
        sealed.pop();
        assert!(b.screen.key.open(0, sealed).is_err());
        Ok(())
    }

    #[test]
    fn opus_record_keeps_kind_sequence_and_replay_protection() -> Result<()> {
        use crate::audio::opus;
        let (mut a, _) = derive(&EXPORTER, &ROOM, true)?;
        let (_, mut b) = derive(&EXPORTER, &ROOM, false)?;
        let mut encoder = opus::Senders::default();
        for (i, (kind, n)) in [
            (opus::VOICE, VOICE_BYTES),
            (opus::SOUND, crate::app_sound::BYTES),
        ]
        .into_iter()
        .enumerate()
        {
            let bytes = encoder.encode(&vec![19; n], kind).unwrap();
            let wire = a.audio.packet(i as Id, &bytes)?;
            let mut corrupted = wire.clone();
            corrupted[PREFIX + 4] ^= 1;
            assert!(b.audio.packet(&corrupted).is_none());
            assert_eq!(b.audio.packet(&wire), Some((i as Id, bytes)));
            assert!(b.audio.packet(&wire).is_none());
        }
        let sound = encoder
            .encode(&vec![19; crate::app_sound::BYTES], opus::SOUND)
            .unwrap();
        let timed = opus::with_timestamp(&sound, 123_456).unwrap();
        let wire = a.audio.packet(77, &timed)?;
        assert_eq!(b.audio.packet(&wire), Some((77, timed)));
        assert!(b.audio.packet(&wire).is_none());
        for bytes in [
            vec![opus::TIMED_SOUND; 9],
            vec![opus::VOICE],
            vec![0; 30],
            vec![opus::VOICE; opus::MAX + 1],
        ] {
            let wire = a.audio.packet(0, &bytes)?;
            assert!(b.audio.packet(&wire).is_none());
        }
        Ok(())
    }

    #[test]
    fn encrypted_audio_allows_reordering_without_replay() -> Result<()> {
        let (mut a, _) = derive(&EXPORTER, &ROOM, true)?;
        let (_, mut b) = derive(&EXPORTER, &ROOM, false)?;
        let mic = vec![17; crate::audio::opus::LEGACY];
        let sound = vec![39; crate::app_sound::LEGACY];
        let first = a.audio.packet(11, &mic)?;
        let second = a.audio.packet(12, &sound)?;
        assert!(!first.starts_with(RELAY_PREFIX) && !second.starts_with(RELAY_PREFIX));
        let mut tampered = first.clone();
        tampered[1..PREFIX].copy_from_slice(&u64::MAX.to_be_bytes());
        assert!(b.audio.packet(&tampered).is_none());
        let mut changed = second.clone();
        changed[PREFIX + 4] ^= 1;
        assert!(b.audio.packet(&changed).is_none());
        assert_eq!(b.audio.packet(&second), Some((12, sound)));
        assert_eq!(b.audio.packet(&first), Some((11, mic.clone())));
        assert!(b.audio.packet(&second).is_none());
        assert!(b.audio.packet(&first).is_none());
        assert!(b.audio.packet(&vec![0; 4 + VOICE_BYTES]).is_none());
        let late = a.audio.packet(13, &mic)?;
        for _ in 0..127 {
            a.audio.packet(14, &mic)?;
        }
        let newest = a.audio.packet(15, &mic)?;
        assert!(b.audio.packet(&newest).is_some());
        assert!(b.audio.packet(&late).is_none());
        a.audio.0.next = u64::MAX;
        assert!(a.audio.packet(16, &mic).is_err());
        Ok(())
    }

    #[test]
    fn encrypted_history_uses_distinct_request_reply_and_stream_keys() -> Result<()> {
        let (a, reverse) = derive(&EXPORTER, &ROOM, true)?;
        let (_, b) = derive(&EXPORTER, &ROOM, false)?;
        let hash = [71; 32];
        let req = a.history.request(3, &[hash, [72; 32]])?;
        assert_eq!(b.history.read_request(3, req.clone())?, [hash, [72; 32]]);
        assert!(reverse.history.read_request(3, req.clone()).is_err());
        assert!(b.history.read_request(4, req.clone()).is_err());
        assert!(a.history.read_reply(3, req).is_err());
        assert!(
            b.history
                .read_request(3, [b"WRH1".as_slice(), &hash].concat())
                .is_err()
        );
        let body = vec![25; 4000];
        let mut reply = b.history.reply(3, body.clone())?;
        assert_eq!(a.history.read_reply(3, reply.clone())?, body);
        assert!(a.history.read_reply(2, reply.clone()).is_err());
        reply[0] ^= 1;
        assert!(a.history.read_reply(3, reply).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn encrypted_room_rejects_old_protocol_before_profile() -> Result<()> {
        let server = security::endpoint(presets::Minimal)
            .bind_addr("127.0.0.1:0")?
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await?;
        let client = security::endpoint(presets::Minimal)
            .bind_addr("127.0.0.1:0")?
            .bind()
            .await?;
        let socket = server
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4())
            .unwrap();
        let addr = EndpointAddr::new(server.id()).with_ip_addr(socket);
        let (a, b) = timeout(Duration::from_secs(5), async {
            tokio::join!(client.connect(addr, b"bitwave/room/e2ee/5"), async {
                server.accept().await.unwrap().await
            })
        })
        .await?;
        assert!(a.is_err() && b.is_err());
        client.close().await;
        server.close().await;
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn pending_records(guard: &witnesses::Guard) -> Result<impl FnOnce() + use<>> {
    let (tx, _) = derive_guarded(&[1; 32], &[2; 24], true, Some(guard))?;
    let (_, rx) = derive_guarded(&[1; 32], &[2; 24], false, Some(guard))?;
    fn streams<'a>(tx: &'a Send, rx: &'a Receive) -> [(&'a Cipher, &'a Cipher); 5] {
        [
            (&tx.control.key, &rx.control.key),
            (&tx.screen.key, &rx.screen.key),
            (&tx.audio.0.key, &rx.audio.key),
            (&tx.history.request, &rx.history.request),
            (&rx.history.reply, &tx.history.reply),
        ]
    }
    let mut queued = vec![];
    for (send, receive) in streams(&tx, &rx) {
        let data = send.seal(0, vec![1])?;
        assert_eq!(receive.open(0, data.clone())?, vec![1]);
        queued.push(data);
    }
    Ok(move || {
        for ((send, receive), data) in streams(&tx, &rx).into_iter().zip(queued) {
            assert!(send.seal(1, vec![2]).is_err());
            assert!(receive.open(0, data).is_err());
        }
    })
}
