//! Optional receipt extension on the existing authenticated control stream.
//! No identity supplied by the packet, no new signed history events.
use super::archive::{Details, Hash, Post};
use serde::{Deserialize, Serialize};
pub(crate) const MAX: usize = 16;
#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize, Debug)]
pub(crate) struct Revision {
    pub stamp: u64,
    pub id: Hash,
    pub payload: Hash,
}
impl Revision {
    pub fn from_details(stamp: u64, d: &Details) -> Self {
        Self {
            stamp,
            id: d.id,
            payload: d.payload,
        }
    }
    pub fn of(p: &Post) -> Self {
        Self::from_details(p.stamp, &p.details)
    }
    pub fn valid(self) -> bool {
        self.id != [0; 32] && self.payload != [0; 32] && self.stamp != 0
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub(crate) struct Receipt {
    pub revision: Revision,
    pub read: bool,
    // Optional time reported by the reader, in UTC milliseconds. A delivery
    // confirmation never encodes a read timestamp.
    pub at: Option<u64>,
}
impl Receipt {
    pub(super) fn decode(bytes: &[u8]) -> Option<Vec<Self>> {
        if bytes.len() > MAX * 88 + 1 || !(1..=MAX).contains(&usize::from(*bytes.first()?)) {
            return None;
        }
        let (items, rest) = postcard::take_from_bytes::<Vec<Self>>(bytes).ok()?;
        (rest.is_empty()
            && items.iter().all(|r| {
                r.revision.valid() && r.at.is_none_or(|t| r.read && t > 0 && t < 253402300800000)
            }))
        .then_some(items)
    }
}
pub(crate) type Target = (Hash, String);
pub(crate) enum Event {
    Dispatch {
        revision: Revision,
        targets: Vec<Target>,
        queued: bool,
        failed: bool,
    },
    // History replies can carry messages originally composed while offline.
    History(Vec<Revision>),
    Confirmed(Target, Vec<Receipt>),
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_wire_and_no_timestamp_without_read() {
        let mut a = Receipt {
            revision: Revision {
                stamp: 4,
                id: [1; 32],
                payload: [2; 32],
            },
            read: true,
            at: Some(5),
        };
        let bytes = |x: Receipt, n| postcard::to_allocvec(&vec![x; n]).unwrap();
        assert_eq!(Receipt::decode(&bytes(a, MAX)).unwrap().len(), MAX);
        let mut extra = bytes(a, 1);
        extra.push(9);
        assert!(Receipt::decode(&extra).is_none());
        assert!(Receipt::decode(&bytes(a, MAX + 1)).is_none());
        assert!(Receipt::decode(&[255, 255, 255, 255, 15]).is_none());
        a.read = false;
        assert!(Receipt::decode(&bytes(a, 1)).is_none());
    }
}
