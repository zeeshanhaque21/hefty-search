//! Bounded DISPATCH evidence for the media protocol.
//!
//! The earlier bound was enforced inside the worker body: `.spawn()` created a
//! thread first, and only then did the worker discover it had no permit and
//! return 503. That bounds concurrent work but not thread creation. These tests
//! target the actual admission decision, using the real
//! `hefty_search::media::dispatch_media` that the Tauri callback calls.
//!
//! Determinism comes from a gate the test owns, not from sleeps: four admitted
//! workers park inside the gate until released, so the burst below runs against a
//! known-saturated pool. Every wait is bounded and fails loudly on timeout
//! rather than hanging.

use hefty_search::media;
use hefty_search::state::AppState;
use hefty_search::store::{OccurrenceSecret, RecordMeta, RecordSecret, RecordState};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Bounded so a broken gate fails the test instead of hanging the suite.
const GATE_TIMEOUT: Duration = Duration::from_secs(30);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
}

fn scratch() -> PathBuf {
    let d = repo_root().join(".local/protocol-dispatch/tmp");
    std::fs::create_dir_all(&d).expect("dispatch scratch root");
    d
}

/// The real codec-validated WAV, copied so the source is never touched.
fn copy_real_wav(dest: &Path) -> Vec<u8> {
    let bytes = std::fs::read(repo_root().join(".local/media-fixture/audio-001.wav"))
        .expect("the media fixture must exist");
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    std::fs::create_dir_all(dest).expect("clip dir");
    std::fs::write(dest.join("audio-001.wav"), &bytes).expect("copy fixture");
    bytes
}

fn audio_meta(size: i64) -> RecordMeta {
    RecordMeta {
        kind: hefty_search::model::MediaKind::Audio,
        state: RecordState::Indexed,
        size_bytes: size,
        modified_unix: 1_700_000_000,
        folder_id: "rfolder".into(),
    }
}

fn audio_secret(path: &str) -> RecordSecret {
    RecordSecret {
        path: path.to_string(),
        name: "audio-001.wav".into(),
        extension: "wav".into(),
        text: String::new(),
        width: None,
        height: None,
        timestamp_seconds: Some(14.0),
        ocr: false,
        warning: None,
    }
}

/// One store with the real WAV indexed under a selected root.
fn seeded(case: &Path) -> (AppState, String, Vec<u8>) {
    let library = case.join("library");
    let original = copy_real_wav(&library);
    let state =
        AppState::open_for_test(case.join("index"), case.join("models"), 0xED).expect("state");
    state.store.add_folder("rfolder", &library).expect("folder");
    let file = library.join("audio-001.wav").canonicalize().expect("canon");
    let rid = hefty_search::store::record_id(&file);
    state
        .store
        .upsert_record(
            &rid,
            &audio_meta(original.len() as i64),
            &audio_secret(file.to_str().expect("utf8")),
            None,
            None,
        )
        .expect("upsert");
    state
        .store
        .save_occurrences(
            &rid,
            &[(
                3.0,
                7.0,
                OccurrenceSecret {
                    text: "blue office chair".into(),
                    transcript: true,
                    ..Default::default()
                },
            )],
        )
        .expect("occurrences");
    state.refresh_index().expect("refresh");
    (state, rid, original)
}

fn req(method: &str, url: &str, range: Option<&str>) -> tauri::http::Request<Vec<u8>> {
    let mut b = tauri::http::Request::builder().method(method).uri(url);
    if let Some(r) = range {
        b = b.header("Range", r);
    }
    b.body(Vec::new()).expect("valid request")
}

fn header(resp: &tauri::http::Response<Vec<u8>>, name: &str) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// Counts how many workers the spawner was actually asked to create, and can be
/// told to fail the next spawn. This is the measurement of "did a thread get
/// created", not an inference from a 503.
#[derive(Default)]
struct SpawnLog {
    created: AtomicUsize,
}

static SPAWN_LOG: std::sync::LazyLock<SpawnLog> = std::sync::LazyLock::new(SpawnLog::default);

