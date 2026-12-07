//! Reading a counter's mmapped page, over fake pages in ordinary memory, with `rdpmc` and `rdtsc`
//! replaced by closures. No hardware counter is touched.

use std::{
    cell::Cell,
    ptr::NonNull,
    sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering, fence},
    thread,
    time::Duration,
};

use instruction_counter_core::{PageClock, RawSample, read_counter_page, sign_extend_counter};
use perf_event_open_sys::bindings::{
    perf_event_mmap_page, perf_event_mmap_page__bindgen_ty_1__bindgen_ty_1,
};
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
        let capabilities = page.capabilities_mut();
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
    let mut page = fields.build_page();
    let asked = Cell::new(None);
    // SAFETY: the page is a live box that nothing writes during the read.
    let sample = unsafe {
        read_counter_page(
            NonNull::from(&mut *page),
            |counter| {
                asked.set(Some(counter));
                raw
            },
            || cycles,
        )
    };

    prop_assert_eq!(
        sample.map(RawSample::from),
        Some(fields.expect_sample(raw, cycles))
    );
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
    let capabilities = page.capabilities_mut();
    capabilities.set_cap_user_rdpmc(u64::from(rdpmc_allowed));
    capabilities.set_cap_user_time(u64::from(time_allowed));

    let asked = Cell::new(false);
    // SAFETY: the page is a live box that nothing writes during the read.
    let sample = unsafe {
        read_counter_page(
            NonNull::from(&mut *page),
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
    let page = NonNull::from(Box::leak(versions[0].build_page()));
    let writes = Cell::new(1usize);
    let rewrite_mid_read = || {
        if let Some(next) = versions.get(writes.get()) {
            // SAFETY: the page is leaked until reclaimed below, the reader holds only a raw
            // pointer, and this runs on the reader's thread between its loads.
            let page = unsafe { &mut *page.as_ptr() };
            page.lock += 1;
            next.write_into(page);
            page.capabilities_mut()
                .set_cap_user_time_short(u64::from(next.clock.short));
            page.lock += 1;
            writes.set(writes.get() + 1);
        }
        cycles
    };
    // SAFETY: the page is live until reclaimed below, and only written on this thread.
    let sample = unsafe { read_counter_page(page, |_| raw, rewrite_mid_read) };
    let last = versions[versions.len() - 1];
    // SAFETY: `page` came from `Box::leak`, and the read is over.
    drop(unsafe { Box::from_raw(page.as_ptr()) });

    prop_assert_eq!(
        sample.map(RawSample::from),
        Some(last.expect_sample(raw, cycles))
    );
}

/// A writer on another CPU never yields a torn reading. The real writer is the kernel on the
/// reader's own CPU; this stresses the retry and odd-lock paths harder than it ever does. Both sides
/// use atomics, so the race is well defined and Miri and ThreadSanitizer can check it.
#[test]
fn never_tears_a_reading_while_another_thread_writes() {
    const VERSIONS: u64 = if cfg!(miri) { 200 } else { 200_000 };
    let fields = FakePageFields {
        index: 0,
        offset: 0,
        pmc_width: 48,
        time_enabled: 0,
        time_running: 0,
        clock: PageClock::default(),
    };
    let page = NonNull::from(Box::leak(fields.build_page()));
    // SAFETY: the page is leaked until reclaimed at the end, and from here on only accessed
    // atomically.
    let writer = unsafe { AtomicPage::from_page(page) };
    let finished = AtomicBool::new(false);

    thread::scope(|scope| {
        scope.spawn(|| {
            for version in 1..=VERSIONS {
                let lock = writer.lock.load(Ordering::Relaxed);
                writer.lock.store(lock + 1, Ordering::Relaxed);
                fence(Ordering::Release);
                writer.offset.store(version as i64, Ordering::Relaxed);
                writer.time_enabled.store(version, Ordering::Relaxed);
                writer.time_running.store(version, Ordering::Relaxed);
                writer.lock.store(lock + 2, Ordering::Release);
            }
            finished.store(true, Ordering::Release);
        });

        let mut reads = 0u64;
        while !finished.load(Ordering::Acquire) {
            // SAFETY: the page is live, and the writer only stores atomically.
            let Some(sample) = (unsafe { read_counter_page(page, |_| 0, || 0) }) else {
                panic!("the page stopped allowing user reads");
            };
            assert_eq!(
                sample.value, sample.enabled_nanos,
                "torn reading: {sample:?}"
            );
            assert_eq!(
                sample.running_nanos, sample.enabled_nanos,
                "torn reading: {sample:?}"
            );
            reads += 1;
        }
        assert!(reads > 0);
    });
    // SAFETY: `page` came from `Box::leak`, and both threads are done with it.
    drop(unsafe { Box::from_raw(page.as_ptr()) });
}

/// # Atomic Page
///
/// The page fields the racing writer stores, as atomics.
struct AtomicPage<'page> {
    lock: &'page AtomicU32,
    offset: &'page AtomicI64,
    time_enabled: &'page AtomicU64,
    time_running: &'page AtomicU64,
}

impl AtomicPage<'_> {
    /// # Safety
    ///
    /// `page` must stay live and aligned for the borrow, and its fields only be accessed
    /// atomically meanwhile.
    unsafe fn from_page(page: NonNull<perf_event_mmap_page>) -> Self {
        let page = page.as_ptr();
        // SAFETY: the caller guarantees `page` is live; these only compute field addresses.
        let lock = unsafe { &raw mut (*page).lock };
        // SAFETY: as above.
        let offset = unsafe { &raw mut (*page).offset };
        // SAFETY: as above.
        let time_enabled = unsafe { &raw mut (*page).time_enabled };
        // SAFETY: as above.
        let time_running = unsafe { &raw mut (*page).time_running };
        Self {
            // SAFETY: each field is aligned, live and only accessed atomically, per the caller.
            lock: unsafe { AtomicU32::from_ptr(lock) },
            // SAFETY: as above.
            offset: unsafe { AtomicI64::from_ptr(offset) },
            // SAFETY: as above.
            time_enabled: unsafe { AtomicU64::from_ptr(time_enabled) },
            // SAFETY: as above.
            time_running: unsafe { AtomicU64::from_ptr(time_running) },
        }
    }
}

trait CapabilitiesMut {
    fn capabilities_mut(&mut self) -> &mut perf_event_mmap_page__bindgen_ty_1__bindgen_ty_1;
}

impl CapabilitiesMut for perf_event_mmap_page {
    fn capabilities_mut(&mut self) -> &mut perf_event_mmap_page__bindgen_ty_1__bindgen_ty_1 {
        // SAFETY: both union members are plain integers, so either view of the bits is valid.
        unsafe { &mut self.__bindgen_anon_1.__bindgen_anon_1 }
    }
}
