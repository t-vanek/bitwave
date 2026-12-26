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
    assigned: BTreeMap<Id, u64>,
    next: Option<u64>,
    pending: BTreeMap<u64, Frame>,
    pub forwarded: u64,
    gap: Option<tokio::time::Instant>,
}

impl Distribution {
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
    pub fn accept(&mut self, source: EndpointId, packet: &Frame) -> bool {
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
        if source.verify(&packet[65..], &sig).is_err() {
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
        since.elapsed() >= Duration::from_millis(45)
    }
    pub fn pop(&mut self) -> Option<Frame> {
        let seq = self.next?;
        let frame = self.pending.remove(&seq)?;
        self.gap = None;
        self.next = Some(seq + 1);
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        for i in [2, 0, 3, 1] {
            assert!(rx.accept(key.public(), &frames[i]));
        }
        for i in 0..4 {
            assert_eq!(rx.pop().unwrap()[3], i);
        }
        assert!(!rx.accept(key.public(), &frames[1]));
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
