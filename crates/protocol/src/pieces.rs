//! Files travel in pieces, and each piece can be checked on its own, whoever
//! it came from.
//!
//! A piece is a whole branch of the BLAKE3 tree, so the hashes of the pieces
//! add up to the hash of the file, and nobody has to be trusted.

use blake3::Hasher;
use blake3::hazmat::{HasherExt, Mode, merge_subtrees_non_root, merge_subtrees_root};

use crate::ids::BlobHash;

/// All pieces but the last one are this long.
pub const PIECE_BYTES: usize = 1024 * 1024;

/// So many that their hashes still fit in one answer.
pub const MAX_PIECES: u64 = 128 * 1024;

pub const MAX_FILE_BYTES: u64 = MAX_PIECES * PIECE_BYTES as u64;

const HASH_BYTES: usize = 32;

/// What a file consists of.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pieces {
    file: BlobHash,
    size: u64,
    /// Empty if there is only one piece: the hash of the file is enough.
    hashes: Vec<[u8; HASH_BYTES]>,
}

impl Pieces {
    /// `None` if these are not the hashes of this file.
    pub fn check(file: BlobHash, size: u64, hashes: &[u8]) -> Option<Pieces> {
        if size > MAX_FILE_BYTES {
            return None;
        }
        let (hashes, rest) = hashes.as_chunks::<HASH_BYTES>();
        let expected = match count(size) {
            1 => 0,
            more => more,
        };
        if !rest.is_empty() || hashes.len() as u64 != expected {
            return None;
        }
        let is_right = hashes.is_empty() || root(hashes) == file;
        is_right.then(|| Pieces {
            file,
            size,
            hashes: hashes.to_vec(),
        })
    }

    pub fn file(&self) -> BlobHash {
        self.file
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// At least one: an empty file has an empty piece.
    pub fn count(&self) -> u64 {
        count(self.size)
    }

    /// How long this piece has to be.
    pub fn len_of(&self, number: u64) -> usize {
        let start = number.saturating_mul(PIECE_BYTES as u64);
        self.size.saturating_sub(start).min(PIECE_BYTES as u64) as usize
    }

    pub fn fits(&self, number: u64, piece: &[u8]) -> bool {
        if number >= self.count() || piece.len() != self.len_of(number) {
            return false;
        }
        if self.hashes.is_empty() {
            return BlobHash::of(piece) == self.file;
        }
        self.hashes[number as usize] == start_of(number).update(piece).finalize_non_root()
    }

    /// For [`Pieces::check`] on the other side.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.hashes.concat()
    }
}

fn count(size: u64) -> u64 {
    size.div_ceil(PIECE_BYTES as u64).max(1)
}

/// The place of a piece in the file is a part of its hash.
fn start_of(number: u64) -> Hasher {
    let mut hasher = Hasher::new();
    hasher.set_input_offset(number * PIECE_BYTES as u64);
    hasher
}

fn root(hashes: &[[u8; HASH_BYTES]]) -> BlobHash {
    let (left, right) = halves(hashes);
    BlobHash(*merge_subtrees_root(&left, &right, Mode::Hash).as_bytes())
}

fn branch(hashes: &[[u8; HASH_BYTES]]) -> [u8; HASH_BYTES] {
    if let [hash] = hashes {
        return *hash;
    }
    let (left, right) = halves(hashes);
    merge_subtrees_non_root(&left, &right, Mode::Hash)
}

/// BLAKE3 fills the left side first, up to a power of two.
fn halves(hashes: &[[u8; HASH_BYTES]]) -> ([u8; HASH_BYTES], [u8; HASH_BYTES]) {
    let (left, right) = hashes.split_at(hashes.len().next_power_of_two() / 2);
    (branch(left), branch(right))
}

/// Finds out the pieces of a file while it is being read.
#[derive(Default)]
pub struct PieceHasher {
    size: u64,
    hashes: Vec<[u8; HASH_BYTES]>,
    /// Of the last piece.
    hasher: Hasher,
    filled: usize,
}

