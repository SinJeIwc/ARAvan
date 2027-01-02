//! Files on the disk of this computer, each under its hash.
//!
//! What lies here is never trusted because it is here: the disk may be damaged
//! and the light may have gone out in the middle of writing. Pieces are checked
//! again whenever they are given to others or a download goes on.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use aravan_protocol::{BlobHash, MAX_FILE_BYTES, PIECE_BYTES, PieceHasher, Pieces, Stock};

use super::Lying;

/// What is added to the name of a file that is not whole yet.
const PART: &str = ".part";
/// The hashes of the pieces. A file of one piece does without them.
const PIECES: &str = ".pieces";
/// What a voice note in it says, once somebody has had it listened to. It
/// lies beside the recording and goes away together with it.
const HEARD: &str = ".heard";
/// The names of files that are still being copied begin with this.
const COPY: &str = "new-";

pub(crate) struct Shelf {
    folder: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Whole files and their sizes.
    here: HashMap<BlobHash, u64>,
    begun: HashMap<BlobHash, Begun>,
    /// How many [`Held`] there are.
    held: HashMap<BlobHash, usize>,
    /// Those that were let go since the list of wanted files was asked for.
    released: HashSet<BlobHash>,
    copies: u64,
    /// The file that was given to someone last. Its pieces are asked for one
    /// after another.
    recent: Option<Arc<Pieces>>,
}

struct Begun {
    /// How much the disk keeps free for it.
    size: u64,
    /// `None` if nobody has gone on with it since the start of the program.
    part: Option<Arc<Part>>,
}

/// A file that has come in part.
pub(crate) struct Part {
    pub pieces: Arc<Pieces>,
    disk: Mutex<File>,
    /// Numbers of the pieces that are still to come.
    left: Mutex<BTreeSet<u64>>,
}

/// Keeps a file here although no message has it yet.
pub(crate) struct Held {
    shelf: Arc<Shelf>,
    pub hash: BlobHash,
    pub size: u64,
}

impl Shelf {
    /// The folder appears with the first file.
    pub fn open(folder: PathBuf) -> io::Result<Shelf> {
        let mut state = State::default();
        let mut beside = vec![];
        let entries = match std::fs::read_dir(&folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            entries => Some(entries?),
        };
        for entry in entries.into_iter().flatten() {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with(COPY) {
                std::fs::remove_file(entry.path())?;
            }
            let Some((file, ending)) = parse(&name) else {
                continue;
            };
            let size = entry.metadata()?.len();
            match ending {
                "" => drop(state.here.insert(file, size)),
                PART => drop(state.begun.insert(file, Begun { size, part: None })),
                PIECES | HEARD => beside.push((file, ending.to_owned())),
                _ => {}
            }
        }
        let shelf = Shelf {
            folder,
            state: Mutex::default(),
        };
        for (file, ending) in beside {
            if !state.here.contains_key(&file) && !state.begun.contains_key(&file) {
                std::fs::remove_file(shelf.path(&file, &ending))?;
            }
        }
        *shelf.state.lock().unwrap() = state;
        Ok(shelf)
    }

    fn path(&self, file: &BlobHash, ending: &str) -> PathBuf {
        self.folder.join(name(file) + ending)
    }

    /// Makes a copy: the original may be changed or deleted.
    pub fn add(self: &Arc<Self>, source: &mut impl Read) -> io::Result<Held> {
        std::fs::create_dir_all(&self.folder)?;
        let copy = {
            let mut state = self.state.lock().unwrap();
            state.copies += 1;
            self.folder.join(format!("{COPY}{}", state.copies))
        };
        let added = self.copy(source, &copy);
        if added.is_err() {
            let _ = std::fs::remove_file(&copy);
        }
        added
    }