/// The production spawner, instrumented. Same `media::spawn_named_worker`.
fn counting_spawner(task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error> {
    SPAWN_LOG.created.fetch_add(1, Ordering::SeqCst);
    media::spawn_named_worker(task)
}

/// A spawner that always fails, standing in for thread-table exhaustion.
fn failing_spawner(_task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error> {
    Err(std::io::Error::other("injected spawn failure"))
}

/// A spawner whose worker panics before running its task, so the panic happens in
/// the worker body rather than in the resolver.
fn panicking_spawner(_task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error> {
    media::spawn_named_worker(Box::new(|| {
        panic!("injected worker panic");
    }))
}

/// A gate admitted workers park in, so the pool is provably saturated.
///
/// One mutex guards both counters, because a `Condvar` may only be used with the
/// single mutex that guards the data it waits on.
struct Gate {
    state: Mutex<GateState>,
    cv: Condvar,
}

#[derive(Default)]
struct GateState {
    arrived: usize,
    open: bool,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(GateState::default()),
            cv: Condvar::new(),
        })
    }

    /// Called from inside the worker, after admission, before the real serve.
    fn park(&self, release: &std::sync::atomic::AtomicBool) {
        if release.load(Ordering::SeqCst) {
            return;
        }
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        s.arrived += 1;
        self.cv.notify_all();
        while !s.open {
            let (guard, timeout) = self
                .cv
                .wait_timeout(s, GATE_TIMEOUT)
                .unwrap_or_else(|p| p.into_inner());
            s = guard;
            if timeout.timed_out() && !s.open {
                panic!("gate never opened");
            }
        }
    }

    /// Block until `want` workers have arrived, or fail loudly.
    fn wait_for_arrivals(&self, want: usize) {
        let deadline = Instant::now() + GATE_TIMEOUT;
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        while s.arrived < want {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "only {}/{} workers arrived within {GATE_TIMEOUT:?}",
                s.arrived,
                want
            );
            let (guard, _) = self
                .cv
                .wait_timeout(s, remaining)
                .unwrap_or_else(|p| p.into_inner());
            s = guard;
        }
    }

    fn open(&self) {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        s.open = true;
        self.cv.notify_all();
    }
}

/// A protocol response, named so the collector's shape stays readable.
type Reply = tauri::http::Response<Vec<u8>>;

/// The shared reply queue: a mutex guarding the vec, plus the condvar to wait on.
type ReplyQueue = (Mutex<Vec<Reply>>, Condvar);

/// Collects every response the dispatcher hands back, with a bounded wait so a
/// missing response fails the test instead of blocking forever.
#[derive(Clone)]
struct Replies(Arc<ReplyQueue>);

impl Replies {
    fn new() -> Self {
        Self(Arc::new((Mutex::new(Vec::new()), Condvar::new())))
    }

    fn sink(&self) -> impl FnOnce(tauri::http::Response<Vec<u8>>) + Send + 'static {
        let slot = self.0.clone();
        move |resp| {
            let mut v = slot.0.lock().unwrap_or_else(|p| p.into_inner());
            v.push(resp);
            slot.1.notify_all();
        }
    }

    /// Whether nothing has answered yet. Read without blocking, so it cannot
    /// mask a missing response by waiting for one.
    fn is_empty(&self) -> bool {
        self.0
             .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_empty()
    }

    /// Wait for exactly `want` replies. Returns them in arrival order.
    fn take(&self, want: usize) -> Vec<tauri::http::Response<Vec<u8>>> {
        let deadline = Instant::now() + GATE_TIMEOUT;
        let (lock, cv) = &*self.0;
        let mut v = lock.lock().unwrap_or_else(|p| p.into_inner());
        while v.len() < want {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "only {} of {want} replies arrived within {GATE_TIMEOUT:?}",
                v.len()
            );
            let (guard, _) = cv
                .wait_timeout(v, remaining)
                .unwrap_or_else(|p| p.into_inner());
            v = guard;
        }
        v.drain(..want).collect()
    }
}

