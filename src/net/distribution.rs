use super::*;
use iroh::{EndpointId, SecretKey, Signature};

// [forward once, signature, random stream id, monotonic index, encoded frame].
// The stream index is independent of the codec counter, which resets when
// the broadcaster switches codec or resolution.
pub(super) const OVERHEAD: usize = 1 + 64 + 8 + 8;
#[derive(Default)]
pub(super) struct Distribution {
    pub stream: u64,
    seq: u64,
    pub paced_ticks: u32,
    pub last_blocked: Option<tokio::time::Instant>,
    pub last_refresh: Option<(tokio::time::Instant, usize)>,
    batch: u64,
    received: u64,
    frames: u16,
    assigned: BTreeMap<Id, u64>,
    next: Option<u64>,
    pending: BTreeMap<u64, Frame>,
    pub forwarded: u64,
    pub attempted_forward: bool,
    gap: Option<tokio::time::Instant>,
}

impl Distribution {
    // Only signed, ordered payloads released for playback. A gap or a
    // superseded delta is not usable video. The first interval is partial.
    pub fn delivery(&mut self, elapsed: Duration) -> Option<Delivery> {
        self.batch = self.batch.saturating_add(1);
        let millis = elapsed.as_millis();
        let bytes = std::mem::take(&mut self.received);
        let frames = std::mem::take(&mut self.frames);
        (self.batch > 1 && (500..=3000).contains(&millis)).then_some(Delivery {
            stream: self.stream,
            sample: self.batch,
            millis: millis as u16,
            frames,
            bytes,
        })
    }
    pub fn cursor(&self) -> Option<VideoCursor> {
        Some(VideoCursor {
            stream: self.stream,
            sample: self.batch,
            next: self.next?,
        })
    }
    pub fn sent_frames(&self) -> u64 {
        self.seq
    }