    fn copy(self: &Arc<Self>, source: &mut impl Read, copy: &Path) -> io::Result<Held> {
        let mut disk = File::create(copy)?;
        let mut hasher = PieceHasher::default();
        let mut buffer = vec![0; 256 * 1024];
        loop {
            let len = match source.read(&mut buffer) {
                Ok(0) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                len => len?,
            };
            hasher.update(&buffer[..len]);
            if hasher.size() > MAX_FILE_BYTES {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            disk.write_all(&buffer[..len])?;
        }
        disk.sync_all()?;
        drop(disk);
        let pieces = hasher.finish();
        let (hash, size) = (pieces.file(), pieces.size());
        self.keep_pieces(&pieces)?;

        let mut state = self.state.lock().unwrap();
        if state.here.insert(hash, size).is_some() {
            std::fs::remove_file(copy)?;
        } else {
            if let Err(e) = std::fs::rename(copy, self.path(&hash, "")) {
                state.here.remove(&hash);
                return Err(e);
            }
            if state.begun.remove(&hash).is_some() {
                remove(&self.path(&hash, PART));
            }
        }
        *state.held.entry(hash).or_default() += 1;
        Ok(Held {
            shelf: self.clone(),
            hash,
            size,
        })
    }

    fn keep_pieces(&self, pieces: &Pieces) -> io::Result<()> {
        if pieces.count() == 1 {
            return Ok(());
        }
        let mut bytes = pieces.size().to_le_bytes().to_vec();
        bytes.extend(pieces.to_bytes());
        std::fs::write(self.path(&pieces.file(), PIECES), bytes)
    }

    fn kept_pieces(&self, file: &BlobHash) -> Option<Pieces> {
        let bytes = std::fs::read(self.path(file, PIECES)).ok()?;
        let (size, hashes) = bytes.split_first_chunk()?;
        Pieces::check(*file, u64::from_le_bytes(*size), hashes)
    }

    /// Whole files and how large they are.
    pub fn here(&self) -> HashMap<BlobHash, u64> {
        self.state.lock().unwrap().here.clone()
    }

    pub fn lying(&self) -> Lying {
        let state = self.state.lock().unwrap();
        let begun = state.begun.iter().map(|(file, begun)| (*file, begun.size));
        Lying {
            whole: state.here.clone(),
            begun: begun.collect(),
        }
    }

    /// How many bytes all of them take.
    pub fn all(&self) -> u64 {
        self.state.lock().unwrap().here.values().sum()
    }

    /// How many bytes the disk still has place for.
    pub fn free_space(&self) -> io::Result<u64> {
        // Our own folder is made only for the first file.
        let mut there = self.folder.ancestors().filter(|folder| folder.exists());
        fs4::available_space(there.next().unwrap_or(&self.folder))
    }

    /// `None` if the file is not here, or not whole.
    pub fn size(&self, file: &BlobHash) -> Option<u64> {
        self.state.lock().unwrap().here.get(file).copied()
    }

    /// The download that is going on, if there is one.
    pub fn part(&self, file: &BlobHash) -> Option<Arc<Part>> {
        self.state.lock().unwrap().begun.get(file)?.part.clone()
    }

    pub fn read(&self, file: &BlobHash) -> io::Result<File> {
        File::open(self.path(file, ""))
    }

    /// What a voice note says in words, as far as it has been listened to
    /// here. Nobody else knows it: every computer has the recording and makes
    /// its own text of it.
    pub fn heard(&self, file: &BlobHash) -> Option<String> {
        String::from_utf8(std::fs::read(self.path(file, HEARD)).ok()?).ok()
    }

    /// Writes it down so that nobody has to wait for it a second time.
    pub fn keep_heard(&self, file: &BlobHash, said: &str) -> io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        std::fs::write(self.path(file, HEARD), said)
    }

    /// What we can give to others.
    pub fn stock(&self, file: &BlobHash) -> Option<Stock> {
        if let Some(part) = self.part(file) {
            let left = part.left.lock().unwrap();
            let come = (0..part.pieces.count()).filter(|number| !left.contains(number));
            return Some(Stock::new(part.pieces.size(), come));
        }
        let size = self.size(file)?;
        let last = size.div_ceil(PIECE_BYTES as u64).max(1) - 1;
        Some(Stock {
            size,
            pieces: vec![(0, last)],
        })
    }

