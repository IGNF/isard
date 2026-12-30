//! isard's two caches (the `Cache` port): `DiskCache`, a folder with one file per entry, and `MemoryCache`, for an
//! application that gives no folder. Both hold a budget in bytes and let go of the least recently used entries first.

use super::{console, locked};
use crate::fnv1a;
use crate::ports::cache::Cache;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, DirBuilder, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

/// How the name of an entry's file ends
const ENTRY_SUFFIX: &str = ".isard-entry";
/// How the name of a file being written ends
const PARTIAL_SUFFIX: &str = ".isard-partial";
/// A partial file older than this was left by a process that stopped while writing it
const ABANDONED: Duration = Duration::from_hours(1);
/// A file dated further ahead than this was written before the clock was set back; closer, it was written since the
/// time was read, or by another machine whose clock is a little ahead
const CLOCK_GAP: Duration = Duration::from_mins(1);
/// How long the uses of the entries are gathered before a thread notes them on their files: noted by the read itself,
/// they make a hit twice as long (25 µs rather than 12)
const NOTING_DELAY: Duration = Duration::from_secs(1);

/// The share of a cache's budget one entry may take, an eighth: one city model or one video does not empty it of the
/// map's tiles
const LARGEST_SHARE: u64 = 8;

/// A cache in a folder, one file per entry, shared by several processes if need be. A file's name is a hash of its
/// key, so the URLs asked are not written on disk (an answer may hold others, as a style or a TileJSON does). Its
/// modification time stands for its last use, so that there is no index to keep in step with the files. Only files
/// named as this cache names them are ever deleted.
///
/// The key itself is not checked: two URLs of one hash, one chance in 10¹⁰ among 40,000 entries, would give each
/// other's answers. The hash resists chance, not intent: the cache trusts the URLs it is given. Processes sharing the folder each count what they write alone, so that together they may pass the
/// budget until one of them trims it
pub struct DiskCache(Arc<Folder>);

impl DiskCache {
    /// The cache in `folder`, created if needed, which holds about `budget` bytes: past it, a thread deletes the
    /// least recently used entries until a tenth of the budget is free
    #[must_use]
    pub fn new(folder: PathBuf, budget: u64) -> Self {
        let folder = Arc::new(Folder::new(folder, budget));

        if let Err(error) = folder.create() {
            folder.report(&folder.path, &error);
        }

        // What earlier runs left is counted without making the application wait
        Folder::start_trimming(&folder);

        Self(folder)
    }
}

impl Cache for DiskCache {
    fn largest_entry(&self) -> usize {
        usize::try_from(self.0.budget / LARGEST_SHARE).unwrap_or(usize::MAX)
    }

    fn read(&self, key: &str) -> Option<Vec<u8>> {
        let hash = fnv1a(key.as_bytes());
        let path = self.0.entry(hash);

        match fs::read(&path) {
            Ok(entry) => {
                Folder::note_use(&self.0, hash);

                Some(entry)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => {
                self.0.report(&path, &error);

                None
            }
        }
    }

    fn write(&self, key: &str, entry: &[u8]) {
        let hash = fnv1a(key.as_bytes());

        match self.0.write_entry(hash, entry) {
            Ok(true) => Folder::start_trimming(&self.0),
            Ok(false) => {}
            Err(error) => self.0.report(&self.0.entry(hash), &error),
        }
    }

    fn remove(&self, key: &str) {
        self.0.delete(&self.0.entry(fnv1a(key.as_bytes())));
    }
}

/// The folder of a `DiskCache`, which its threads share
struct Folder {
    path: PathBuf,
    budget: u64,
    /// Bytes of the entries at the last trimming, and of those written since
    bytes: AtomicU64,
    /// Whether a thread is trimming the folder
    trimming: AtomicBool,
    uses: Mutex<Uses>,
    /// Whether an error was reported: a full disk would fail each tile
    reported: AtomicBool,
}

/// The entries used, by the hash of their key
#[derive(Default)]
struct Uses {
    /// Those used since the last trimming: an entry's use is noted once between two trimmings, which delete first what
    /// was not used since the one before
    since_trimming: HashSet<u64>,
    /// Those whose files do not say so yet
    to_note: Vec<u64>,
}

impl Folder {
    fn new(path: PathBuf, budget: u64) -> Self {
        Self {
            path,
            budget,
            bytes: AtomicU64::new(0),
            trimming: AtomicBool::new(false),
            uses: Mutex::default(),
            reported: AtomicBool::new(false),
        }
    }