    pub fn record_forward(&mut self, sent: bool, bytes: usize) {
        self.attempted_forward = true;
        if sent {
            self.forwarded = self.forwarded.saturating_add(bytes as u64);
        }
    }
    pub fn new(stream: u64) -> Self {
        Self {
            stream,
            ..Self::default()
        }
    }
    // Minimize the byte count each viewer needs to forward. Incomplete
    // meshes use direct delivery until every viewer can reach the rest.
    pub fn reset_weights(&mut self) {
        self.assigned.clear();
    }
    // Virtual finish time is charged in inverse proportion to measured
    // throughput. Rejoining helpers do not accumulate unlimited idle credit.
    pub fn route(&mut self, candidates: &[(Id, u32)], bytes: usize) -> Option<Id> {
        self.assigned
            .retain(|id, _| candidates.iter().any(|(c, _)| c == id));
        let base = self.assigned.values().min().copied().unwrap_or_default();
        for &(id, _) in candidates {
            self.assigned.entry(id).or_insert(base);
        }
        let &(id, weight) = candidates.iter().min_by_key(|(id, _)| self.assigned[id])?;
        let cost = (bytes as u64 * 1024).div_ceil(weight.max(1) as u64);
        *self.assigned.get_mut(&id).unwrap() += cost;
        Some(id)
    }
    pub fn pack(&mut self, signer: &SecretKey, frame: &Frame, forward: bool) -> Frame {
        let mut bytes = Vec::with_capacity(frame.len() + OVERHEAD);
        bytes.resize(65, 0);
        bytes[0] = u8::from(forward);
        bytes.extend(self.stream.to_be_bytes());
        bytes.extend(self.seq.to_be_bytes());
        bytes.extend(frame.iter());
        let signature = signer.sign(&bytes[65..]);
        bytes[1..65].copy_from_slice(&signature.to_bytes());
        self.seq += 1;
        Arc::new(bytes)
    }
    // Direct-only variant. Bind the rendition to its recipient and the
    // main frame index. Never sign two interchangeable AV1 chains.
    pub fn economy(&self, signer: &SecretKey, viewer: Id, frame: &Frame) -> Frame {
        let mut bytes = vec![0; 65];
        bytes[0] = 2;
        bytes.extend(self.stream.to_be_bytes());
        bytes.extend(self.seq.to_be_bytes());
        bytes.extend(frame.iter());
        let signature = signer.sign(&Self::bound(viewer, &bytes[65..]));
        bytes[1..65].copy_from_slice(&signature.to_bytes());
        Arc::new(bytes)
    }
    fn bound(viewer: Id, body: &[u8]) -> Vec<u8> {
        [
            b"BitWave/AV1/economy/1".as_slice(),
            &viewer.to_be_bytes(),
            body,
        ]
        .concat()
    }
    pub fn accept(&mut self, source: EndpointId, packet: &Frame) -> bool {
        self.accept_for(source, packet, None)
    }
    pub fn accept_for(&mut self, source: EndpointId, packet: &Frame, direct: Option<Id>) -> bool {
        if packet.len() < OVERHEAD + 6
            || packet.len() > OVERHEAD + MAX_FRAME
            || packet[65..73] != self.stream.to_be_bytes()
        {
            return false;
        }
        let seq = u64::from_be_bytes(packet[73..81].try_into().unwrap());
        if seq > u64::MAX - 32 {
            return false;
        }
        if self.next.is_some_and(|next| seq < next) || self.pending.contains_key(&seq) {
            return false;
        }
        let sig = Signature::from_bytes(packet[1..65].try_into().unwrap());
        let verified = match (packet[0], direct) {
            (0 | 1, _) => source.verify(&packet[65..], &sig),
            (2, Some(viewer)) => source.verify(&Self::bound(viewer, &packet[65..]), &sig),
            _ => return false,
        };
        if verified.is_err() {
            return false;
        }
        let payload = Arc::new(packet[OVERHEAD..].to_vec());
        let key = payload[4] & 1 != 0;
        // A verified keyframe always supersedes the missing reference chain.
        if key && self.next.is_none_or(|next| seq > next) {
            self.next = Some(seq);
            self.gap = None;
            self.pending.retain(|n, _| *n >= seq);
        }
        if self.pending.len() >= 16 {
            if !key {
                return false;
            }
            self.pending.clear();
            self.next = Some(seq);
        }
        self.pending.insert(seq, payload);
        true
    }
    pub fn stalled(&mut self) -> bool {
        if self.pending.is_empty() || self.next.is_some_and(|n| self.pending.contains_key(&n)) {
            self.gap = None;
            return false;
        }
        let since = self.gap.get_or_insert_with(tokio::time::Instant::now);
        // A slow striped frame often catches up on the reliable stream.
        // Leave the decoder's explicit repair request independent of this
        // short reorder window. Never wait beyond the pending-frame bound.
        let wait = match self.pending.len() {
            14.. => 45,
            // Several later packets prove another route is making progress.
            // Ask while it can still deliver a refresh before 250 ms.
            4.. => 90,
            _ => 185,
        };
        since.elapsed() >= Duration::from_millis(wait)
    }
    pub fn pop(&mut self) -> Option<Frame> {
        let seq = self.next?;
        let frame = self.pending.remove(&seq)?;
        self.gap = None;
        self.next = Some(seq + 1);
        self.received = self.received.saturating_add(frame.len() as u64);
        self.frames = self.frames.saturating_add(1);
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn economy_is_addressed_and_shares_one_monotonic_position() {
        let key = SecretKey::from_bytes(&rand::random());
        let mut src = Distribution::new(47);
        let mut dst = Distribution::new(47);
        let small = src.economy(&key, 2, &Arc::new(vec![0, 0, 0, 0, 3, 7]));
        let primary = src.pack(&key, &Arc::new(vec![0, 0, 0, 0, 3, 8]), false);
        assert!(!dst.accept(key.public(), &small));
        assert!(!dst.accept_for(key.public(), &small, Some(3)));
        let mut forged = (*small).clone();
        forged[0] = 1;
        assert!(!dst.accept(key.public(), &Arc::new(forged)));
        assert!(dst.accept_for(key.public(), &small, Some(2)));
        assert_eq!(dst.pop().unwrap()[5], 7);
        assert!(!dst.accept(key.public(), &primary));
        let next = src.pack(&key, &Arc::new(vec![0, 0, 0, 1, 3, 9]), true);
        assert!(dst.accept(key.public(), &next));
        assert_eq!(dst.pop().unwrap()[5], 9);
    }
    #[test]
    fn reorder_reject_modified_and_stale() {
        let key = SecretKey::from_bytes(&rand::random());
        let mut tx = Distribution::new(4);
        let mut rx = Distribution::new(4);
        let frames: Vec<_> = (0..4)
            .map(|i| tx.pack(&key, &Arc::new(vec![0, 0, 0, i, u8::from(i == 0), 1]), true))
            .collect();
        let mut bad = (*frames[0]).clone();
        *bad.last_mut().unwrap() = 2;
        assert!(!rx.accept(key.public(), &Arc::new(bad)));
        assert!(rx.delivery(Duration::from_secs(1)).is_none());
        for i in [2, 0, 3, 1] {
            assert!(rx.accept(key.public(), &frames[i]));
        }
        for i in 0..4 {
            assert_eq!(rx.pop().unwrap()[3], i);
        }
        assert!(!rx.accept(key.public(), &frames[1]));
        let d = rx.delivery(Duration::from_secs(1)).unwrap();
        assert_eq!((d.frames, d.bytes), (4, 24));
        assert_eq!(rx.delivery(Duration::from_secs(1)).unwrap().bytes, 0);
        assert!(!Distribution::new(5).accept(key.public(), &frames[0]));
    }
    #[test]
    fn early_key_repairs_small_gap() {
        let key = SecretKey::from_bytes(&rand::random());
        let mut tx = Distribution::new(77);
        let mut rx = Distribution::new(77);
        for i in 0..4 {
            let p = tx.pack(
                &key,
                &Arc::new(vec![0, 0, 0, i, u8::from(i == 0 || i == 3), 1]),
                false,
            );
            if i == 1 {
                continue;
            }
            assert!(rx.accept(key.public(), &p));
            assert_eq!(rx.pop().map(|f| f[3]), (i != 2).then_some(i));
        }
        assert!(!rx.stalled());
    }
    #[test]
    fn faster_viewer_forwards_more() {
        let mut d = Distribution::default();
        let mut fast = 0;
        for _ in 0..400 {
            fast += usize::from(d.route(&[(3, 3000), (4, 1000)], 1200) == Some(3));
        }
        assert!((299..=301).contains(&fast));
    }
    #[test]
    fn helper_returns_without_idle_credit() {
        let mut d = Distribution::default();
        for _ in 0..400 {
            d.route(&[(1, 1000)], 500);
        }
        let selections: Vec<_> = (0..4)
            .map(|_| d.route(&[(1, 1000), (2, 1000)], 500))
            .collect();
        assert_eq!(selections, [Some(1), Some(2), Some(1), Some(2)]);
    }
    #[test]
    fn helpers_share_bytes() {
        let mut dist = Distribution::default();
        for size in [300, 125, 75, 25, 100, 100, 75, 100] {
            dist.route(&[(3, 1024), (4, 1024), (9, 1024)], size);
        }
        assert_eq!(dist.assigned.len(), 3);
        assert!(
            dist.assigned.values().max().unwrap() - dist.assigned.values().min().unwrap() <= 100
        );
    }
}