    pub fn pieces(&self, file: &BlobHash) -> Option<Arc<Pieces>> {
        if let Some(part) = self.part(file) {
            return Some(part.pieces.clone());
        }
        let size = self.size(file)?;
        let recent = self.state.lock().unwrap().recent.clone();
        if let Some(recent) = recent.filter(|recent| recent.file() == *file) {
            return Some(recent);
        }
        let known = match size <= PIECE_BYTES as u64 {
            true => Pieces::check(*file, size, &[]),
            false => self.kept_pieces(file),
        };
        let pieces = match known.filter(|pieces| pieces.size() == size) {
            Some(pieces) => pieces,
            // It is easier to count them again than to download the file.
            None => match self.count_pieces(file) {
                Ok(pieces) if pieces.file() == *file => pieces,
                _ => {
                    self.damaged(file);
                    return None;
                }
            },
        };
        let pieces = Arc::new(pieces);
        self.state.lock().unwrap().recent = Some(pieces.clone());
        Some(pieces)
    }

    fn count_pieces(&self, file: &BlobHash) -> io::Result<Pieces> {
        let mut disk = self.read(file)?;
        let mut hasher = PieceHasher::default();
        let mut buffer = vec![0; PIECE_BYTES];
        loop {
            match disk.read(&mut buffer)? {
                0 => break,
                len => hasher.update(&buffer[..len]),
            }
        }
        let pieces = hasher.finish();
        if pieces.file() == *file {
            self.keep_pieces(&pieces)?;
        }
        Ok(pieces)
    }

    pub fn piece(&self, file: &BlobHash, number: u64) -> Option<Vec<u8>> {
        let pieces = self.pieces(file)?;
        if number >= pieces.count() {
            return None;
        }
        if let Some(part) = self.part(file) {
            if part.left.lock().unwrap().contains(&number) {
                return None;
            }
            let disk = File::open(self.path(file, PART)).ok()?;
            return read_piece(&disk, &pieces, number).ok()?;
        }
        let read = self.read(file);
        let piece = read.and_then(|disk| read_piece(&disk, &pieces, number));
        let piece = piece.ok().flatten();
        if piece.is_none() {
            self.damaged(file);
        }
        piece
    }

    /// The file has changed on the disk. What is left of it may still be good
    /// for a download.
    fn damaged(&self, file: &BlobHash) {
        tracing::warn!(?file, "a file on the disk is damaged");
        let mut state = self.state.lock().unwrap();
        if let Some(size) = state.here.remove(file) {
            state.recent = None;
            if std::fs::rename(self.path(file, ""), self.path(file, PART)).is_ok() {
                state.begun.insert(*file, Begun { size, part: None });
            }
        }
    }

    /// Goes on with a download that was cut short. `None` if there is nothing
    /// to go on with, or nothing left to download.
    pub fn resume(&self, file: &BlobHash) -> io::Result<Option<Arc<Part>>> {
        match self.state.lock().unwrap().begun.get(file) {
            None => return Ok(None),
            Some(Begun {
                part: Some(part), ..
            }) if !part.left.lock().unwrap().is_empty() => {
                return Ok(Some(part.clone()));
            }
            _ => {}
        }
        let path = self.path(file, PART);
        let disk = File::options().read(true).write(true).open(path)?;
        let size = disk.metadata()?.len();
        let pieces = match size <= PIECE_BYTES as u64 {
            true => Pieces::check(*file, size, &[]),
            false => self.kept_pieces(file),
        };
        let mut left = BTreeSet::new();
        if let Some(pieces) = &pieces {
            for number in 0..pieces.count() {
                if read_piece(&disk, pieces, number)?.is_none() {
                    left.insert(number);
                }
            }
        }
        let count = pieces.as_ref().map_or(0, Pieces::count);
        let mut state = self.state.lock().unwrap();
        let Some(pieces) = pieces.filter(|_| left.len() as u64 != count) else {
            // Beginning anew is no worse.
            state.begun.remove(file);
            return Ok(None);
        };
        let is_whole = left.is_empty();
        let part = Arc::new(Part {
            pieces: Arc::new(pieces),
            disk: Mutex::new(disk),
            left: Mutex::new(left),
        });
        state.begun.insert(*file, Begun::with(&part));
        drop(state);
        if is_whole {
            self.finish(&part)?;
            return Ok(None);
        }
        Ok(Some(part))
    }

