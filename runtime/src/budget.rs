//! Host memory available to a cartridge and its GPU.
use std::sync::{
    Arc,
    atomic::Ordering::{AcqRel, Acquire},
};

/// Host pages shared between linear memories and GPU allocations.
pub(crate) struct Budget(std::sync::atomic::AtomicU64);
impl Budget {
    pub fn new(pages: u64) -> Arc<Self> {
        Arc::new(Self(std::sync::atomic::AtomicU64::new(pages)))
    }
    /// Pages not yet granted.
    pub fn left(&self) -> u64 {
        self.0.load(Acquire)
    }
    /// Takes pages for something that is not a memory's growth (Zeus: what
    /// a cartridge holds of a GPU that shares the host's memory), or says
    /// there are not that many left.
    pub fn take(&self, pages: u64) -> bool {
        self.0
            .try_update(AcqRel, Acquire, |left| left.checked_sub(pages))
            .is_ok()
    }
    /// Gives back pages taken.
    pub fn give(&self, pages: u64) {
        self.0.fetch_add(pages, AcqRel);
    }
}
