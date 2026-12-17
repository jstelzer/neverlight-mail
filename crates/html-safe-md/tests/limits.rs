//! Hostile HTML within bounds (#31): deep nesting, oversized input and
//! multibyte text at the size limits render without crashing the app, on a
//! render thread's stack, in bounded memory.
//!
//! A stack overflow can't be caught: Rust aborts the process. So every case
//! runs on a thread with the stack tokio gives the apps' worker threads
//! (2 MiB), in a debug build, where frames are largest.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use neverlight_mail_html_safe_md::{render_email, render_email_plain};

/// Counts live and peak heap bytes, for the memory bound.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards to the system allocator unchanged; only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The counters are process-wide: one measured render at a time.
static MEASURE: Mutex<()> = Mutex::new(());

/// The stack tokio gives a worker thread, where the apps render.
const RENDER_STACK: usize = 2 * 1024 * 1024;

/// Both renderers' output for `html`, on a render-sized stack.
struct Rendered {
    md: String,
    plain: String,
    /// The peak heap above what was live before.
    peak: usize,
    /// How long the renders took: from once this render had the counters,
    /// not counting the wait for another test's render to finish.
    took: Duration,
}

fn render(html: String) -> Rendered {
    let _one_at_a_time = MEASURE.lock().unwrap_or_else(|e| e.into_inner());
    let base = LIVE.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let started = Instant::now();
    let (md, plain) = thread::Builder::new()
        .stack_size(RENDER_STACK)
        .spawn(move || {
            (
                render_email(None, Some(&html)),
                render_email_plain(None, Some(&html)),
            )
        })
        .expect("spawn render thread")
        .join()
        .expect("render panicked");
    let took = started.elapsed();
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(base);
    Rendered {
        md,
        plain,
        peak,
        took,
    }
}

fn nested(open: &str, close: &str, depth: usize) -> String {
    format!(
        "{}deepest{}<p>after</p>",
        open.repeat(depth),
        close.repeat(depth)
    )
}

#[test]
fn deep_nesting_renders_on_a_render_threads_stack() {
    // Each overflowed 2 MiB in htmd before the depth cap, aborting the app.
    for (open, close) in [
        ("<blockquote>", "</blockquote>"),
        ("<ul><li>", "</li></ul>"),
        ("<ol><li><p>", "</p></li></ol>"),
        ("<b>", "</b>"),
        ("<a href=\"https://click.example/\">", "</a>"),
        ("<table><tr><td>", "</td></tr></table>"),
    ] {
        let Rendered {
            md, plain, peak, ..
        } = render(nested(open, close, 3_000));
        eprintln!("{open} x3000: peak {} KiB", peak / 1024);
        assert!(
            md.contains("deepest") && md.contains("after"),
            "{open}: markdown lost the text:\n{md}"
        );
        // Past about 40 levels the indent fills the width and words wrap a
        // few letters to a line; what follows the nesting must still show.
        assert!(plain.contains("after"), "{open}: plain text lost the text");
        assert!(peak < MEMORY_BOUND, "{open}: peak {peak} bytes");
    }
}

#[test]
fn nesting_near_the_input_cap_parses_in_bounded_time() {
    // The parser is quadratic in nesting depth: 100,000 nested <div> took
    // about 10 s per render in a release build before the cap ahead of it
    // (#131), minutes in this debug build. Now each case is well under a
    // second here; the bound leaves room for slow CI runners.
    for (open, close) in [
        ("<div>", "</div>"),
        ("<span>", "</span>"),
        ("<b>", "</b>"),
        // <object> is a scope boundary: <p> inside it doesn't close.
        ("<object><p>", "</object>"),
        // <rt> outside <ruby> nests.
        ("<rt>", ""),
        // <a> closes an open <a>, but not the <div> inside it.
        ("<a href=\"https://click.example/\"><div>", ""),
    ] {
        let depth = 500 * 1024 / (open.len() + close.len());
        let Rendered {
            md, plain, took, ..
        } = render(nested(open, close, depth));
        eprintln!("{open} x{depth}: {took:?}");
        assert!(took < Duration::from_secs(10), "{open} x{depth}: {took:?}");
        assert!(
            md.contains("deepest") && plain.contains("deepest"),
            "{open}"
        );
    }
}

/// Peak heap for both renders of input up to the 512 KB cap. The markdown
/// path peaks near 40x the input (ammonia's tree, then htmd's); the plain
/// path's html2text builds a heavier tree, about 1.6 KB per element, so the
/// worst case is many tiny elements with text (`<b>x</b>` x 60,000: about
/// 96 MB). Measured, not a target: a render that regresses past this fails.
const MEMORY_BOUND: usize = 128 * 1024 * 1024;

#[test]
fn input_over_the_cap_is_cut_on_a_char_boundary() {
    // 2-byte chars straddle the 512 KB cap in both paths; a byte-index cut
    // panicked here (#31).
    for pad in 0..4 {
        let html = format!("<p>{}{}</p>", "x".repeat(pad), "é".repeat(300_000));
        let Rendered {
            md, plain, peak, ..
        } = render(html);
        assert!(
            md.starts_with('x') || md.starts_with('é'),
            "pad {pad}: {:?}",
            &md[..md.len().min(20)]
        );
        assert!(!plain.is_empty(), "pad {pad}: plain text is empty");
        assert!(peak < MEMORY_BOUND, "pad {pad}: peak {peak} bytes");
    }
}

#[test]
fn oversized_input_stays_within_memory() {
    // Far over the cap: only the first 512 KB is parsed, by either path.
    let paragraph = "<p>Quarterly results, <b>bold</b> and <a href=\"https://click.example/r\">a link</a>.</p>\n";
    let html = paragraph.repeat(50 * 1024 * 1024 / paragraph.len());
    let Rendered {
        md, plain, peak, ..
    } = render(html);
    eprintln!("50 MiB input: peak {} KiB", peak / 1024);
    assert!(md.contains("Quarterly results") && plain.contains("Quarterly results"));
    assert!(peak < MEMORY_BOUND + 50 * 1024 * 1024, "peak {peak} bytes");
}

#[test]
fn many_tags_and_attributes_stay_within_memory() {
    for (what, html) in [
        ("tiny tags", "<b>x</b>".repeat(60_000)),
        ("empty elements", "<span></span>".repeat(40_000)),
        (
            "one huge attribute",
            format!(
                "<a href=\"https://click.example/{}\">x</a>",
                "a".repeat(500_000)
            ),
        ),
        ("long unbroken line", "x".repeat(500_000)),
        // The parser reopens a formatting element left open in each
        // paragraph after it, attributes and all (#290): 82 KB came out of
        // ammonia as 200 MB of HTML, and at the input cap it is gigabytes.
        (
            "a copied attribute",
            format!(
                "<p><b title=\"{}\">a</p>{}",
                "x".repeat(50_000),
                "<p>b</p>".repeat(4_000)
            ),
        ),
        // The same through the pass that drops hidden elements (#288),
        // which parses first and runs on mail that mentions `display`.
        (
            "a copied attribute, hidden pass",
            format!(
                "<p style=\"display:block\"><b title=\"{}\">a</p>{}",
                "x".repeat(50_000),
                "<p>b</p>".repeat(4_000)
            ),
        ),
        (
            "long url",
            format!("<p>https://click.example/{}</p>", ")".repeat(400_000)),
        ),
    ] {
        let Rendered { md, peak, .. } = render(html);
        eprintln!("{what}: peak {} KiB, {} bytes out", peak / 1024, md.len());
        assert!(peak < MEMORY_BOUND, "{what}: peak {peak} bytes");
    }
}