impl PieceHasher {
    pub fn update(&mut self, mut bytes: &[u8]) {
        self.size += bytes.len() as u64;
        while !bytes.is_empty() {
            // Not earlier: the only piece of a file is hashed in another way.
            if self.filled == PIECE_BYTES {
                self.hashes.push(self.hasher.finalize_non_root());
                self.hasher = start_of(self.hashes.len() as u64);
                self.filled = 0;
            }
            let (now, later) = bytes.split_at(bytes.len().min(PIECE_BYTES - self.filled));
            self.hasher.update(now);
            self.filled += now.len();
            bytes = later;
        }
    }

    /// How much has been read so far.
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn finish(mut self) -> Pieces {
        let file = if self.hashes.is_empty() {
            BlobHash(*self.hasher.finalize().as_bytes())
        } else {
            self.hashes.push(self.hasher.finalize_non_root());
            root(&self.hashes)
        };
        Pieces {
            file,
            size: self.size,
            hashes: self.hashes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECE: usize = PIECE_BYTES;

    fn file(size: usize) -> Vec<u8> {
        (0..size).map(|i| (i / 7 % 251) as u8).collect()
    }

    fn pieces_of(file: &[u8], step: usize) -> Pieces {
        let mut hasher = PieceHasher::default();
        for bytes in file.chunks(step) {
            hasher.update(bytes);
        }
        hasher.finish()
    }

    #[test]
    fn pieces_add_up_to_the_hash_of_the_file() {
        for (size, count) in [
            (0, 1),
            (1, 1),
            (PIECE, 1),
            (PIECE + 1, 2),
            (2 * PIECE, 2),
            (3 * PIECE - 5, 3),
            (4 * PIECE, 4),
            (7 * PIECE + 77, 8),
        ] {
            let file = file(size);
            let pieces = pieces_of(&file, 300_001);
            assert_eq!(
                pieces,
                pieces_of(&file, 5 * PIECE),
                "the steps do not matter"
            );
            assert_eq!(pieces.file(), BlobHash::of(&file));
            assert_eq!((pieces.size(), pieces.count()), (size as u64, count));
            let hash = BlobHash::of(&file);
            let checked = Pieces::check(hash, size as u64, &pieces.to_bytes()).unwrap();
            assert_eq!(checked, pieces);
            let mut start = 0;
            for number in 0..count {
                let end = start + checked.len_of(number);
                assert!(
                    checked.fits(number, &file[start..end]),
                    "{number} of {size}"
                );
                start = end;
            }
            assert_eq!(start, size);
        }
    }

    #[test]
    fn wrong_piece_does_not_fit() {
        let file = file(2 * PIECE + 10);
        let pieces = pieces_of(&file, PIECE);
        let (first, last) = (&file[..PIECE], &file[2 * PIECE..]);
        let mut changed = first.to_vec();
        changed[PIECE - 1] ^= 1;
        assert!(!pieces.fits(0, &changed));
        assert!(!pieces.fits(1, first), "in a wrong place");
        assert!(!pieces.fits(0, &first[1..]));
        assert!(!pieces.fits(2, &last[1..]));
        assert!(!pieces.fits(0, &file[..PIECE + 1]));
        assert!(!pieces.fits(3, &[]) && !pieces.fits(u64::MAX, last));
        let small = pieces_of(b"abc", 1);
        assert!(small.fits(0, b"abc") && !small.fits(0, b"abd") && !small.fits(1, b""));
    }

    #[test]
    fn wrong_hashes_are_refused() {
        let file = file(3 * PIECE);
        let pieces = pieces_of(&file, PIECE);
        let (hash, size, good) = (pieces.file(), pieces.size(), pieces.to_bytes());
        let mut changed = good.clone();
        changed[40] ^= 1;
        for (size, hashes) in [
            (size, &changed[..]),
            (size, &good[..64]),
            (size, &good[..95]),
            (size, &[]),
            (size + 1, &good[..]),
            (size - PIECE as u64, &good[..]),
            (0, &good[..]),
            (u64::MAX, &good[..]),
        ] {
            assert_eq!(Pieces::check(hash, size, hashes), None, "{size}");
        }
        // A file of one piece has no hashes to send.
        assert_eq!(Pieces::check(hash, 5, &good[..32]), None);
        assert!(Pieces::check(hash, 5, &[]).is_some());
    }
}
