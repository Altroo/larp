use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::{Arc, Weak};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn added(size: usize) {
    let now = LIVE.fetch_add(size, Ordering::Relaxed) + size;
    PEAK.fetch_max(now, Ordering::Relaxed);
}

// Single-threaded probe. Forward storage operations to the system allocator
// and count requested bytes. The atomics do not allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() { added(layout.size()); }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) };
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(ptr, layout, size) };
        if !result.is_null() {
            if size >= layout.size() {
                added(size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - size, Ordering::Relaxed);
            }
        }
        result
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// Stand-ins have identity and reference counts, but no graphics allocation.
mod shadow { pub type Shadow = u32; }
include!("source.rs");

const COPIES: usize = 6_400;
const SLOTS: u32 = 80_000;

fn replace_slots(picks: &mut Picks) -> Weak<u32> {
    let copies: Vec<_> = (0..COPIES as u32).map(Arc::new).collect();
    for slot in 0..SLOTS {
        let index = slot as usize % COPIES;
        let from = u64::from(slot / COPIES as u32) * 256;
        let watch = index as u64 * 0x1_0000;
        let picked = Picked {
            copy: Some((copies[index].clone(), from, from + 1024)),
            watch: (watch, watch + 0x1_0000),
            entry: Some(slot),
        };
        replace(picks, slot, picked);
    }
    Arc::downgrade(&copies[0])
}

fn main() {
    let live = || LIVE.load(Ordering::Relaxed);
    let start = live();
    let mut picks = Picks::default();
    let mut witness = replace_slots(&mut picks);
    let before_publish = live() - start;
    PEAK.store(live(), Ordering::Relaxed);
    publish(&mut picks);
    let first_peak = PEAK.load(Ordering::Relaxed) - start;
    let first_live = live() - start;
    let mut steady = [0; 12];
    let mut replacement_peaks = [0; 12];
    for (bytes, peak) in steady.iter_mut().zip(&mut replacement_peaks) {
        let next = replace_slots(&mut picks);
        // The previous pass returned before this one. No caller holds an old snapshot.
        PEAK.store(live(), Ordering::Relaxed);
        publish(&mut picks);
        *peak = PEAK.load(Ordering::Relaxed) - start;
        assert_eq!(witness.strong_count(), 0);
        witness = next;
        *bytes = live() - start;
    }
    drop(picks);
    assert_eq!(witness.strong_count(), 0);
    drop(witness);
    let after_drop = live() - start;
    assert_eq!(after_drop, 0);
    println!("before_publish={before_publish} first_live={first_live} first_peak={first_peak} steady={steady:?} replacement_peaks={replacement_peaks:?} after_drop={after_drop}");
}