    /// Creates the folder, which its user alone can read: the answers may be of private services
    fn create(&self) -> io::Result<()> {
        let mut builder = DirBuilder::new();

        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);

        builder.recursive(true).create(&self.path)
    }

    /// The file of the entry whose key hashes to `hash`
    fn entry(&self, hash: u64) -> PathBuf {
        self.path.join(format!("{hash:016x}{ENTRY_SUFFIX}"))
    }

    /// Remembers that an entry was read, and has a thread note it on its file if its use was not since the last
    /// trimming
    fn note_use(folder: &Arc<Self>, hash: u64) {
        let mut uses = locked(&folder.uses);

        if !uses.since_trimming.insert(hash) {
            return;
        }

        uses.to_note.push(hash);

        // A thread already waits to note those before it
        if uses.to_note.len() > 1 {
            return;
        }

        drop(uses);

        let noting = folder.clone();

        folder.start_thread(move || {
            std::thread::sleep(NOTING_DELAY);
            noting.write_uses();
        });
    }

    /// Notes on their files the uses gathered
    fn write_uses(&self) {
        let used = std::mem::take(&mut locked(&self.uses).to_note);
        let now = SystemTime::now();

        for hash in used {
            let path = self.entry(hash);
            // Opened to write: Windows changes a file's times no other way
            let noted = File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(now));

            if let Err(error) = noted
                && error.kind() != ErrorKind::NotFound
            {
                self.report(&path, &error);
            }
        }
    }

    /// Writes an entry whole or not at all: into a partial file, then renamed, so that no thread or process reads half
    /// of it. One larger than the budget is not kept, nor what it replaces. Whether the folder is past its budget
    fn write_entry(&self, hash: u64, entry: &[u8]) -> io::Result<bool> {
        /// Tells this process's partial files from those of any other, whose id may be the same (in a container, or
        /// on another machine sharing the folder)
        static PROCESS: LazyLock<u64> = LazyLock::new(|| RandomState::new().hash_one(std::process::id()));
        /// Numbers the partial files of this process, whose caches may share a folder
        static NEXT_PARTIAL: AtomicU64 = AtomicU64::new(0);

        let size = entry.len() as u64;

        if size > self.budget {
            self.delete(&self.entry(hash));

            return Ok(false);
        }

        let number = NEXT_PARTIAL.fetch_add(1, Ordering::Relaxed);
        let partial = self.path.join(format!("{:016x}-{number}{PARTIAL_SUFFIX}", *PROCESS));
        let write = || {
            let mut options = File::options();

            // Its user's alone, in a folder made by something else too
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

            options
                .write(true)
                .create(true)
                .truncate(true)
                .open(&partial)
                .and_then(|mut file| file.write_all(entry))
                .and_then(|()| fs::rename(&partial, self.entry(hash)))
        };
        let written = write().or_else(|error| {
            // The folder was deleted since: a cache may be, at any time
            if error.kind() == ErrorKind::NotFound {
                self.create().and_then(|()| write())
            } else {
                Err(error)
            }
        });

        if written.is_err() {
            self.delete(&partial);
        }
        written?;

        // Its file has just been dated
        locked(&self.uses).since_trimming.insert(hash);

        Ok(self.bytes.fetch_add(size, Ordering::Relaxed) + size > self.budget)
    }

    /// Trims the folder on a thread of its own, unless one is at it
    fn start_trimming(folder: &Arc<Self>) {
        if folder.trimming.swap(true, Ordering::Relaxed) {
            return;
        }

        let trimmed = folder.clone();

        folder.start_thread(move || {
            if let Err(error) = trimmed.trim() {
                trimmed.report(&trimmed.path, &error);
            }
            trimmed.trimming.store(false, Ordering::Relaxed);
        });
    }

    /// Runs `work` on a thread of its own. Without one, the uses are not noted, or the folder not trimmed, for the rest
    /// of the run: said once, as the other failures
    fn start_thread(&self, work: impl FnOnce() + Send + 'static) {
        let started = std::thread::Builder::new().name("isard cache".to_owned()).spawn(work);

        if let Err(error) = started {
            self.report(&self.path, &error);
        }
    }

    /// Counts the entries, deletes the partial files a stopped process left and, past the budget, the least recently
    /// used entries until a tenth of the budget is free
    fn trim(&self) -> io::Result<()> {
        self.write_uses();
        locked(&self.uses).since_trimming.clear();
        // The entries written from here on are counted on top of what the folder holds now
        self.bytes.store(0, Ordering::Relaxed);

        let now = SystemTime::now();
        let mut entries = Vec::new();
        let mut held = 0;

        let files = match fs::read_dir(&self.path) {
            // Deleted while running: the next entry written makes it again
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            files => files?,
        };

        for file in files {
            let file = file?;
            let name = file.file_name();
            let Some(name) = name.to_str() else { continue };

            if !is_entry(name) && !is_partial(name) {
                continue;
            }

            // Another process may have deleted it since it was listed
            let Ok(metadata) = file.metadata() else { continue };

            if !metadata.is_file() {
                continue;
            }

            let age = age(metadata.modified()?, now);

            if is_entry(name) {
                held += metadata.len();
                entries.push((Reverse(age), metadata.len(), file.path()));
            } else if age > ABANDONED {
                self.delete(&file.path());
            }
        }

        if held > self.budget {
            entries.sort_unstable();

            for (_, size, path) in entries {
                if held <= self.budget / 10 * 9 {
                    break;
                }

                self.delete(&path);
                held -= size;
            }
        }

        self.bytes.fetch_add(held, Ordering::Relaxed);

        Ok(())
    }

    /// Deletes a file, unless it is already gone (never written, or deleted by another process)
    fn delete(&self, path: &Path) {
        if let Err(error) = fs::remove_file(path)
            && error.kind() != ErrorKind::NotFound
        {
            self.report(path, &error);
        }
    }

    /// Says once that the cache does not work as it should
    fn report(&self, path: &Path, error: &io::Error) {
        if !self.reported.swap(true, Ordering::Relaxed) {
            console::warn(&format!(
                "isard: the network's cache fails, further failures are not reported: {}: {error}",
                path.display()
            ));
        }
    }
}

