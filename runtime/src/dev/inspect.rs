//! One DevTools target per JavaScript isolate. No sockets or filesystem
//! access here. All V8 Inspector operations run on the isolate thread.
use std::{
    cell::{Cell, OnceCell},
    collections::VecDeque,
    rc::{Rc, Weak},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};
use v8::{UniquePtr, inspector::*};

#[derive(Default)]
struct Queue {
    input: VecDeque<String>,
    output: VecDeque<String>,
    queued: usize,
    connected: bool,
    context: Option<i64>,
    handle: std::sync::Weak<v8::IsolateHandle>,
}
pub struct DevTools {
    wait: bool,
    children: Mutex<Vec<(usize, String, String, std::sync::Weak<DevTools>)>>,
    next: std::sync::atomic::AtomicUsize,
    ended: std::sync::atomic::AtomicBool,
    queue: Mutex<Queue>,
    changed: Condvar,
}
impl DevTools {
    pub fn new(wait: bool) -> Arc<Self> {
        Arc::new(Self {
            wait,
            children: Default::default(),
            next: Default::default(),
            ended: Default::default(),
            queue: Default::default(),
            changed: Default::default(),
        })
    }
    pub(crate) fn child(&self, title: String, url: &str) -> Arc<Self> {
        let id = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let child = Self::new(false);
        let mut children = self.children.lock().unwrap();
        children.retain(|(_, _, _, c)| c.strong_count() > 0);
        children.push((id, title, url.to_owned(), Arc::downgrade(&child)));
        child
    }
    pub fn targets(&self) -> Vec<(usize, String, String, Arc<Self>)> {
        self.children
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(i, t, url, w)| {
                let c = w.upgrade()?;
                (!c.ended()).then(|| (*i, t.clone(), url.clone(), c))
            })
            .collect()
    }
    pub(super) fn nudge(&self, stop: bool) {
        if stop && let Some(h) = self.queue.lock().unwrap().handle.upgrade() {
            h.request_interrupt(interrupt, std::ptr::null_mut());
        }
        self.changed.notify_all();
    }
    pub fn ended(&self) -> bool {
        self.ended.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn connect(&self) -> bool {
        let mut q = self.queue.lock().unwrap();
        if q.connected || self.ended() {
            return false;
        }
        q.connected = true;
        q.output.clear();
        q.queued = 0;
        true
    }
    pub fn disconnect(&self) {
        let mut q = self.queue.lock().unwrap();
        q.connected = false;
        q.input.clear();
        q.input.push_back(String::new());
        self.changed.notify_one();
    }
    pub fn send(&self, message: String) -> bool {
        if message.len() > 4 << 20 || message.is_empty() {
            return false;
        }
        let mut q = self.queue.lock().unwrap();
        if q.input.len() >= 128 || q.input.iter().map(String::len).sum::<usize>() + message.len() > 8 << 20 {
            return false;
        }
        if let Some(h) = q.handle.upgrade() {
            h.request_interrupt(interrupt, std::ptr::null_mut());
        }
        q.input.push_back(message);
        self.changed.notify_one();
        true
    }
    pub fn take(&self) -> Option<String> {
        let mut q = self.queue.lock().unwrap();
        let s = q.output.pop_front()?;
        q.queued -= s.len();
        Some(s)
    }
    fn deliver(&self, bytes: UniquePtr<StringBuffer>) {
        if let Some(buffer) = bytes.as_ref() {
            let mut q = self.queue.lock().unwrap();
            if !q.connected {
                return;
            }
            let json = buffer.string().to_string();
            if json.contains("Runtime.executionContextCreated") {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                    q.context = v["params"]["context"]["id"].as_i64();
                }
            }
            if q.queued + json.len() <= 32 << 20 && q.output.len() < 4096 {
                q.queued += json.len();
                q.output.push_back(json);
            }
        }
    }
}
struct Sender(Arc<DevTools>);
impl ChannelImpl for Sender {
    fn send_response(&self, _: i32, msg: UniquePtr<StringBuffer>) {
        self.0.deliver(msg);
    }
    fn send_notification(&self, msg: UniquePtr<StringBuffer>) {
        self.0.deliver(msg);
    }
    fn flush_protocol_notifications(&self) {}
}
struct Client(Weak<Agent>);
impl V8InspectorClientImpl for Client {
    fn run_message_loop_on_pause(&self, _: i32) {
        if let Some(a) = self.0.upgrade() {
            a.paused.set(true);
            if let Some(sh) = a.game.upgrade() {
                sh.tools.inspector_pause(&sh, true);
            }
            a.pump();
            if let Some(sh) = a.game.upgrade() {
                sh.tools.inspector_pause(&sh, false);
            }
        }
    }
    fn quit_message_loop_on_pause(&self) {
        if let Some(a) = self.0.upgrade() {
            a.paused.set(false);
        }
    }
    fn run_if_waiting_for_debugger(&self, _: i32) {
        if let Some(a) = self.0.upgrade() {
            a.waiting.set(false);
        }
    }
}

