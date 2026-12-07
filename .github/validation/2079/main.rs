#![allow(dead_code)]
use std::hint::black_box;
use std::time::Instant;

mod ab;
mod base_flags;
mod head_flags;

// Only enabled phases use the application counters. Fail on any unexpected call.
mod draw { pub fn drawn() -> u64 { panic!("A/B phases unexpectedly enabled") } }
mod queue { pub fn presented() -> u64 { panic!("A/B phases unexpectedly enabled") } }

macro_rules! case {
    ($name:ident, $value:expr) => {
        #[unsafe(no_mangle)]
        #[inline(never)]
        pub fn $name(iterations: usize) {
            for _ in 0..iterations {
                black_box($value);
            }
        }
    };
}

case!(base_present, true);
case!(head_present, { ab::presented(); true });
case!(base_flag, base_flags::fast_heap_tables());
case!(head_flag, head_flags::fast_heap_tables());

const N: usize = 8_000_000;
const PAIRS: usize = 31;

fn time_one(run: fn(usize)) -> f64 {
    let start = Instant::now();
    run(black_box(N));
    start.elapsed().as_secs_f64() * 1e9 / N as f64
}

fn measure(label: &str, base: fn(usize), head: fn(usize)) {
    base(N / 2);
    head(N / 2);
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut delta = Vec::new();
    for index in 0..PAIRS {
        let (b, h) = if index % 2 == 0 {
            (time_one(base), time_one(head))
        } else {
            let h = time_one(head);
            (time_one(base), h)
        };
        println!("pair,{label},{index},{b:.4},{h:.4},{:.4}", h - b);
        before.push(b);
        after.push(h);
        delta.push(h - b);
    }
    before.sort_by(f64::total_cmp);
    after.sort_by(f64::total_cmp);
    delta.sort_by(f64::total_cmp);
    println!("summary {label}: base {:.4}, head {:.4}, paired delta {:.4} ns/call (p10 {:.4}, p90 {:.4})",
        before[PAIRS / 2], after[PAIRS / 2], delta[PAIRS / 2], delta[PAIRS / 10], delta[PAIRS * 9 / 10]);
}

fn main() {
    assert!(std::env::var_os("LARP_AB").is_none());
    ab::init();
    assert_eq!(ab::pick("LARP_FAST_HEAP_TABLES"), None);
    assert!(base_flags::fast_heap_tables());
    assert!(head_flags::fast_heap_tables());
    measure("present", base_present, head_present);
    measure("fast_heap_tables", base_flag, head_flag);
}
