//! The `Cache` port: where the native network keeps the answers it may give again. It stores bytes under a key and
//! chooses what to let go; it does not know what HTTP is (`native::cache_rules` decides what is kept and for how long).
//! isard's own are `native::cache::DiskCache` and `native::cache::MemoryCache`; an application may bring another
//! (`native::Network::with_cache`).

/// Keeps bytes by key. Many threads call it at once, so an implementation holds no lock while it reads or writes a
/// file. A cache that fails loses an entry, never a request: it reports its errors itself
pub trait Cache: Send + Sync {
    /// The bytes last written under `key`; None when they were never written, or were let go since
    fn read(&self, key: &str) -> Option<Vec<u8>>;

    /// Bytes of the largest entry worth keeping: a larger one is not given to `write`, as it would take the place of
    /// too many others
    fn largest_entry(&self) -> usize {
        usize::MAX
    }

    /// Keeps `entry` under `key`, in place of what was there, which goes even when `entry` cannot be kept. The key
    /// holds the whole URL, with any token in it: an implementation that outlives the process does not store it in
    /// clear
    fn write(&self, key: &str, entry: &[u8]);

    /// Lets go of what `key` holds, if anything
    fn remove(&self, key: &str);
}
