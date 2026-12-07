//! Kani proofs: the page arithmetic and read hold for every input, not just sampled ones. Only
//! built by `cargo kani`; run with `nix run .#check-unsafe -- kani`. The clock's exactness isn't
//! here: proving a 64-by-32-bit multiply exact didn't finish in 10 minutes with either solver, so
//! the property tests check it against 128-bit arithmetic instead.

#![cfg(kani)]

use std::ptr::NonNull;

use instruction_counter_core::{PageClock, PageReading, read_counter_page, sign_extend_counter};
use perf_event_open_sys::bindings::perf_event_mmap_page;

#[kani::proof]
fn sign_extends_every_raw_value_and_width() {
    let raw: u64 = kani::any();
    let width: u16 = kani::any();
    kani::assume((1..=64).contains(&width));

    let low = i128::from(raw) & ((1i128 << width) - 1);
    let expected = if low >> (width - 1) == 1 {
        low - (1i128 << width)
    } else {
        low
    };
    assert_eq!(i128::from(sign_extend_counter(raw, width)), expected);
}

#[kani::proof]
fn never_panics_on_any_clock() {
    let clock = PageClock {
        shift: kani::any(),
        multiplier: kani::any(),
        offset: kani::any(),
        short: kani::any(),
        short_base: kani::any(),
        short_mask: kani::any(),
    };
    clock.convert_cycles(kani::any());
}

/// For any page whose lock is idle, the read returns exactly what the page says, in one pass.
#[kani::proof]
#[kani::unwind(3)]
fn reads_any_idle_page_exactly() {
    let mut page = perf_event_mmap_page::default();
    page.lock = kani::any::<u32>() & !1;
    page.index = kani::any();
    page.offset = kani::any();
    page.pmc_width = kani::any();
    page.time_enabled = kani::any();
    page.time_running = kani::any();
    page.time_shift = kani::any();
    page.time_mult = kani::any();
    page.time_offset = kani::any();
    page.time_cycles = kani::any();
    page.time_mask = kani::any();
    page.__bindgen_anon_1.capabilities = kani::any();
    let raw: u64 = kani::any();
    // A fixed TSC keeps the clock multiply cheap for the solver; the property tests cover the
    // arithmetic for every TSC value.
    let cycles: u64 = 0x0123_4567_89ab_cdef;

    // SAFETY: both union members are plain integers.
    let capabilities = unsafe { page.__bindgen_anon_1.__bindgen_anon_1 };
    let readable = capabilities.cap_user_rdpmc() != 0 && capabilities.cap_user_time() != 0;
    let clock = PageClock {
        shift: page.time_shift,
        multiplier: page.time_mult,
        offset: page.time_offset,
        short: capabilities.cap_user_time_short() != 0,
        short_base: page.time_cycles,
        short_mask: page.time_mask,
    };
    let delta = clock.convert_cycles(cycles);
    let on_hardware = page.index != 0;
    let counter = if on_hardware {
        sign_extend_counter(raw, page.pmc_width)
    } else {
        0
    };
    let expected = PageReading {
        value: page.offset.wrapping_add(counter) as u64,
        enabled_nanos: page.time_enabled.wrapping_add(delta),
        running_nanos: if on_hardware {
            page.time_running.wrapping_add(delta)
        } else {
            page.time_running
        },
    };

    let index = page.index;
    // SAFETY: the page is a live local, borrowed mutably, and nothing writes it during the read.
    let sample = unsafe {
        read_counter_page(
            NonNull::from(&mut page),
            |counter| {
                assert_eq!(counter, index - 1);
                raw
            },
            || cycles,
        )
    };
    assert_eq!(sample, readable.then_some(expected));
}
