//! Reading a counter's mmapped page, over fake pages in ordinary memory, with `rdpmc` and `rdtsc`
//! replaced by closures. No hardware counter is touched.

use std::{
    cell::Cell,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use instruction_counter_core::{PageClock, RawSample, read_counter_page, sign_extend_counter};
use perf_event_open_sys::bindings::perf_event_mmap_page;
use proptest::{prelude::*, property_test};

/// # Fake Page Fields
///
/// The page fields a read uses.
#[derive(Clone, Copy, Debug)]
struct FakePageFields {
    index: u32,
    offset: i64,
    pmc_width: u16,
    time_enabled: u64,
    time_running: u64,
    clock: PageClock,
}

impl FakePageFields {
    /// A user-readable page with these fields and an even (idle) lock.
    fn build_page(&self) -> Box<perf_event_mmap_page> {
        let mut page = Box::<perf_event_mmap_page>::default();
        self.write_into(&mut page);
        let capabilities = unsafe { &mut page.__bindgen_anon_1.__bindgen_anon_1 };
        capabilities.set_cap_user_rdpmc(1);
        capabilities.set_cap_user_time(1);
        capabilities.set_cap_user_time_short(u64::from(self.clock.short));
        page
    }

    fn write_into(&self, page: &mut perf_event_mmap_page) {
        page.index = self.index;
        page.offset = self.offset;
        page.pmc_width = self.pmc_width;
        page.time_enabled = self.time_enabled;
        page.time_running = self.time_running;
        page.time_shift = self.clock.shift;
        page.time_mult = self.clock.multiplier;
        page.time_offset = self.clock.offset;
        page.time_cycles = self.clock.short_base;
        page.time_mask = self.clock.short_mask;
    }

    /// What a read of this page returns when `rdpmc` gives `raw` and `rdtsc` gives `cycles`.
    fn expect_sample(&self, raw: u64, cycles: u64) -> RawSample {
        let delta = self.clock.convert_cycles(cycles);
        let on_hardware = self.index != 0;
        let counter = if on_hardware {
            sign_extend_counter(raw, self.pmc_width)
        } else {
            0
        };
        RawSample {
            value: self.offset.wrapping_add(counter) as u64,
            time_enabled: Duration::from_nanos(self.time_enabled.wrapping_add(delta)),
            time_running: Duration::from_nanos(if on_hardware {
                self.time_running.wrapping_add(delta)
            } else {
                self.time_running
            }),
        }
    }
}

fn any_clock() -> impl Strategy<Value = PageClock> {
    (
        0u16..=32,
        any::<u32>(),
        any::<u64>(),
        any::<bool>(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(shift, multiplier, offset, short, short_base, short_mask)| PageClock {
                shift,
                multiplier,
                offset,
                short,
                short_base,
                short_mask,
            },
        )
}

fn any_page_fields() -> impl Strategy<Value = FakePageFields> {
    (
        prop_oneof![Just(0u32), 1u32..64],
        any::<i64>(),
        1u16..=64,
        any::<u64>(),
        any::<u64>(),
        any_clock(),
    )
        .prop_map(
            |(index, offset, pmc_width, time_enabled, time_running, clock)| FakePageFields {
                index,
                offset,
                pmc_width,
                time_enabled,
                time_running,
                clock,
            },
        )
}

#[property_test]
fn converts_cycles_like_exact_wide_arithmetic(
    #[strategy = 0u16..=32] shift: u16,
    multiplier: u32,
    offset: u64,
    cycles: u64,
) {
    let clock = PageClock {
        shift,
        multiplier,
        offset,
        ..PageClock::default()
    };
    let exact = (u128::from(cycles) * u128::from(multiplier)) >> shift;
    prop_assert_eq!(
        clock.convert_cycles(cycles),
        offset.wrapping_add(exact as u64)
    );
}

#[property_test]
fn wraps_short_counters_around_their_base(clock: (u64, u64), cycles: u64, multiplier: u32) {
    let (short_base, short_mask) = clock;
    let short = PageClock {
        multiplier,
        short: true,
        short_base,
        short_mask,
        ..PageClock::default()
    };
    let wrapped = short_base.wrapping_add(cycles.wrapping_sub(short_base) & short_mask);
    let long = PageClock {
        multiplier,
        ..PageClock::default()
    };
    prop_assert_eq!(short.convert_cycles(cycles), long.convert_cycles(wrapped));
}

#[property_test]
fn never_panics_on_any_clock(shift: u16, multiplier: u32, offset: u64, cycles: u64) {
    let clock = PageClock {
        shift,
        multiplier,
        offset,
        ..PageClock::default()
    };
    clock.convert_cycles(cycles);
}

#[property_test]
fn sign_extends_the_low_width_bits(raw: u64, #[strategy = 1u16..=64] width: u16) {
    let low = i128::from(raw) & ((1i128 << width) - 1);
    let expected = if low >> (width - 1) == 1 {
        low - (1i128 << width)
    } else {
        low
    };
    prop_assert_eq!(i128::from(sign_extend_counter(raw, width)), expected);
}

#[property_test]
fn reads_the_page_and_hardware_counter_it_names(
    #[strategy = any_page_fields()] fields: FakePageFields,
    raw: u64,
    cycles: u64,
) {
    let page = fields.build_page();
    let asked = Cell::new(None);
    let sample = unsafe {
        read_counter_page(
            NonNull::from(&*page),
            |counter| {
                asked.set(Some(counter));
                raw
            },
            || cycles,
        )
    };

    prop_assert_eq!(sample, Some(fields.expect_sample(raw, cycles)));
    prop_assert_eq!(asked.get(), fields.index.checked_sub(1));
}

#[property_test]
fn refuses_pages_without_user_access(
    #[strategy = any_page_fields()] fields: FakePageFields,
    rdpmc_allowed: bool,
    time_allowed: bool,
) {
    prop_assume!(!(rdpmc_allowed && time_allowed));
    let mut page = fields.build_page();
    let capabilities = unsafe { &mut page.__bindgen_anon_1.__bindgen_anon_1 };
    capabilities.set_cap_user_rdpmc(u64::from(rdpmc_allowed));
    capabilities.set_cap_user_time(u64::from(time_allowed));

    let asked = Cell::new(false);
    let sample = unsafe {
        read_counter_page(
            NonNull::from(&*page),
            |_| {
                asked.set(true);
                0
            },
            || 0,
        )
    };
    prop_assert_eq!(sample, None);
    prop_assert!(!asked.get(), "rdpmc ran on a page that doesn't allow it");
}

/// The kernel rewrites the page between a read's start and end; the read must start over and
/// return only the last version. Writes land from inside `rdtsc`, mid-read.
#[property_test]
fn retries_until_no_write_lands_during_the_read(
    #[strategy = proptest::collection::vec(any_page_fields(), 1..6)] versions: Vec<FakePageFields>,
    raw: u64,
    cycles: u64,
) {
    let page = Box::into_raw(versions[0].build_page());
    let writes = Cell::new(1usize);
    let sample = unsafe {
        read_counter_page(
            NonNull::new_unchecked(page),
            |_| raw,
            || {
                if let Some(next) = versions.get(writes.get()) {
                    let page = &mut *page;
                    page.lock += 1;
                    next.write_into(page);
                    page.capabilities_mut()
                        .set_cap_user_time_short(u64::from(next.clock.short));
                    page.lock += 1;
                    writes.set(writes.get() + 1);
                }
                cycles
            },
        )
    };
    let last = versions[versions.len() - 1];
    drop(unsafe { Box::from_raw(page) });

    prop_assert_eq!(sample, Some(last.expect_sample(raw, cycles)));
}

/// A writer on another CPU never yields a torn reading. The real writer is the kernel on the
/// reader's own CPU; this stresses the retry and odd-lock paths harder than it ever does. It's a
/// deliberate data race outside Rust's memory model, like the kernel's page itself, and relies
/// on x86's ordering, so it only runs there.
#[cfg(target_arch = "x86_64")]
#[test]
fn never_tears_a_reading_while_another_thread_writes() {
    let fields = FakePageFields {
        index: 0,
        offset: 0,
        pmc_width: 48,
        time_enabled: 0,
        time_running: 0,
        clock: PageClock::default(),
    };
    let page = Box::into_raw(fields.build_page()) as usize;
    let finished = AtomicBool::new(false);

    thread::scope(|scope| {
        scope.spawn(|| {
            let page = page as *mut perf_event_mmap_page;
            for version in 1..=200_000u64 {
                unsafe {
                    let lock = &raw mut (*page).lock;
                    ptr::write_volatile(lock, ptr::read_volatile(lock) + 1);
                    std::sync::atomic::fence(Ordering::SeqCst);
                    ptr::write_volatile(&raw mut (*page).offset, version as i64);
                    ptr::write_volatile(&raw mut (*page).time_enabled, version);
                    ptr::write_volatile(&raw mut (*page).time_running, version);
                    std::sync::atomic::fence(Ordering::SeqCst);
                    ptr::write_volatile(lock, ptr::read_volatile(lock) + 1);
                }
            }
            finished.store(true, Ordering::SeqCst);
        });

        let mut reads = 0u64;
        while !finished.load(Ordering::SeqCst) {
            let page =
                NonNull::new(page as *mut perf_event_mmap_page).unwrap_or(NonNull::dangling());
            let Some(sample) = (unsafe { read_counter_page(page, |_| 0, || 0) }) else {
                panic!("the page stopped allowing user reads");
            };
            let enabled = sample.time_enabled.as_nanos() as u64;
            assert_eq!(sample.value, enabled, "torn reading: {sample:?}");
            assert_eq!(
                sample.time_running, sample.time_enabled,
                "torn reading: {sample:?}"
            );
            reads += 1;
        }
        assert!(reads > 0);
    });
    drop(unsafe { Box::from_raw(page as *mut perf_event_mmap_page) });
}

trait CapabilitiesMut {
    fn capabilities_mut(
        &mut self,
    ) -> &mut perf_event_open_sys::bindings::perf_event_mmap_page__bindgen_ty_1__bindgen_ty_1;
}

impl CapabilitiesMut for perf_event_mmap_page {
    fn capabilities_mut(
        &mut self,
    ) -> &mut perf_event_open_sys::bindings::perf_event_mmap_page__bindgen_ty_1__bindgen_ty_1 {
        unsafe { &mut self.__bindgen_anon_1.__bindgen_anon_1 }
    }
}