    pub fn begin(&self, pieces: Pieces) -> io::Result<Arc<Part>> {
        std::fs::create_dir_all(&self.folder)?;
        let file = pieces.file();
        self.keep_pieces(&pieces)?;
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(true);
        let disk = options.open(self.path(&file, PART))?;
        // If there is no room for it, it is better to know now.
        disk.set_len(pieces.size())?;
        let part = Arc::new(Part {
            disk: Mutex::new(disk),
            left: Mutex::new((0..pieces.count()).collect()),
            pieces: Arc::new(pieces),
        });
        let mut state = self.state.lock().unwrap();
        state.begun.insert(file, Begun::with(&part));
        Ok(part)
    }

    /// Returns `false` if this is not the right piece.
    pub fn put(&self, part: &Arc<Part>, number: u64, piece: &[u8]) -> io::Result<bool> {
        if !part.pieces.fits(number, piece) {
            return Ok(false);
        }
        let mut disk = part.disk.lock().unwrap();
        if !part.left.lock().unwrap().contains(&number) {
            return Ok(true);
        }
        disk.seek(SeekFrom::Start(number * PIECE_BYTES as u64))?;
        disk.write_all(piece)?;
        let is_whole = {
            let mut left = part.left.lock().unwrap();
            left.remove(&number);
            left.is_empty()
        };
        if is_whole {
            disk.sync_all()?;
            self.finish(part)?;
        }
        Ok(true)
    }

    fn finish(&self, part: &Arc<Part>) -> io::Result<()> {
        let file = part.pieces.file();
        let mut state = self.state.lock().unwrap();
        // It may have been deleted in the meantime.
        let begun = state.begun.get(&file).and_then(|it| it.part.as_ref());
        if begun.is_some_and(|begun| Arc::ptr_eq(begun, part)) {
            std::fs::rename(self.path(&file, PART), self.path(&file, ""))?;
            state.begun.remove(&file);
            state.here.insert(file, part.pieces.size());
        }
        Ok(())
    }

    /// To be called before the list for [`Shelf::keep_only`] is made. A
    /// message may be sent after that, and the list does not have its files.
    pub fn before_the_list(&self) {
        self.state.lock().unwrap().released.clear();
    }

    /// Deletes everything else, except what is held or was held a moment ago.
    /// Returns what it was.
    pub fn keep_only(&self, wanted: &HashSet<BlobHash>) -> Vec<BlobHash> {
        let mut state = self.state.lock().unwrap();
        let mut unwanted: Vec<_> = state.here.keys().chain(state.begun.keys()).collect();
        let is_held = |file| state.held.contains_key(file) || state.released.contains(file);
        unwanted.retain(|file| !wanted.contains(file) && !is_held(file));
        let unwanted: Vec<BlobHash> = unwanted.into_iter().copied().collect();
        for file in &unwanted {
            state.here.remove(file);
            state.begun.remove(file);
            for ending in ["", PART, PIECES, HEARD] {
                remove(&self.path(file, ending));
            }
        }
        unwanted
    }
}

impl Begun {
    fn with(part: &Arc<Part>) -> Begun {
        Begun {
            size: part.pieces.size(),
            part: Some(part.clone()),
        }
    }
}

impl Part {
    /// How many pieces are still to come.
    pub fn left(&self) -> usize {
        self.left.lock().unwrap().len()
    }

    /// How many bytes are here.
    pub fn come(&self) -> u64 {
        let left = self.left.lock().unwrap();
        let last = self.pieces.count() - 1;
        let mut come = (self.pieces.count() - left.len() as u64) * PIECE_BYTES as u64;
        if !left.contains(&last) {
            come -= (PIECE_BYTES - self.pieces.len_of(last)) as u64;
        }
        come
    }

