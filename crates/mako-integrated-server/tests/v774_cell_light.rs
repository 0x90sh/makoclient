//! Asking for light that is known allocates nothing: plants and monsters ask in every tick.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mako_integrated_server::v774::{FlatBlocks, ServerWorld};
use mako_world_v774::Dimension;

thread_local! {
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: hands everything on to the system's allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATED.try_with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn a_question_whose_light_is_known_allocates_nothing() {
    let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::default());
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        world.block(x * 16, 0, z * 16);
    }
    let mut ask = || {
        let mut sum = 0;
        for i in 0..4096 {
            let (x, y, z) = (i & 15, (i >> 8) - 70, i >> 4 & 15);
            sum += world.light(x, y, z, 11).map_or(1000, i32::from);
            sum += world.highest_block(x, z).unwrap_or(1000);
        }
        sum
    };
    let first = ask();
    let before = ALLOCATED.get();
    assert_eq!(ask(), first);
    assert_eq!(ALLOCATED.get() - before, 0);
}
