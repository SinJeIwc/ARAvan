//! Which files to keep on this computer.

use std::cmp::{Ordering, Reverse};

use aravan_protocol::BlobHash;

/// What the person has said about a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Choice {
    #[default]
    Nothing,
    /// It is their own.
    Keep,
    /// It comes, and may go when it is old.
    Asked,
    Drop,
}

/// What is said later wins when the same file is in several messages.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Need {
    Unasked,
    /// Good to have if there is place.
    Place,
    Dropped,
    Always,
}

/// A file that a message in the history has.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Candidate {
    pub hash: BlobHash,
    pub size: u64,
    /// How much of the place it needs right now. One that was asked for needs
    /// nothing until it begins to come: it may never do so, and its size is
    /// only what the sender says.
    pub takes: u64,
    /// When it was sent or opened the last time.
    pub used_ms: u64,
    pub need: Need,
}

/// The files to have here, those that are needed first go first. The files
/// that were used last get the place that is left.
pub fn plan(mut candidates: Vec<Candidate>, limit: u64) -> Vec<Candidate> {
    // The same file may be in several messages.
    candidates.sort_by_key(|file| (file.hash, Reverse(file.used_ms)));
    candidates.dedup_by(|other, file| {
        let is_same = other.hash == file.hash;
        if is_same {
            // Only one of them can be right about the size. Whoever has asked
            // for the file agrees to any, but by itself it must not be large.
            (file.size, file.takes) = match file.need.cmp(&other.need) {
                Ordering::Greater => (file.size, file.takes),
                Ordering::Less => (other.size, other.takes),
                Ordering::Equal => (file.size.max(other.size), file.takes.max(other.takes)),
            };
            file.need = file.need.max(other.need);
        }
        is_same
    });
    candidates.sort_by_key(|file| {
        let is_needed = file.need == Need::Always;
        (!is_needed, Reverse(file.used_ms), file.hash)
    });
    let mut free = limit;
    candidates.retain(|file| {
        let is_wanted = match file.need {
            Need::Always => true,
            Need::Place => file.takes <= free,
            Need::Unasked | Need::Dropped => false,
        };
        if is_wanted {
            free = free.saturating_sub(file.takes);
        }
        is_wanted
    });
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(n: u8, size: u64, used_ms: u64) -> Candidate {
        Candidate {
            hash: BlobHash([n; 32]),
            size,
            takes: size,
            used_ms,
            need: Need::Place,
        }
    }

    fn planned(candidates: &[Candidate], limit: u64) -> Vec<u8> {
        let plan = plan(candidates.to_vec(), limit);
        plan.into_iter().map(|file| file.hash.0[0]).collect()
    }

    fn sizes(candidates: &[Candidate], limit: u64) -> Vec<(BlobHash, u64)> {
        let plan = plan(candidates.to_vec(), limit).into_iter();
        plan.map(|file| (file.hash, file.size)).collect()
    }

    #[test]
    fn last_used_files_stay_when_there_is_no_place() {
        let files = [file(1, 40, 1), file(2, 40, 3), file(3, 40, 2)];
        assert_eq!(planned(&files, 120), [2, 3, 1]);
        assert_eq!(planned(&files, 100), [2, 3]);
        assert_eq!(planned(&files, 39), [0; 0]);
        // A small one may fit where a big one does not.
        let files = [file(1, 90, 3), file(2, 40, 2), file(3, 10, 1)];
        assert_eq!(planned(&files, 100), [1, 3]);
    }

    #[test]
    fn choice_of_the_person_comes_first() {
        let mut own = file(1, 90, 1);
        own.need = Need::Always;
        let mut dropped = file(2, 10, 5);
        dropped.need = Need::Dropped;
        let mut large = file(3, 10, 4);
        large.need = Need::Unasked;
        let files = [file(4, 20, 9), dropped, large, file(5, 10, 2), own];
        assert_eq!(planned(&files, 100), [1, 5]);
        assert_eq!(planned(&files, 50), [1], "own files stay over the limit");
    }

    #[test]
    fn what_has_not_begun_to_come_takes_no_place() {
        let mut asked = file(1, 90, 9);
        (asked.need, asked.takes) = (Need::Always, 0);
        let old = file(2, 60, 1);
        // Another message with the same file.
        let mut other = file(1, 90, 8);
        other.need = Need::Unasked;
        let mut files = [asked, old, other];
        assert_eq!(planned(&files, 100), [1, 2]);
        files[0].takes = 90;
        assert_eq!(planned(&files, 100), [1]);
    }

    #[test]
    fn same_file_in_two_messages_counts_once() {
        let mut asked = file(1, 60, 1);
        asked.need = Need::Always;
        let files = [file(1, 60, 9), asked, file(2, 40, 5), file(2, 40, 4)];
        assert_eq!(planned(&files, 100), [1, 2]);
        // Two senders disagree about the size, and one of them lies.
        let files = [file(1, u64::MAX, 9), file(1, 60, 1), file(2, u64::MAX, 3)];
        assert_eq!(planned(&files, 100), [0; 0]);
    }

    /// Anyone can send the same hash with a bad name or a size that is not true.
    #[test]
    fn another_message_does_not_take_a_file_away() {
        let good = file(1, 40, 1);
        for size in [40, u64::MAX] {
            let mut other = file(1, size, 2);
            other.need = Need::Unasked;
            let mut files = [good.clone(), other];
            assert_eq!(sizes(&files, 100), [(good.hash, 40)]);
            // The person has seen the larger one and asked for it.
            for file in &mut files {
                file.need = Need::Always;
            }
            assert_eq!(sizes(&files, 100), [(good.hash, size)]);
        }
    }
}
