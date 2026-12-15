//! How long interactive cache commands wait behind history sync and search
//! on the one cache thread (#18). A measurement, not a check: ignored by
//! default. Run it with
//!
//!   cargo test --release -p neverlight-mail-core --lib cache_latency -- --ignored --nocapture
//!
//! A cache file in a temp dir (WAL, as the apps open it) holds one mailbox
//! of 50,000 messages, 10,000 of them with a body. An interactive loop then
//! opens the folder, toggles a flag, opens a conversation and a body, as a
//! user does, while history sync saves pages of older threads and a search
//! runs, each back to back: the worst case for the queue.

use std::rc::Rc;
use std::time::{Duration, Instant};

use super::super::test_support::{ACCOUNT, email};
use crate::engine::drafts::DraftId;
use crate::engine::models::{
    CoverageEnd, CoverageMark, FetchedThreadPage, ThreadCursor, ThreadPageRequest,
};
use crate::engine::search::SearchOrder;
use crate::engine::store::CacheHandle;

/// The mailbox sizes measured: filled to the first, measured, then to the
/// next (#142: a thread-list page should cost the same at each).
const SIZES: [usize; 2] = [50_000, 200_000];
/// Where history sync's pages start, below every seeded message.
const SYNCED_FROM: usize = 10_000_000;
const WITH_BODY: usize = 10_000;
/// Messages per thread.
const PER_THREAD: usize = 2;
/// History sync's page: 50 threads.
const PAGE: usize = 100;
const INBOX: &str = "inbox";

/// A deterministic word list, and text drawn from it.
struct Words {
    seed: u64,
}