/// The time since `last_use`. A date ahead of `now` says nothing of it: the longest, so that the file does not stay for
/// ever
fn age(last_use: SystemTime, now: SystemTime) -> Duration {
    match now.duration_since(last_use) {
        Ok(age) => age,
        Err(ahead) if ahead.duration() > CLOCK_GAP => Duration::MAX,
        Err(_) => Duration::ZERO,
    }
}

/// Whether a file's name is one this cache gives an entry: a hash, then its suffix
fn is_entry(name: &str) -> bool {
    name.strip_suffix(ENTRY_SUFFIX).is_some_and(is_hash)
}

/// Whether a file's name is one this cache gives a partial file: its process's hash, a number, then its suffix
fn is_partial(name: &str) -> bool {
    name.strip_suffix(PARTIAL_SUFFIX)
        .and_then(|stem| stem.split_once('-'))
        .is_some_and(|(process, number)| is_hash(process) && number.parse::<u64>().is_ok())
}

/// Whether `text` is 64 bits as this cache writes them: 16 hexadecimal digits
fn is_hash(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A cache in memory, gone with the process
pub struct MemoryCache {
    budget: usize,
    entries: Mutex<Entries>,
}

/// The entries in memory, and the order they were last used in
#[derive(Default)]
struct Entries {
    /// Each entry's bytes and the number of its last use, by key
    by_key: HashMap<String, (Arc<[u8]>, u64)>,
    /// The keys by the number of their last use
    by_use: BTreeMap<u64, String>,
    bytes: usize,
    next_use: u64,
}

impl Entries {
    fn remove(&mut self, key: &str) -> Option<Arc<[u8]>> {
        let (entry, last_use) = self.by_key.remove(key)?;

        self.by_use.remove(&last_use);
        self.bytes -= entry.len();

        Some(entry)
    }

    /// Holds `entry` as the last one used
    fn insert(&mut self, key: &str, entry: Arc<[u8]>) {
        self.remove(key);
        self.bytes += entry.len();
        self.by_use.insert(self.next_use, key.to_owned());
        self.by_key.insert(key.to_owned(), (entry, self.next_use));
        self.next_use += 1;
    }
}

impl MemoryCache {
    /// A cache that holds at most `budget` bytes
    #[must_use]
    pub fn new(budget: usize) -> Self {
        Self {
            budget,
            entries: Mutex::default(),
        }
    }

    /// Runs `change` on the entries, whose lock is held only for it: the bytes are copied outside
    fn with_entries<T>(&self, change: impl FnOnce(&mut Entries) -> T) -> T {
        change(&mut locked(&self.entries))
    }
}

impl Cache for MemoryCache {
    fn largest_entry(&self) -> usize {
        self.budget / LARGEST_SHARE as usize
    }

    fn read(&self, key: &str) -> Option<Vec<u8>> {
        let entry = self.with_entries(|entries| {
            let entry = entries.remove(key)?;

            entries.insert(key, entry.clone());

            Some(entry)
        })?;

        Some(entry.to_vec())
    }

    fn write(&self, key: &str, entry: &[u8]) {
        if entry.len() > self.budget {
            self.remove(key);

            return;
        }

        let entry = Arc::from(entry);

        self.with_entries(|entries| {
            entries.insert(key, entry);

            while entries.bytes > self.budget
                && let Some((_, oldest)) = entries.by_use.first_key_value()
            {
                let oldest = oldest.clone();

                entries.remove(&oldest);
            }
        });
    }

    fn remove(&self, key: &str) {
        self.with_entries(|entries| entries.remove(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for a test, deleted with it
    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!("isard-cache-{test}-{}", std::process::id()));

            fs::create_dir_all(&path).expect("the test's folder");

            Self(path)
        }

        /// The names of the files in it, sorted
        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .expect("the folder listed")
                .map(|file| file.expect("a file").file_name().into_string().expect("its name"))
                .collect();

            names.sort();

            names
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("the test's folder deleted");
        }
    }

    /// Sets the last use of a file to `hours` ago
    fn age(path: &Path, hours: u64) {
        File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_hours(hours)))
            .expect("its last use set");
    }

    #[test]
    fn past_its_budget_a_folder_loses_its_least_recently_used_entries() {
        let test = TestFolder::new("budget");
        let written = Folder::new(test.0.clone(), 100);

        for (hash, hours) in [(0, 5), (1, 4), (2, 3), (3, 2)] {
            written.write_entry(hash, &[0; 30]).expect("written");
            age(&written.entry(hash), hours);
        }

        // The next run reads the oldest again
        let folder = Arc::new(Folder::new(test.0.clone(), 100));

        Folder::note_use(&folder, 0);
        folder.trim().expect("trimmed");

        assert_eq!(
            [0, 1, 2, 3].map(|hash| folder.entry(hash).exists()),
            [true, false, true, true]
        );
        assert_eq!(folder.bytes.load(Ordering::Relaxed), 90);
    }

    #[test]
    fn only_the_files_the_cache_wrote_are_deleted() {
        let test = TestFolder::new("foreign");
        let folder = Folder::new(test.0.clone(), 10);
        let foreign = [
            // The entries of the format before this one
            "00f3a1b2c4d5e6f7",
            "00F3A1B2C4D5E6F7.isard-entry",
            "notes.isard-entry",
            "notes-1.isard-partial",
            "12-3.isard-partial",
            "photo.jpg",
        ];

        for name in foreign {
            fs::write(test.0.join(name), [0; 50]).expect("a foreign file");
            age(&test.0.join(name), 1000);
        }
        fs::create_dir(test.0.join("0000000000000000.isard-entry")).expect("a foreign folder");

        let abandoned = test.0.join("00000000000000ab-3.isard-partial");
        let in_progress = test.0.join("00000000000000ab-4.isard-partial");

        fs::write(&abandoned, [0; 50]).expect("an abandoned file");
        age(&abandoned, 2);
        fs::write(&in_progress, [0; 50]).expect("a file being written");
        fs::write(folder.entry(1), [0; 50]).expect("an entry past the budget");
        folder.trim().expect("trimmed");

        let mut left = foreign.map(str::to_owned).to_vec();

        left.push("0000000000000000.isard-entry".to_owned());
        left.push("00000000000000ab-4.isard-partial".to_owned());
        left.sort();
        assert_eq!(test.names(), left);
    }

    #[test]
    fn files_dated_in_the_future_go_first() {
        let test = TestFolder::new("future");
        let folder = Folder::new(test.0.clone(), 100);

        // The clock was a thousand hours ahead, then corrected
        for (hash, last_use) in [
            (0, SystemTime::now() - Duration::from_hours(5)),
            (1, SystemTime::now() + Duration::from_hours(1000)),
            (2, SystemTime::now()),
        ] {
            folder.write_entry(hash, &[0; 40]).expect("written");
            File::options()
                .write(true)
                .open(folder.entry(hash))
                .and_then(|file| file.set_modified(last_use))
                .expect("its last use set");
        }

        let partial = test.0.join(format!("{:016x}-0{PARTIAL_SUFFIX}", 12));

        fs::write(&partial, [0; 50])
            .and_then(|()| File::options().write(true).open(&partial))
            .and_then(|file| file.set_modified(SystemTime::now() + Duration::from_hours(1000)))
            .expect("an abandoned file");
        folder.trim().expect("trimmed");

        assert_eq!([0, 1, 2].map(|hash| folder.entry(hash).exists()), [true, false, true]);
        assert!(!partial.exists());
    }

    #[test]
    fn a_folder_deleted_while_running_is_made_again() {
        let test = TestFolder::new("deleted");
        let cache = DiskCache::new(test.0.clone(), 100);

        cache.write("before", b"before");
        fs::remove_dir_all(&test.0).expect("deleted");
        assert_eq!(cache.read("before"), None);
        cache.write("after", b"after");

        assert_eq!(cache.read("after").as_deref(), Some(&b"after"[..]));
        assert!(!cache.0.reported.load(Ordering::Relaxed));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_is_for_its_user_alone() {
        use std::os::unix::fs::PermissionsExt;

        let test = TestFolder::new("mode");
        let folder = test.0.join("cache");
        let _cache = DiskCache::new(folder.clone(), 100);

        assert_eq!(
            fs::metadata(folder).expect("the folder").permissions().mode() & 0o777,
            0o700
        );
    }

    #[test]
    fn an_entry_larger_than_the_budget_leaves_nothing_of_the_one_before() {
        let test = TestFolder::new("larger");
        let caches: [Box<dyn Cache>; 2] = [
            Box::new(DiskCache::new(test.0.clone(), 10)),
            Box::new(MemoryCache::new(10)),
        ];

        for cache in caches {
            cache.write("tile", &[1; 4]);
            cache.write("tile", &[2; 11]);
            assert_eq!(cache.read("tile"), None);
        }
    }

    #[test]
    fn threads_writing_and_reading_one_entry_never_see_half_of_it() {
        let test = TestFolder::new("threads");
        // Two caches on one folder, as two processes
        let caches = [(); 2].map(|()| DiskCache::new(test.0.clone(), 1 << 20));

        caches[0].write("tile", &[0; 10_000]);
        std::thread::scope(|scope| {
            for n in 0..8_u8 {
                let cache = &caches[usize::from(n % 2)];

                scope.spawn(move || {
                    for _ in 0..100 {
                        cache.write("tile", &[n; 10_000]);

                        let entry = cache.read("tile").expect("always there");

                        assert_eq!(entry.len(), 10_000);
                        assert!(entry.iter().all(|byte| *byte == entry[0]));
                    }
                });
            }
        });
    }

    #[test]
    fn a_folder_that_cannot_be_written_keeps_nothing_and_says_so_once() {
        let test = TestFolder::new("unwritable");
        let file = test.0.join("file");

        fs::write(&file, "a file where the folder should be").expect("a file");

        let cache = DiskCache::new(file, 100);

        cache.write("tile", b"tile");
        assert_eq!(cache.read("tile"), None);
        assert!(cache.0.reported.load(Ordering::Relaxed));
    }

    #[test]
    fn the_memory_loses_its_least_recently_used_entries_past_its_budget() {
        let cache = MemoryCache::new(10);

        cache.write("a", &[1; 4]);
        cache.write("b", &[2; 4]);
        assert_eq!(cache.read("a"), Some(vec![1; 4]));
        cache.write("c", &[3; 4]);
        cache.write("larger than the budget", &[4; 11]);

        assert_eq!(cache.read("a"), Some(vec![1; 4]));
        assert_eq!(cache.read("b"), None);
        assert_eq!(cache.read("c"), Some(vec![3; 4]));

        cache.remove("a");
        assert_eq!(cache.read("a"), None);
        assert_eq!(cache.with_entries(|entries| entries.bytes), 4);
    }
}
