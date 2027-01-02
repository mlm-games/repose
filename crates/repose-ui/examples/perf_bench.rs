//! Frame-cost benchmark for `LayoutEngine::layout_frame`.
//! `cargo run --release -p repose-ui --example perf_bench [filter]`
use repose_core::*;
use repose_ui::layout::LayoutEngine;
use repose_ui::{
    Column, Interactions, LazyColumn, LazyColumnConfig, LazyColumnState, Row, Text, ViewExt,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(l.size() as u64, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static GLOBAL: Counting = Counting;

fn row(i: usize, label: String, boundary: bool) -> View {
    let mut m = Modifier::new()
        .key(i as u64 + 1)
        .fill_max_width()
        .padding(Dp(4.0));
    if boundary {
        m = m.repaint_boundary();
    }
    Row(m).child((
        Text(label),
        Column(Modifier::new().padding(Dp(2.0)))
            .child((Text(format!("Subtitle {i}")), Text("Delivered"))),
    ))
}

fn list(n: usize, tick: usize, boundary: bool) -> View {
    let rows: Vec<View> = (0..n)
        .map(|i| {
            let label = if i == 0 {
                format!("Counter {tick}")
            } else {
                format!("Item {i}")
            };
            row(i, label, boundary)
        })
        .collect();
    Column(Modifier::new().fill_max_width()).with_children(rows)
}

struct Out {
    us: Vec<f64>,
    allocs: u64,
    bytes: u64,
    hash: u64,
}

fn frame(e: &mut LayoutEngine, v: &View, inter: &Interactions, out: &mut Out) {
    frame_sized(e, v, inter, (1000, 800), out)
}

fn frame_sized(
    e: &mut LayoutEngine,
    v: &View,
    inter: &Interactions,
    px: (u32, u32),
    out: &mut Out,
) {
    let (a, b) = (ALLOCS.load(Relaxed), BYTES.load(Relaxed));
    let t = Instant::now();
    let (scene, hits, sems) = e.layout_frame(v, px, &HashMap::new(), inter, None);
    out.us.push(t.elapsed().as_secs_f64() * 1e6);
    out.allocs += ALLOCS.load(Relaxed) - a;
    out.bytes += BYTES.load(Relaxed) - b;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    out.hash.hash(&mut h);
    format!("{:?}", scene.nodes).hash(&mut h);
    for r in &hits {
        (r.id, format!("{:?}", r.rect)).hash(&mut h);
    }
    sems.len().hash(&mut h);
    out.hash = h.finish();
}

fn report(name: &str, mut o: Out) {
    let n = o.us.len() as u64;
    o.us.sort_by(f64::total_cmp);
    println!(
        "{{\"name\":\"{name}\",\"frames\":{n},\"median_us\":{:.1},\"min_us\":{:.1},\"p95_us\":{:.1},\"allocs\":{},\"kib\":{},\"hash\":\"{:016x}\"}}",
        o.us[o.us.len() / 2],
        o.us[0],
        o.us[(o.us.len() * 95 / 100).min(o.us.len() - 1)],
        o.allocs / n,
        o.bytes / n / 1024,
        o.hash
    );
}

fn run(name: &str, warm: usize, frames: usize, mut f: impl FnMut(usize, &mut Out)) {
    if std::env::args().nth(1).is_some_and(|a| !name.contains(&a)) {
        return;
    }
    let new = || Out {
        us: vec![],
        allocs: 0,
        bytes: 0,
        hash: 0,
    };
    let mut o = new();
    for i in 0..warm {
        f(i, &mut o);
    }
    let mut o = new();
    for i in 0..frames {
        f(warm + i, &mut o);
    }
    report(name, o);
}

fn main() {
    println!(
        "{{\"sizeof_modifier\":{},\"sizeof_view\":{},\"sizeof_theme\":{}}}",
        size_of::<Modifier>(),
        size_of::<View>(),
        size_of::<repose_core::locals::Theme>()
    );
    let none = Interactions::default();

    for n in [200usize, 1000] {
        let mut e = LayoutEngine::new();
        let v = list(n, 0, false);
        run(&format!("static_{n}"), 5, 100, |_, o| {
            frame(&mut e, &v, &none, o)
        });
    }
    for n in [200usize, 1000] {
        let mut e = LayoutEngine::new();
        run(&format!("one_text_changes_{n}"), 5, 60, |i, o| {
            let v = list(n, i, false);
            frame(&mut e, &v, &none, o)
        });
    }
    for n in [20usize, 100, 500] {
        let mut e = LayoutEngine::new();
        let v = list(n, 0, true);
        run(&format!("boundaries_static_{n}"), 5, 100, |_, o| {
            frame(&mut e, &v, &none, o)
        });
    }
    for n in [100usize, 500] {
        let mut e = LayoutEngine::new();
        run(&format!("boundaries_one_changes_{n}"), 5, 60, |i, o| {
            let v = list(n, i, true);
            frame(&mut e, &v, &none, o)
        });
    }
    // Mount n rows, then unmount them all. Only the unmount frame is timed.
    for n in [250usize, 500, 1000, 2000] {
        let (full, empty) = (list(n, 0, false), list(1, 0, false));
        run(&format!("unmount_{n}"), 1, 7, |_, o| {
            let mut e = LayoutEngine::new();
            let mut skip = Out {
                us: vec![],
                allocs: 0,
                bytes: 0,
                hash: 0,
            };
            frame(&mut e, &full, &none, &mut skip);
            frame(&mut e, &empty, &none, o);
        });
    }
    // First layout of n rows. Shaping is warm after the first pass, so this is
    // layout cost rather than font cost.
    for n in [250usize, 500, 1000, 2000] {
        let full = list(n, 0, false);
        run(&format!("mount_{n}"), 1, 7, |_, o| {
            let mut e = LayoutEngine::new();
            frame(&mut e, &full, &none, o);
        });
    }
    // A screen of text that has never been shaped before.
    for n in [50usize, 250] {
        run(&format!("new_text_{n}"), 2, 15, |i, o| {
            let rows = (0..n)
                .map(|r| Text(format!("Screen {i} row {r} loaded")))
                .collect();
            let v = Column(Modifier::new().fill_max_width()).with_children(rows);
            let mut e = LayoutEngine::new();
            frame(&mut e, &v, &none, o);
        });
    }
    // Window drag: every frame has a new width.
    for n in [250usize, 1000] {
        let full = list(n, 0, false);
        let mut e = LayoutEngine::new();
        run(&format!("resize_{n}"), 2, 15, |i, o| {
            frame_sized(&mut e, &full, &none, (900 + i as u32, 800), o);
        });
    }
    for n in [1000usize, 10000] {
        let state = Rc::new(LazyColumnState::new());
        state.set_overscroll_enabled(false);
        let mut e = LayoutEngine::new();
        run(&format!("lazy_scroll_{n}"), 5, 120, |i, o| {
            let _ = i;
            state.scroll_by_px(24.0);
            let v = lazy(n, &state);
            frame(&mut e, &v, &none, o)
        });
        run(&format!("lazy_idle_{n}"), 5, 60, |_, o| {
            let v = lazy(n, &state);
            frame(&mut e, &v, &none, o)
        });
    }
}

fn lazy(n: usize, state: &Rc<LazyColumnState>) -> View {
    repose_ui::Box(Modifier::new().fill_max_size()).child(LazyColumn(
        (0..n).collect(),
        |i| *i as u64 + 1,
        |i, _| row(i, format!("Item {i}"), false),
        LazyColumnConfig {
            state: state.clone(),
            modifier: Modifier::new().fill_max_size(),
            // The scrollbar fades on wall-clock time; hide it so scene hashes
            // are reproducible.
            show_scrollbar: false,
            ..Default::default()
        },
    ))
}