impl Words {
    fn next(&mut self) -> usize {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.seed >> 33) as usize
    }

    fn word(&mut self) -> String {
        format!("w{}", self.next() % 2_000)
    }

    fn text(&mut self, words: usize) -> String {
        (0..words)
            .map(|_| self.word())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Message `i`: thread `i / PER_THREAD`, newer for smaller `i`.
fn message(i: usize, words: &mut Words) -> crate::engine::models::MessageSummary {
    let mut m = email(
        &format!("e{i}"),
        &format!("t{}", i / PER_THREAD),
        &[INBOX],
        2_000_000_000 - i as i64 * 60,
    );
    m.subject = words.text(6);
    m
}

/// Save messages `from..to` as one page below what's cached.
async fn save_page(cache: &CacheHandle, from: usize, to: usize, words: &mut Words) {
    let messages: Vec<_> = (from..to).map(|i| message(i, words)).collect();
    let oldest = messages.last().map(|m| CoverageMark {
        email_id: m.email_id.clone(),
        received_at: m.timestamp,
    });
    let request = match from {
        0 => ThreadPageRequest::Head,
        _ => ThreadPageRequest::OlderThan(messages[0].timestamp),
    };
    let page = FetchedThreadPage {
        thread_count: messages.len() / PER_THREAD,
        messages,
        oldest,
        end: CoverageEnd::MoreOnServer,
        email_state: None,
    };
    cache
        .save_thread_page(ACCOUNT.into(), INBOX.into(), request, page)
        .await
        .expect("save page");
}

/// Fill the mailbox from `have` messages to `size`; the first fill also
/// caches bodies.
async fn seed(cache: &CacheHandle, have: usize, size: usize) {
    let mut words = Words {
        seed: 1 + have as u64,
    };
    let started = Instant::now();
    for from in (have..size).step_by(1_000) {
        save_page(cache, from, from + 1_000, &mut words).await;
    }
    let bodies = if have == 0 { WITH_BODY } else { 0 };
    for i in 0..bodies {
        let body = words.text(600);
        cache
            .save_body(
                ACCOUNT.into(),
                format!("e{i}"),
                body.clone(),
                body,
                Vec::new(),
            )
            .await
            .expect("save body");
    }
    eprintln!(
        "{size} messages ({bodies} bodies added) in {:?}",
        started.elapsed()
    );
}

/// Latencies of one kind of interactive command.
#[derive(Default)]
struct Samples(Vec<Duration>);

impl Samples {
    fn report(&mut self, scenario: &str, what: &str) {
        self.0.sort();
        let at = |q: f64| self.0[((self.0.len() - 1) as f64 * q) as usize];
        eprintln!(
            "  {scenario:<22} {what:<18} p50 {:>9.2?}  p95 {:>9.2?}  max {:>9.2?}",
            at(0.5),
            at(0.95),
            self.0[self.0.len() - 1]
        );
    }
}

/// What competes with the interactive loop.
#[derive(Clone, Copy)]
enum Load {
    Idle,
    HistorySync,
    Search,
    Both,
}

async fn scenario(
    cache: Rc<CacheHandle>,
    load: Load,
    name: &str,
    size: usize,
    synced: Rc<std::cell::Cell<usize>>,
) {
    let stop = Rc::new(std::cell::Cell::new(false));
    let mut background = Vec::new();
    if matches!(load, Load::HistorySync | Load::Both) {
        let (cache, stop) = (cache.clone(), stop.clone());
        background.push(tokio::task::spawn_local(async move {
            let mut words = Words { seed: 7 };
            while !stop.get() {
                let from = synced.get();
                save_page(&cache, from, from + PAGE, &mut words).await;
                synced.set(from + PAGE);
            }
        }));
    }
    if matches!(load, Load::Search | Load::Both) {
        let (cache, stop) = (cache.clone(), stop.clone());
        background.push(tokio::task::spawn_local(async move {
            let mut words = Words { seed: 9 };
            while !stop.get() {
                // Two words: each in about a fifth of the bodies.
                let query = format!("{} {}", words.word(), words.word());
                cache
                    .search(ACCOUNT.into(), query, SearchOrder::Newest)
                    .await
                    .expect("search");
            }
        }));
    }
    // Let the background work fill the queue.
    tokio::task::yield_now().await;

    let mut words = Words { seed: 3 };
    let (mut folder, mut more, mut flag, mut conversation, mut body) = Default::default();
    // Halfway down the list: the newest email of the middle thread.
    let middle = size / PER_THREAD / 2;
    let deep = ThreadCursor {
        latest_ts: 2_000_000_000 - (middle * PER_THREAD) as i64 * 60,
        thread_id: format!("t{middle}"),
    };
    for _ in 0..100 {
        let i = words.next() % WITH_BODY;
        let t = Instant::now();
        cache
            .load_threads(ACCOUNT.into(), INBOX.into(), None, 50)
            .await
            .expect("load threads");
        Samples::push(&mut folder, t);
        let t = Instant::now();
        let page = cache
            .load_threads(ACCOUNT.into(), INBOX.into(), Some(deep.clone()), 50)
            .await
            .expect("load more");
        assert_eq!(page.threads.len(), 50, "a full page past the middle");
        Samples::push(&mut more, t);
        let t = Instant::now();
        cache
            .update_flags(ACCOUNT.into(), format!("e{i}"), 1, "seen".into())
            .await
            .expect("flag");
        Samples::push(&mut flag, t);
        let t = Instant::now();
        cache
            .load_conversation(ACCOUNT.into(), format!("t{}", i / PER_THREAD), INBOX.into())
            .await
            .expect("conversation");
        Samples::push(&mut conversation, t);
        let t = Instant::now();
        cache
            .load_body(ACCOUNT.into(), format!("e{i}"))
            .await
            .expect("body");
        Samples::push(&mut body, t);
    }
    stop.set(true);
    for task in background {
        task.await.expect("background task");
    }
    folder.report(name, "open folder");
    more.report(name, "load more (deep)");
    flag.report(name, "toggle flag");
    conversation.report(name, "open conversation");
    body.report(name, "open body");
}

impl Samples {
    fn push(&mut self, since: Instant) {
        self.0.push(since.elapsed());
    }
}

/// One background command alone, timed from the caller.
async fn alone(cache: &CacheHandle, size: usize) {
    let mut words = Words { seed: 11 };
    // New messages each time, below the seeded ones.
    let from = 5_000_000 + size;
    let t = Instant::now();
    save_page(cache, from, from + PAGE, &mut words).await;
    eprintln!(
        "  history sync page ({PAGE} messages) alone: {:?}",
        t.elapsed()
    );
    let mut times: Vec<Duration> = Vec::new();
    for _ in 0..20 {
        let query = format!("{} {}", words.word(), words.word());
        let t = Instant::now();
        cache
            .search(ACCOUNT.into(), query, SearchOrder::Newest)
            .await
            .expect("search");
        times.push(t.elapsed());
    }
    times.sort();
    eprintln!(
        "  search alone: p50 {:?}, max {:?}",
        times[times.len() / 2],
        times[times.len() - 1]
    );
}

#[test]
#[ignore = "a measurement (#18): run with --release --ignored --nocapture"]
fn cache_latency() {
    let dir = std::env::temp_dir().join(format!("nm-latency-{}", DraftId::new().as_str()));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime");
    let local = tokio::task::LocalSet::new();
    local.block_on(&runtime, async {
        let cache = Rc::new(CacheHandle::open_in(&dir, "latency").expect("open"));
        let synced = Rc::new(std::cell::Cell::new(SYNCED_FROM));
        let mut have = 0;
        for size in SIZES {
            seed(&cache, have, size).await;
            have = size;
            alone(&cache, size).await;
            for (load, name) in [
                (Load::Idle, "idle"),
                (Load::HistorySync, "history sync"),
                (Load::Search, "search"),
                (Load::Both, "history sync + search"),
            ] {
                scenario(cache.clone(), load, name, size, synced.clone()).await;
            }
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
}