    /// The first pieces that are missing and pass the filter.
    pub fn next(&self, count: usize, filter: impl FnMut(&u64) -> bool) -> Vec<u64> {
        let left = self.left.lock().unwrap();
        left.iter().copied().filter(filter).take(count).collect()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut state = self.shelf.state.lock().unwrap();
        if let Some(count) = state.held.get_mut(&self.hash) {
            *count -= 1;
            if *count == 0 {
                state.held.remove(&self.hash);
                state.released.insert(self.hash);
            }
        }
    }
}

/// `None` if the bytes on the disk are not this piece.
fn read_piece(mut disk: &File, pieces: &Pieces, number: u64) -> io::Result<Option<Vec<u8>>> {
    let mut piece = vec![0; pieces.len_of(number)];
    disk.seek(SeekFrom::Start(number * PIECE_BYTES as u64))?;
    match disk.read_exact(&mut piece) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        read => read.map(|()| pieces.fits(number, &piece).then_some(piece)),
    }
}

/// What cannot be deleted now is found again at the next start.
fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            tracing::warn!("cannot delete a file: {e}");
        }
        _ => {}
    }
}

fn name(file: &BlobHash) -> String {
    file.0.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn parse(name: &str) -> Option<(BlobHash, &str)> {
    let (hex, ending) = name.split_at_checked(64)?;
    let mut hash = [0; 32];
    for (byte, digits) in hash.iter_mut().zip(hex.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
    }
    Some((BlobHash(hash), ending))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn left(part: &Part) -> Vec<u64> {
        part.next(usize::MAX, |_| true)
    }

    fn shelf(dir: &TempDir) -> Arc<Shelf> {
        Arc::new(Shelf::open(dir.path().join("files")).unwrap())
    }

    fn whole(shelf: &Shelf) -> HashSet<BlobHash> {
        shelf.here().into_keys().collect()
    }

    fn bytes(pieces: usize) -> Vec<u8> {
        let size = pieces * PIECE_BYTES - 5;
        (0..size).map(|i| (i / 1000 % 251) as u8).collect()
    }

    fn pieces_of(file: &[u8]) -> Pieces {
        let mut hasher = PieceHasher::default();
        hasher.update(file);
        hasher.finish()
    }

    fn put(shelf: &Shelf, part: &Arc<Part>, file: &[u8], numbers: &[usize]) {
        for &number in numbers {
            let piece = file.chunks(PIECE_BYTES).nth(number).unwrap();
            assert!(shelf.put(part, number as u64, piece).unwrap());
        }
    }

    /// Names of what lies in the folder, without the hashes.
    fn lying(dir: &TempDir) -> Vec<String> {
        let Ok(folder) = std::fs::read_dir(dir.path().join("files")) else {
            return vec![];
        };
        let names = folder.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.map(|name| name[64..].to_string()).collect();
        names.sort();
        names
    }

    fn damage(dir: &TempDir, name: &str, at: usize) {
        let path = dir.path().join("files").join(name);
        let mut file = File::options().write(true).open(path).unwrap();
        file.seek(SeekFrom::Start(at as u64)).unwrap();
        file.write_all(b"???").unwrap();
    }

    #[test]
    fn file_is_kept_under_its_hash() {
        let dir = tempfile::tempdir().unwrap();
        assert!(shelf(&dir).here().is_empty());
        for file in [vec![], b"abc".to_vec(), bytes(1), bytes(3)] {
            let hash = BlobHash::of(&file);
            let held = shelf(&dir).add(&mut &file[..]).unwrap();
            assert_eq!((held.hash, held.size), (hash, file.len() as u64));
            let shelf = shelf(&dir);
            assert_eq!(shelf.size(&hash), Some(file.len() as u64));
            let pieces = shelf.pieces(&hash).unwrap();
            assert_eq!(*pieces, pieces_of(&file));
            assert_eq!(
                shelf.stock(&hash).unwrap().pieces,
                [(0, pieces.count() - 1)]
            );
            let whole = (0..pieces.count()).flat_map(|n| shelf.piece(&hash, n).unwrap());
            assert!(whole.eq(file.iter().copied()));
            let mut read = vec![];
            shelf.read(&hash).unwrap().read_to_end(&mut read).unwrap();
            assert!(read == file);
        }
        assert_eq!(lying(&dir), ["", "", "", "", ".pieces"]);
        assert_eq!(shelf(&dir).size(&BlobHash([1; 32])), None);
        assert_eq!(shelf(&dir).stock(&BlobHash([1; 32])), None);
        assert_eq!(shelf(&dir).piece(&BlobHash([1; 32]), 0), None);
    }

    #[test]
    fn download_goes_on_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = bytes(5);
        let hash = BlobHash::of(&file);
        let first = shelf(&dir);
        let part = first.begin(pieces_of(&file)).unwrap();
        assert_eq!(left(&part), [0, 1, 2, 3, 4]);
        put(&first, &part, &file, &[0, 3, 4]);
        assert_eq!(first.size(&hash), None, "it is not whole");
        let come = 3 * PIECE_BYTES as u64 - 5;
        assert_eq!((part.come(), part.left()), (come, 2));
        let begun = |shelf: &Shelf| shelf.lying().begun;
        let whole = HashMap::from([(hash, file.len() as u64)]);
        assert_eq!(begun(&first), whole, "there has to be place for all of it");
        // Others can take what we have already.
        assert_eq!(first.stock(&hash).unwrap().pieces, [(0, 0), (3, 4)]);
        assert_eq!(
            first.piece(&hash, 3).unwrap(),
            file[3 * PIECE_BYTES..][..PIECE_BYTES]
        );
        assert_eq!(first.piece(&hash, 1), None);
        assert_eq!(first.pieces(&hash).as_deref(), Some(&*part.pieces));
        drop((part, first));

        damage(&dir, &format!("{}.part", name(&hash)), 3 * PIECE_BYTES + 9);
        let second = shelf(&dir);
        assert_eq!(begun(&second), whole);
        let part = second.resume(&hash).unwrap().unwrap();
        assert_eq!(left(&part), [1, 2, 3], "the damaged one is asked for again");
        put(&second, &part, &file, &[3, 1, 2]);
        assert_eq!(left(&part), [0; 0]);
        assert_eq!(second.size(&hash), Some(file.len() as u64));
        assert_eq!(lying(&dir), ["", ".pieces"]);
        assert!(std::fs::read(dir.path().join("files").join(name(&hash))).unwrap() == file);
        assert!(second.resume(&hash).unwrap().is_none());
    }

    #[test]
    fn whole_part_is_finished_on_resume() {
        let dir = tempfile::tempdir().unwrap();
        let file = bytes(2);
        let hash = BlobHash::of(&file);
        let first = shelf(&dir);
        let part = first.begin(pieces_of(&file)).unwrap();
        put(&first, &part, &file, &[0]);
        drop((part, first));
        // The light went out after the last piece, before it got its name.
        let path = dir
            .path()
            .join("files")
            .join(format!("{}.part", name(&hash)));
        std::fs::write(path, &file).unwrap();
        let second = shelf(&dir);
        assert!(second.resume(&hash).unwrap().is_none());
        assert_eq!(second.size(&hash), Some(file.len() as u64));
    }

    #[test]
    fn wrong_piece_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let file = b"small".to_vec();
        let shelf = shelf(&dir);
        let part = shelf.begin(pieces_of(&file)).unwrap();
        assert!(!shelf.put(&part, 0, b"Small").unwrap());
        assert!(!shelf.put(&part, 1, b"small").unwrap());
        assert_eq!(
            (shelf.size(&BlobHash::of(&file)), left(&part)),
            (None, vec![0])
        );
        assert!(shelf.put(&part, 0, b"small").unwrap());
        assert!(
            shelf.put(&part, 0, b"small").unwrap(),
            "from someone else too"
        );
        assert_eq!(shelf.size(&BlobHash::of(&file)), Some(5));
    }

    #[test]
    fn only_wanted_files_stay() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = shelf(&dir);
        let held = shelf.add(&mut &b"held"[..]).unwrap();
        let again = shelf.add(&mut &b"held"[..]).unwrap();
        let wanted = shelf.add(&mut &b"wanted"[..]).unwrap().hash;
        let old = shelf.add(&mut &bytes(2)[..]).unwrap().hash;
        let part = shelf.begin(pieces_of(b"part")).unwrap();
        shelf.before_the_list();
        shelf.keep_only(&HashSet::from([wanted]));
        assert_eq!(whole(&shelf), HashSet::from([wanted, held.hash]));
        assert_eq!(shelf.size(&old), None);
        assert_eq!(lying(&dir), ["", ""]);
        // The last piece has been on its way.
        shelf.put(&part, 0, b"part").unwrap();
        assert_eq!(shelf.size(&BlobHash::of(b"part")), None);
        assert_eq!(lying(&dir), ["", ""]);
        drop(again);
        shelf.before_the_list();
        shelf.keep_only(&HashSet::new());
        assert_eq!(whole(&shelf), HashSet::from([held.hash]));
        drop(held);
        shelf.before_the_list();
        shelf.keep_only(&HashSet::new());
        assert_eq!(lying(&dir), [""; 0]);
    }

    /// What a voice note says is of no use without the note, and a text that
    /// outlived its recording would be read by nobody and deleted by nothing.
    #[test]
    fn what_a_note_says_lives_and_dies_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let here = shelf(&dir);
        let note = here.add(&mut &b"a note"[..]).unwrap().hash;
        assert_eq!(here.heard(&note), None, "nobody has listened yet");
        here.keep_heard(&note, "привет, я опоздаю").unwrap();
        assert_eq!(here.heard(&note).as_deref(), Some("привет, я опоздаю"));
        assert_eq!(
            shelf(&dir).heard(&note).as_deref(),
            Some("привет, я опоздаю"),
            "and after a restart too"
        );
        here.before_the_list();
        here.keep_only(&HashSet::new());
        assert_eq!(here.heard(&note), None);
        assert_eq!(lying(&dir), [""; 0]);

        // One left over from a note that is gone goes at the next start.
        here.keep_heard(&note, "и снова").unwrap();
        assert_eq!(shelf(&dir).heard(&note), None);
    }

    /// The message with it was written after the list had been made.
    #[test]
    fn file_that_is_being_sent_is_not_tidied_away() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = shelf(&dir);
        let before = shelf.add(&mut &b"before"[..]).unwrap();
        shelf.before_the_list();
        let after = shelf.add(&mut &b"after"[..]).unwrap();
        let both = HashSet::from([before.hash, after.hash]);
        drop((before, after));
        shelf.keep_only(&HashSet::new());
        assert_eq!(whole(&shelf), both);
    }

    #[test]
    fn leftovers_of_the_last_run_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let first = shelf(&dir);
        first.begin(pieces_of(&bytes(2))).unwrap();
        let folder = dir.path().join("files");
        std::fs::write(folder.join("new-0"), b"half a copy").unwrap();
        std::fs::write(folder.join("заметки.txt"), "не наше").unwrap();
        let second = shelf(&dir);
        second.keep_only(&HashSet::new());
        let mut left = std::fs::read_dir(folder).unwrap();
        assert_eq!(left.next().unwrap().unwrap().file_name(), "заметки.txt");
        assert!(left.next().is_none());
    }

    #[test]
    fn damaged_file_is_not_given_to_others() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = shelf(&dir);
        let small = shelf.add(&mut &b"small file"[..]).unwrap().hash;
        let large = shelf.add(&mut &bytes(3)[..]).unwrap().hash;
        damage(&dir, &name(&small), 1);
        damage(&dir, &name(&large), PIECE_BYTES);
        assert!(shelf.piece(&large, 0).is_some());
        assert_eq!(shelf.piece(&large, 1), None);
        assert_eq!(shelf.piece(&small, 0), None);
        assert!(shelf.here().is_empty(), "they are not whole any more");
        assert_eq!(lying(&dir), [".part", ".part", ".pieces"]);
        let part = shelf.resume(&large).unwrap().unwrap();
        assert_eq!(left(&part), [1], "the rest does not have to come again");
    }
}