/// The mandatory acceptance case: the REAL selected WAV, through the SAME
/// dispatch the Tauri callback calls, answered through a deterministic reply
/// channel. Full GET, HEAD and a bounded range, all byte-checked against the
/// untouched source.
#[test]
fn dispatch_serves_the_real_wav_bytes_through_the_registered_path() {
    let case = scratch().join("real-wav");
    let _ = std::fs::remove_dir_all(&case);
    let (state, rid, original) = seeded(&case);
    let store = state.store.clone();
    let url = media::media_url(&rid);

    // 200, byte-equal.
    let replies = Replies::new();
    media::dispatch_media(&store, req("GET", &url, None), replies.sink());
    let got = replies.take(1).pop().expect("one reply");
    assert_eq!(got.status().as_u16(), 200);
    assert_eq!(
        got.body().as_slice(),
        original.as_slice(),
        "dispatch must return the real bytes"
    );
    assert_eq!(
        &got.body()[0..4],
        b"RIFF",
        "the delivered bytes must be the real container"
    );
    assert_eq!(header(&got, "accept-ranges").as_deref(), Some("bytes"));
    assert_eq!(
        header(&got, "content-length").as_deref(),
        Some(original.len().to_string().as_str())
    );

    // HEAD: truthful length, no body.
    let replies = Replies::new();
    media::dispatch_media(&store, req("HEAD", &url, None), replies.sink());
    let got = replies.take(1).pop().expect("one reply");
    assert_eq!(got.status().as_u16(), 200);
    assert!(got.body().is_empty(), "HEAD must not carry a body");
    assert_eq!(
        header(&got, "content-length").as_deref(),
        Some(original.len().to_string().as_str())
    );

    // 206 with an exact slice.
    let replies = Replies::new();
    media::dispatch_media(
        &store,
        req("GET", &url, Some("bytes=100-1123")),
        replies.sink(),
    );
    let got = replies.take(1).pop().expect("one reply");
    assert_eq!(got.status().as_u16(), 206);
    assert_eq!(got.body().as_slice(), &original[100..1124]);
    assert_eq!(
        header(&got, "content-range").as_deref(),
        Some(format!("bytes 100-1123/{}", original.len()).as_str())
    );

    // 416 through dispatch as well, not only through the direct helper.
    let replies = Replies::new();
    media::dispatch_media(
        &store,
        req("GET", &url, Some("bytes=99999999-")),
        replies.sink(),
    );
    let got = replies.take(1).pop().expect("one reply");
    assert_eq!(got.status().as_u16(), 416);
    assert_eq!(
        header(&got, "content-range").as_deref(),
        Some(format!("bytes */{}", original.len()).as_str())
    );
}

