//! Questions besides the history. Each has a stream of its own.

use serde::{Deserialize, Serialize};

use crate::ids::BlobHash;
use crate::pieces::MAX_FILE_BYTES;
use crate::screen::Codecs;

pub const MAX_ASK_BYTES: usize = 64;
/// Limit on the ranges in a [`Stock`].
pub const MAX_STOCK_RANGES: usize = 1024;
pub const MAX_STOCK_BYTES: usize = 32 * 1024;

/// An empty answer means "I do not have it".
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Ask {
    /// An avatar, the answer is the whole of it.
    Picture(BlobHash),
    /// What the peer has of a file, the answer is a [`Stock`].
    Stock(BlobHash),
    /// The hashes of the pieces of a file, see [`crate::Pieces`].
    Hashes(BlobHash),
    /// The answer is the piece.
    Piece { file: BlobHash, number: u64 },
    /// The answer is one [`crate::Shot`] after another while the screen is
    /// shown. In the meantime the one who asks sends [`crate::Viewing`].
    Screen {
        /// The same as in [`crate::Screen`].
        take: u32,
        codecs: Codecs,
        /// So many pictures the monitor shows in a second, 0 if the one who
        /// asks does not know. More of them would be work for nothing.
        fps: u16,
    },
    /// Whether the peer has the whole file and is not going to erase it. The
    /// answer is [`KEPT`].
    Keeps(BlobHash),
}

/// The answer to [`Ask::Keeps`], unless it is "no".
pub const KEPT: [u8; 1] = [1];

/// What a peer has of a file: maybe not all of it yet.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Stock {
    pub size: u64,
    /// Numbers of pieces, both ends included.
    pub pieces: Vec<(u64, u64)>,
}

impl Ask {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a question always encodes")
    }

    pub fn decode(bytes: &[u8]) -> Option<Ask> {
        if bytes.len() > MAX_ASK_BYTES {
            return None;
        }
        postcard::from_bytes(bytes).ok()
    }
}

impl Stock {
    /// From the numbers of pieces, in order. What is over the limit is left
    /// out: the peer will ask again.
    pub fn new(size: u64, pieces: impl IntoIterator<Item = u64>) -> Stock {
        let mut ranges: Vec<(u64, u64)> = vec![];
        for number in pieces {
            let is_full = ranges.len() == MAX_STOCK_RANGES;
            match ranges.last_mut() {
                Some((_, last)) if *last + 1 == number => *last = number,
                _ if is_full => break,
                _ => ranges.push((number, number)),
            }
        }
        Stock {
            size,
            pieces: ranges,
        }
    }

    pub fn has(&self, number: u64) -> bool {
        let mut ranges = self.pieces.iter();
        ranges.any(|(first, last)| (*first..=*last).contains(&number))
    }

    /// Whether these are all pieces of a file that has so many.
    pub fn is_whole(&self, count: u64) -> bool {
        self.pieces == [(0, count.saturating_sub(1))]
    }

    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a stock always encodes")
    }

    /// `None` also for a file over the limit.
    pub fn decode(bytes: &[u8]) -> Option<Stock> {
        if bytes.len() > MAX_STOCK_BYTES {
            return None;
        }
        let stock: Stock = postcard::from_bytes(bytes).ok()?;
        let fits = stock.size <= MAX_FILE_BYTES && stock.pieces.len() <= MAX_STOCK_RANGES;
        fits.then_some(stock)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pieces::PIECE_BYTES;

    #[test]
    fn questions_keep_their_bytes() {
        let hash = BlobHash([5; 32]);
        let number = u64::MAX;
        for (n, ask) in [
            Ask::Picture(hash),
            Ask::Stock(hash),
            Ask::Hashes(hash),
            Ask::Piece { file: hash, number },
        ]
        .into_iter()
        .enumerate()
        {
            let bytes = ask.encode();
            assert_eq!((bytes[0], &bytes[1..33]), (n as u8, &[5; 32][..]));
            assert!(bytes.len() <= MAX_ASK_BYTES);
            assert_eq!(Ask::decode(&bytes), Some(ask));
        }
        let (take, codecs, fps) = (300, Codecs::H264, 144);
        let ask = Ask::Screen { take, codecs, fps };
        assert_eq!(ask.encode(), [4, 0xAC, 2, 1, 0x90, 1]);
        assert_eq!(Ask::decode(&ask.encode()), Some(ask));
        let ask = Ask::Keeps(hash);
        assert_eq!(ask.encode(), [&[5][..], &hash.0].concat());
        assert_eq!(Ask::decode(&ask.encode()), Some(ask));
        assert_eq!(Ask::decode(&[]), None);
        assert_eq!(Ask::decode(&[9; 40]), None);
        assert_eq!(Ask::decode(&[0; 65]), None);
    }

    #[test]
    fn stock_lists_pieces_in_ranges() {
        let stock = Stock::new(9 * PIECE_BYTES as u64, [0, 1, 2, 5, 7, 8]);
        assert_eq!(stock.pieces, [(0, 2), (5, 5), (7, 8)]);
        let has: Vec<u64> = (0..12).filter(|n| stock.has(*n)).collect();
        assert_eq!(has, [0, 1, 2, 5, 7, 8]);
        assert!(!stock.is_whole(9) && Stock::new(9, 0..9).is_whole(9));
        assert_eq!(Stock::decode(&stock.encode()), Some(stock));
    }

    #[test]
    fn stock_stays_within_the_limits() {
        let ragged = Stock::new(MAX_FILE_BYTES, (0..100_000).map(|n| n * 2));
        assert_eq!(ragged.pieces.len(), MAX_STOCK_RANGES);
        assert!(ragged.encode().len() <= MAX_STOCK_BYTES);
        let large = Stock::new(MAX_FILE_BYTES + 1, [0]);
        assert_eq!(Stock::decode(&large.encode()), None);
        let mut many = ragged;
        many.pieces.push((5, 5));
        assert_eq!(Stock::decode(&many.encode()), None);
        assert_eq!(Stock::decode(b""), None);
    }
}
