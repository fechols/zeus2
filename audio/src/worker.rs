//! decodeAudioData. The native worker never touches WASM memory or executes
//! callbacks. Only the originating rank can collect a settled promise.
use super::{
    AudioBuffer, BUFFER_LIMIT, Guest, R, READ_LIMIT, SAMPLE_RATE, State, buffer_bytes, decode, lock,
};
use std::collections::{HashMap, VecDeque};
use std::panic::catch_unwind;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

const LIMIT: usize = 64;

// DecodeResult wire values. A successful result is an AudioBuffer handle,
// which always has a nonzero generation above the index bits.
const ABORTED: u64 = 0;
const PENDING: u64 = 1;
const ENCODING_ERROR: u64 = 2;
const QUOTA_EXCEEDED: u64 = 3;

pub(super) struct Encoded(pub Arc<dyn AsRef<[u8]> + Send + Sync>);
impl AsRef<[u8]> for Encoded {
    fn as_ref(&self) -> &[u8] {
        self.0.as_ref().as_ref()
    }
}
struct Job {
    id: u64,
    data: Encoded,
}

struct Promise {
    owner: usize,
    settled: Option<Result<AudioBuffer, u64>>,
}

#[derive(Default)]
pub(super) struct Decodes {
    next: u64,
    promises: HashMap<u64, Promise>,
    queue: VecDeque<Job>,
    stopped: bool,
    // Includes the file currently being decoded.
    encoded: usize,
}

impl Decodes {
    pub(super) fn cancel_all(&mut self) {
        self.promises.clear();
        for job in self.queue.drain(..) {
            self.encoded -= job.data.as_ref().len();
        }
    }

    pub(super) fn submit(
        &mut self,
        decoder: &Decoder,
        guest: &Guest,
        addr: u64,
        bytes: usize,
    ) -> R<u64> {
        // Check and charge under the same lock so simultaneous Turbo
        // submissions cannot each copy the full input budget.
        if self.promises.len() >= LIMIT || bytes > READ_LIMIT - self.encoded {
            return Err("QuotaExceededError: too many pending audio files".into());
        }
        let owner = guest.0.owner();
        let data = Encoded(Arc::new(guest.bytes(addr, bytes)?));
        self.push(decoder, owner, data)
    }

    pub(super) fn push(&mut self, decoder: &Decoder, owner: usize, data: Encoded) -> R<u64> {
        let bytes = data.as_ref().len();
        if self.promises.len() >= LIMIT || bytes > READ_LIMIT - self.encoded {
            return Err("QuotaExceededError: too many pending audio files".into());
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or("no more audio promise IDs")?;
        let id = self.next;
        self.queue.push_back(Job { id, data });
        self.encoded += bytes;
        self.promises.insert(
            id,
            Promise {
                owner,
                settled: None,
            },
        );
        decoder.ready.notify_one();
        Ok(id)
    }
}

impl State {
    pub(super) fn decode_result(&mut self, owner: usize, id: u64) -> R<u64> {
        let Some(promise) = self.decodes.promises.get(&id) else {
            return Ok(ABORTED);
        };
        if promise.owner != owner {
            return Err("audio promise belongs to another rank".into());
        }
        if promise.settled.is_none() {
            return Ok(PENDING);
        }
        let promise = self.decodes.promises.remove(&id).unwrap();
        Ok(match promise.settled.unwrap() {
            Ok(buffer) => {
                // Move the reservation from the promise to the new handle.
                self.held -= buffer_bytes(&buffer);
                self.insert_buffer(buffer).unwrap_or(QUOTA_EXCEEDED)
            }
            Err(code) => code,
        })
    }

    fn settle(&mut self, id: u64, bytes: usize, result: Result<AudioBuffer, u64>) {
        self.decodes.encoded -= bytes;
        // Closing a context drops its promises, including any in progress.
        let Some(promise) = self.decodes.promises.get_mut(&id) else {
            return;
        };
        promise.settled = Some(result.and_then(|buffer| {
            let size = buffer_bytes(&buffer);
            if self.held + size > BUFFER_LIMIT {
                return Err(QUOTA_EXCEEDED);
            }
            self.held += size;
            Ok(buffer)
        }));
    }
}

pub(super) struct Decoder {
    state: Arc<Mutex<State>>,
    ready: Arc<Condvar>,
    thread: Option<JoinHandle<()>>,
}

impl Decoder {
    pub(super) fn new(state: Arc<Mutex<State>>) -> R<Self> {
        let ready = Arc::new(Condvar::new());
        let (shared, wake) = (state.clone(), ready.clone());
        let thread = thread::Builder::new()
            .name("audio-decode".into())
            .spawn(move || {
                loop {
                    let Job { id, data } = {
                        let mut state = wake
                            .wait_while(lock(&shared), |s| {
                                !s.decodes.stopped && s.decodes.queue.is_empty()
                            })
                            .unwrap_or_else(|e| e.into_inner());
                        if state.decodes.stopped {
                            return;
                        }
                        state.decodes.queue.pop_front().unwrap()
                    };
                    let bytes = data.as_ref().len();
                    // Neither the control nor rendering thread waits on a codec.
                    let result = catch_unwind(std::panic::AssertUnwindSafe(|| {
                        decode::decode(data, SAMPLE_RATE, BUFFER_LIMIT)
                            .map(|channels| AudioBuffer::from(channels, SAMPLE_RATE))
                    }))
                    .ok()
                    .and_then(Result::ok)
                    .ok_or(ENCODING_ERROR);
                    lock(&shared).settle(id, bytes, result);
                }
            })
            .map_err(|e| format!("starting audio decoder: {e}"))?;
        Ok(Self {
            state,
            ready,
            thread: Some(thread),
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        lock(&self.state).decodes.stopped = true;
        self.ready.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