/// The falsifiable bound: saturate the pool with four ADMITTED workers that park
/// in a gate, then fire a burst. The burst must be refused at admission, on the
/// calling thread, without creating any further worker.
#[test]
fn burst_is_refused_at_admission_without_spawning_more_workers() {
    let case = scratch().join("burst");
    let _ = std::fs::remove_dir_all(&case);
    let (state, rid, _original) = seeded(&case);
    let store = state.store.clone();
    let url = media::media_url(&rid);

    let gate = Gate::new();
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let inflight_before = inflight_count();

    // A spawner that counts, then parks the worker in the gate before the real
    // serve. The permit is already held at that point, which is the ordering
    // under test.
    fn gated_spawner(
        gate: Arc<Gate>,
        release: Arc<std::sync::atomic::AtomicBool>,
        inner: media::Spawner,
        task: Box<dyn FnOnce() + Send + 'static>,
    ) -> Result<(), std::io::Error> {
        SPAWN_LOG.created.fetch_add(1, Ordering::SeqCst);
        inner(Box::new(move || {
            gate.park(&release);
            task();
        }))
    }

    // A trampoline so `gated_spawner` can carry its context without a closure
    // capturing a non-'static value.
    struct Ctx {
        gate: Arc<Gate>,
        release: Arc<std::sync::atomic::AtomicBool>,
    }
    static CTX: Mutex<Option<Ctx>> = Mutex::new(None);
    fn ctx_spawner(task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error> {
        let ctx = CTX
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .expect("one context");
        gated_spawner(ctx.gate, ctx.release, media::spawn_named_worker, task)
    }

    *CTX.lock().unwrap_or_else(|p| p.into_inner()) = Some(Ctx {
        gate: gate.clone(),
        release: release.clone(),
    });

    // Fire MAX_CONCURRENT requests; each takes the only available permits and
    // parks, so the pool is provably full.
    let admitted_replies = Replies::new();
    for _ in 0..media::MAX_CONCURRENT_MEDIA_REQUESTS {
        *CTX.lock().unwrap_or_else(|p| p.into_inner()) = Some(Ctx {
            gate: gate.clone(),
            release: release.clone(),
        });
        media::dispatch_media_with(
            &store,
            req("GET", &url, None),
            admitted_replies.sink(),
            ctx_spawner,
        );
    }
    gate.wait_for_arrivals(media::MAX_CONCURRENT_MEDIA_REQUESTS);
    let created_after_admission = SPAWN_LOG.created.load(Ordering::SeqCst);

    // The pool is saturated. Fire a burst from many threads at once.
    let burst = 24usize;
    let burst_replies = Replies::new();
    let start = Arc::new(Barrier::new(burst));
    let mut senders = Vec::new();
    for _ in 0..burst {
        let store = store.clone();
        let url = url.clone();
        let sink = burst_replies.clone().sink();
        let start = start.clone();
        senders.push(std::thread::spawn(move || {
            start.wait();
            media::dispatch_media_with(&store, req("GET", &url, None), sink, counting_spawner);
        }));
    }
    for s in senders {
        s.join().expect("burst sender must not panic");
    }

    // Every burst request was answered, on its own thread, while the four
    // admitted workers are still parked.
    let refused = burst_replies.take(burst);
    assert_eq!(refused.len(), burst);
    for r in &refused {
        assert_eq!(
            r.status().as_u16(),
            503,
            "an over-cap request must be refused truthfully"
        );
        let body = String::from_utf8_lossy(r.body()).to_string();
        assert!(
            body.len() < 512 && !body.contains("library") && !body.contains("audio-001.wav"),
            "a refusal must stay bounded and path-free: {body}"
        );
        assert!(
            r.headers().get("access-control-allow-origin").is_none(),
            "a refusal must not widen access"
        );
    }

    // THE measurement: the burst created no workers at all.
    let created_after_burst = SPAWN_LOG.created.load(Ordering::SeqCst);
    assert_eq!(
        created_after_burst - created_after_admission,
        0,
        "a saturated burst must be refused at admission, not spawn-then-refuse"
    );

    // Still exactly four in flight, so the cap held throughout.
    assert_eq!(
        inflight_count() - inflight_before,
        media::MAX_CONCURRENT_MEDIA_REQUESTS
    );

    // Release the gate; the four admitted workers must complete normally with
    // the real bytes, and the permits must all come back.
    gate.open();
    let admitted = admitted_replies.take(media::MAX_CONCURRENT_MEDIA_REQUESTS);
    for r in &admitted {
        assert_eq!(
            r.status().as_u16(),
            200,
            "an admitted worker must still serve"
        );
        assert_eq!(&r.body()[0..4], b"RIFF");
    }
    wait_for_inflight(inflight_before);
}

/// Repeated cycles must not leak a permit. A leak would show up as a shrinking
/// cap, so the cycle asserts every slot is available again at the end of each.
#[test]
fn repeated_cycles_leak_no_permits() {
    let case = scratch().join("cycles");
    let _ = std::fs::remove_dir_all(&case);
    let (state, rid, original) = seeded(&case);
    let store = state.store.clone();
    let url = media::media_url(&rid);
    let baseline = inflight_count();

    for cycle in 1..=5usize {
        let gate = Gate::new();
        let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
        struct Ctx {
            gate: Arc<Gate>,
            release: Arc<std::sync::atomic::AtomicBool>,
        }
        static CTX: Mutex<Option<Ctx>> = Mutex::new(None);
        fn ctx_spawner(task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error> {
            let ctx = CTX
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
                .expect("one context");
            SPAWN_LOG.created.fetch_add(1, Ordering::SeqCst);
            media::spawn_named_worker(Box::new(move || {
                ctx.gate.park(&ctx.release);
                task();
            }))
        }

        let replies = Replies::new();
        for _ in 0..media::MAX_CONCURRENT_MEDIA_REQUESTS {
            *CTX.lock().unwrap_or_else(|p| p.into_inner()) = Some(Ctx {
                gate: gate.clone(),
                release: release.clone(),
            });
            media::dispatch_media_with(&store, req("GET", &url, None), replies.sink(), ctx_spawner);
        }
        gate.wait_for_arrivals(media::MAX_CONCURRENT_MEDIA_REQUESTS);

        // Saturated: one more must be refused, proving the cycle really filled.
        let extra = Replies::new();
        media::dispatch_media_with(
            &store,
            req("GET", &url, None),
            extra.sink(),
            counting_spawner,
        );
        assert_eq!(
            extra.take(1).pop().expect("one reply").status().as_u16(),
            503,
            "cycle {cycle} must saturate before it can prove the cap"
        );

        gate.open();
        for r in replies.take(media::MAX_CONCURRENT_MEDIA_REQUESTS) {
            assert_eq!(r.status().as_u16(), 200);
            assert_eq!(r.body().as_slice(), original.as_slice());
        }
        wait_for_inflight(baseline);
    }
}

/// A worker that panics before answering must still release its permit. The panic
/// lands in the worker body, after admission, which is the worst case: the slot
/// must come back even though no response was ever produced.
#[test]
fn a_panicking_worker_releases_its_permit() {
    let case = scratch().join("panic");
    let _ = std::fs::remove_dir_all(&case);
    let (state, rid, _original) = seeded(&case);
    let store = state.store.clone();
    let url = media::media_url(&rid);
    let baseline = inflight_count();

    let replies = Replies::new();
    media::dispatch_media_with(
        &store,
        req("GET", &url, None),
        replies.sink(),
        panicking_spawner,
    );
    // Nothing was answered, and nothing must ever arrive: the request dies with
    // its worker.
    assert!(
        replies.is_empty(),
        "a worker that panics before answering must not answer"
    );

    wait_for_inflight(baseline);

    // The slot is genuinely free again.
    let after = Replies::new();
    media::dispatch_media(&store, req("GET", &url, None), after.sink());
    assert_eq!(
        after.take(1).pop().expect("one reply").status().as_u16(),
        200,
        "a panicking worker must not consume a slot permanently"
    );
    wait_for_inflight(baseline);
}

/// A responder that panics AFTER the response is built must not leak a permit.
/// The response is already on its way out, and the slot was released before
/// `respond` was ever called, so a panic there costs nothing.
#[test]
fn a_panicking_responder_does_not_leak_a_permit() {
    let case = scratch().join("resppanic");
    let _ = std::fs::remove_dir_all(&case);
    let (state, rid, _original) = seeded(&case);
    let store = state.store.clone();
    let url = media::media_url(&rid);
    let baseline = inflight_count();

    let seen: &'static Mutex<Option<u16>> = Box::leak(Box::new(Mutex::new(None)));
    media::dispatch_media_with(
        &store,
        req("GET", &url, None),
        move |resp| {
            *seen.lock().unwrap_or_else(|p| p.into_inner()) = Some(resp.status().as_u16());
            panic!("injected responder panic");
        },
        media::spawn_named_worker,
    );

    // The response was delivered before the panic.
    let deadline = Instant::now() + GATE_TIMEOUT;
    while seen.lock().unwrap_or_else(|p| p.into_inner()).is_none() {
        assert!(
            Instant::now() < deadline,
            "the responder never ran within {GATE_TIMEOUT:?}"
        );
        std::thread::yield_now();
    }
    assert_eq!(
        seen.lock()
            .unwrap_or_else(|p| p.into_inner())
            .expect("status"),
        200
    );

    wait_for_inflight(baseline);
    let after = Replies::new();
    media::dispatch_media(&store, req("GET", &url, None), after.sink());
    assert_eq!(
        after.take(1).pop().expect("one reply").status().as_u16(),
        200
    );
    wait_for_inflight(baseline);
}

/// A spawn that fails must still answer, and must not hold its permit. This is
/// the `spawn-failure` recovery path, driven by an injectable failing spawner
/// rather than by exhausting a real thread table.
#[test]
fn a_failed_spawn_answers_and_releases_its_permit() {
    let case = scratch().join("spawnfail");
    let _ = std::fs::remove_dir_all(&case);
    let (state, rid, _original) = seeded(&case);
    let store = state.store.clone();
    let url = media::media_url(&rid);
    let baseline = inflight_count();

    let replies = Replies::new();
    media::dispatch_media_with(
        &store,
        req("GET", &url, None),
        replies.sink(),
        failing_spawner,
    );
    let got = replies
        .take(1)
        .pop()
        .expect("a failed spawn must still answer");
    assert_eq!(got.status().as_u16(), 503);
    let body = String::from_utf8_lossy(got.body()).to_string();
    assert!(
        body.len() < 512 && !body.contains("library"),
        "the error must stay path-free: {body}"
    );

    // The permit taken before the failed spawn was given back.
    wait_for_inflight(baseline);
    let after = Replies::new();
    media::dispatch_media(&store, req("GET", &url, None), after.sink());
    assert_eq!(
        after.take(1).pop().expect("one reply").status().as_u16(),
        200,
        "a failed spawn must not consume a slot permanently"
    );
    wait_for_inflight(baseline);
}

/// Direct in-process calls keep their own bound and their own semantics.
#[test]
fn direct_calls_keep_the_same_bound_and_the_same_bytes() {
    let case = scratch().join("direct");
    let _ = std::fs::remove_dir_all(&case);
    let (state, rid, original) = seeded(&case);
    let url = media::media_url(&rid);

    let r = media::serve_media(&state.store, &req("GET", &url, None));
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.body().as_slice(), original.as_slice());

    // Saturate with gated dispatches, then a direct call must be refused too:
    // the bound is one bound, not two independent ones.
    let baseline = inflight_count();
    let gate = Gate::new();
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    struct Ctx {
        gate: Arc<Gate>,
        release: Arc<std::sync::atomic::AtomicBool>,
    }
    static CTX: Mutex<Option<Ctx>> = Mutex::new(None);
    fn ctx_spawner(task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), std::io::Error> {
        let ctx = CTX
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .expect("one context");
        media::spawn_named_worker(Box::new(move || {
            ctx.gate.park(&ctx.release);
            task();
        }))
    }
    let replies = Replies::new();
    for _ in 0..media::MAX_CONCURRENT_MEDIA_REQUESTS {
        *CTX.lock().unwrap_or_else(|p| p.into_inner()) = Some(Ctx {
            gate: gate.clone(),
            release: release.clone(),
        });
        media::dispatch_media_with(
            &state.store,
            req("GET", &url, None),
            replies.sink(),
            ctx_spawner,
        );
    }
    gate.wait_for_arrivals(media::MAX_CONCURRENT_MEDIA_REQUESTS);
    assert_eq!(
        media::serve_media(&state.store, &req("GET", &url, None))
            .status()
            .as_u16(),
        503,
        "the direct path must share the same four slots"
    );
    gate.open();
    for _ in 0..media::MAX_CONCURRENT_MEDIA_REQUESTS {
        let _ = replies.take(1);
    }
    wait_for_inflight(baseline);
}

/// Current in-flight admissions, read through the public surface rather than by
/// reaching into the counter.
fn inflight_count() -> usize {
    media::in_flight_requests()
}

/// Wait until the in-flight count is back to `want`, or fail loudly.
fn wait_for_inflight(want: usize) {
    let deadline = Instant::now() + GATE_TIMEOUT;
    loop {
        let now = inflight_count();
        if now == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "in-flight stayed at {now}, expected {want}, within {GATE_TIMEOUT:?}"
        );
        std::thread::yield_now();
    }
}