pub(crate) struct Agent {
    // Session must be destroyed before its inspector.
    session: OnceCell<V8InspectorSession>,
    inspector: OnceCell<V8Inspector>,
    target: Arc<DevTools>,
    game: std::sync::Weak<crate::Shared>,
    paused: Cell<bool>,
    waiting: Cell<bool>,
    active: Cell<bool>,
}
impl Agent {
    pub fn attach(
        scope: &mut v8::PinScope,
        game: &Arc<crate::Shared>,
        target: Arc<DevTools>,
        handle: &Arc<v8::IsolateHandle>,
    ) -> Rc<Self> {
        target.queue.lock().unwrap().handle = Arc::downgrade(handle);
        let a = Rc::new(Self {
            session: OnceCell::new(),
            inspector: OnceCell::new(),
            paused: Cell::new(false),
            waiting: Cell::new(false),
            active: Cell::new(false),
            target,
            game: Arc::downgrade(game),
        });
        let client = V8InspectorClient::new(Box::new(Client(Rc::downgrade(&a))));
        let inspector = V8Inspector::create(scope, client);
        inspector.context_created(
            scope.get_current_context(),
            1,
            StringView::from("Zeus".as_bytes()),
            StringView::from(br#"{"isDefault":true}"#.as_slice()),
        );
        let session = inspector.connect(
            1,
            Channel::new(Box::new(Sender(a.target.clone()))),
            StringView::from(b"{}".as_slice()),
            V8InspectorClientTrustLevel::FullyTrusted,
        );
        let _ = a.inspector.set(inspector);
        let _ = a.session.set(session);
        scope.set_slot(Rc::downgrade(&a));
        a
    }
    pub fn start(&self) {
        self.waiting.set(self.target.wait);
        self.active.set(true);
        if self.target.wait
            && let Some(sh) = self.game.upgrade()
        {
            sh.tools.inspector_pause(&sh, true);
        }
        self.pump();
        if self.target.wait
            && let Some(sh) = self.game.upgrade()
        {
            sh.tools.inspector_pause(&sh, false);
        }
        if self.target.wait {
            self.session.get().unwrap().schedule_pause_on_next_statement(
                StringView::from(b"Break on start".as_slice()),
                StringView::from(b"{}".as_slice()),
            );
        }
    }
    pub fn finish(&self, scope: &v8::PinScope) {
        self.target.ended.store(true, std::sync::atomic::Ordering::Release);
        self.active.set(false);
        self.inspector
            .get()
            .unwrap()
            .context_destroyed(scope.get_current_context());
    }
    pub fn pump(&self) {
        let own_pause = self.paused.get() || self.waiting.get();
        let session = self.session.get().unwrap();
        loop {
            let mut q = self.target.queue.lock().unwrap();
            let Some(message) = q.input.pop_front() else {
                if !self.paused.get()
                    && !self.waiting.get()
                    && (own_pause || !self.game.upgrade().is_some_and(|s| s.tools.inspector_stopped()))
                {
                    return;
                }
                if !self
                    .game
                    .upgrade()
                    .is_some_and(|s| !s.done.load(std::sync::atomic::Ordering::Acquire))
                    || q.handle.upgrade().is_none_or(|h| h.is_execution_terminating())
                {
                    return;
                }
                drop(self.target.changed.wait_timeout(q, Duration::from_millis(40)).unwrap());
                continue;
            };
            let context = q.context;
            drop(q);
            if message.is_empty() {
                self.paused.set(false);
                self.waiting.set(false);
                for method in ["Debugger.disable", "Runtime.disable", "Profiler.disable"] {
                    let json = serde_json::json!({"id":-1,"method":method}).to_string();
                    session.dispatch_protocol_message(StringView::from(json.as_bytes()));
                }
            } else {
                // V8 has a single registered game context. Clients that
                // omit its id expect evaluations there.
                let mut message = message;
                if let Some(id) = context
                    && let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&message)
                    && v["method"] == "Runtime.evaluate"
                    && v["params"].is_object()
                    && v["params"]["contextId"].is_null()
                    && v["params"]["uniqueContextId"].is_null()
                {
                    v["params"]["contextId"] = id.into();
                    message = v.to_string();
                }
                let msg = message.encode_utf16().collect::<Vec<_>>();
                session.dispatch_protocol_message(StringView::from(&msg[..]));
            }
        }
    }
}

extern "C" fn interrupt(ptr: v8::UnsafeRawIsolatePtr, _: *mut std::ffi::c_void) {
    // SAFETY: the callback is scoped to the active isolate. A weak slot
    // cannot outlive the game even when a pending interrupt is cancelled.
    let isolate = unsafe { v8::Isolate::ref_from_raw_isolate_ptr(&ptr) };
    if let Some(a) = isolate.get_slot::<Weak<Agent>>().and_then(Weak::upgrade) {
        if a.active.get() && !a.paused.get() && !a.waiting.get() {
            a.pump();
        }
    }
}
