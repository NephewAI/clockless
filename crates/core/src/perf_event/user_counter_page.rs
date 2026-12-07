//! This module holds `UserCounterPage`: a counter's mmapped `perf_event_mmap_page`, which lets the
//! thread it counts read it with `rdpmc` and `rdtsc` instead of a `read()` syscall. That only
//! works on x86-64, for a counter on the calling thread, when the kernel allows it.
//!
//! The read itself, `read_counter_page`, takes `rdpmc` and `rdtsc` as closures, and its arithmetic
//! is in `PageClock` and `sign_extend_counter`, so tests can drive it over a fake page.

use std::{
    hint::spin_loop,
    os::fd::{AsRawFd, OwnedFd},
    ptr::{self, NonNull},
    sync::atomic::{AtomicI64, AtomicU16, AtomicU32, AtomicU64, Ordering, fence},
    time::Duration,
};

use perf_event_open_sys::bindings::{perf_event_mmap_page, perf_event_mmap_page__bindgen_ty_1};

use crate::RawSample;

/// # User Counter Page
///
/// A counter's mapped page. Unmapped when dropped.
#[derive(Debug)]
pub struct UserCounterPage {
    page: NonNull<perf_event_mmap_page>,
    length: usize,
}

impl UserCounterPage {
    /// # Map Counter Page
    ///
    /// Maps `fd`'s page, or `None` where its counter can't be read from user space.
    pub fn map(fd: &OwnedFd) -> Option<Self> {
        if !cfg!(target_arch = "x86_64") {
            return None;
        }
        // SAFETY: `sysconf` only reads a configuration value.
        let length = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        // SAFETY: a fresh read-only shared mapping of the counter's first page; no existing memory
        // is touched, and failure is checked below.
        let address = unsafe {
            libc::mmap(
                ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if address == libc::MAP_FAILED {
            return None;
        }

        let page = Self {
            page: NonNull::new(address.cast())?,
            length,
        };
        page.read_sample().map(|_| page)
    }

    /// # Read Sample
    ///
    /// The counter's value and times, or `None` if the kernel doesn't allow reading them here.
    pub fn read_sample(&self) -> Option<RawSample> {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: `self.page` stays mapped until `self` drops, only the kernel writes it, and
        // `read_performance_counter` is only called with counter numbers the kernel named in the
        // page while it allows `rdpmc`.
        return unsafe {
            read_counter_page(self.page, read_performance_counter, read_timestamp_counter)
        }
        .map(RawSample::from);
        #[cfg(not(target_arch = "x86_64"))]
        return None;
    }
}

// SAFETY: the page is only ever read, through `read_sample`, and thread counters refuse to be used
// from another thread anyway, so moving it between threads can't cause a data race.
unsafe impl Send for UserCounterPage {}

impl Drop for UserCounterPage {
    fn drop(&mut self) {
        // SAFETY: `page` and `length` came from the `mmap` in `map`, and nothing borrows the page
        // past `self`.
        unsafe { libc::munmap(self.page.as_ptr().cast(), self.length) };
    }
}

/// # Page Clock
///
/// A page's conversion from TSC cycles to nanoseconds since its times were last updated:
/// `offset + cycles * multiplier >> shift`, where short TSCs first wrap `cycles` around
/// `short_base` with `short_mask`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageClock {
    /// `time_shift`.
    pub shift: u16,
    /// `time_mult`.
    pub multiplier: u32,
    /// `time_offset`.
    pub offset: u64,
    /// Whether the TSC is shorter than 64 bits (`cap_user_time_short`).
    pub short: bool,
    /// `time_cycles`, for a short TSC.
    pub short_base: u64,
    /// `time_mask`, for a short TSC.
    pub short_mask: u64,
}

impl PageClock {
    /// # Convert Cycles
    ///
    /// Nanoseconds to add to the page's times at TSC value `cycles`. The multiply is split so it
    /// can't overflow, as in the kernel's documentation.
    pub fn convert_cycles(&self, cycles: u64) -> u64 {
        let cycles = if self.short {
            self.short_base
                .wrapping_add(cycles.wrapping_sub(self.short_base) & self.short_mask)
        } else {
            cycles
        };
        let shift = u32::from(self.shift).min(63);
        let multiplier = u64::from(self.multiplier);
        let quotient = cycles >> shift;
        let remainder = cycles & ((1u64 << shift) - 1);
        self.offset
            .wrapping_add(quotient.wrapping_mul(multiplier))
            .wrapping_add(remainder.wrapping_mul(multiplier) >> shift)
    }
}

/// # Page Reading
///
/// What a read of the page gives, in the page's own units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageReading {
    /// The counter's value.
    pub value: u64,
    /// Nanoseconds the counter was enabled.
    pub enabled_nanos: u64,
    /// Nanoseconds it was on the hardware.
    pub running_nanos: u64,
}

impl From<PageReading> for RawSample {
    fn from(reading: PageReading) -> Self {
        Self {
            value: reading.value,
            time_enabled: Duration::from_nanos(reading.enabled_nanos),
            time_running: Duration::from_nanos(reading.running_nanos),
        }
    }
}

/// # Sign Extend Counter
///
/// A hardware counter's raw `rdpmc` value as signed, keeping only its low `width` bits.
pub fn sign_extend_counter(raw: u64, width: u16) -> i64 {
    let unused = 64 - u32::from(width.clamp(1, 64));
    ((raw << unused) as i64) >> unused
}

/// # Read Counter Page
///
/// Reads a counter's page with the seqlock protocol from `linux/perf_event.h`, retrying while a
/// write is in progress (odd `lock`) or happened during the read. Every field is loaded
/// atomically, since the kernel writes the page concurrently. `read_counter` stands in for
/// `rdpmc`, called with the hardware counter number only while the counter is on the hardware,
/// and `read_cycles` for `rdtsc`. `None` when the page doesn't allow user-space reads.
///
/// # Safety
///
/// `page` must point to a readable, aligned `perf_event_mmap_page` for the whole call, that's
/// only written with atomic or kernel stores. Its fields are read through atomics, which allow
/// interior mutation, so `page` must come from a mapping or a mutable borrow, not a shared
/// reference. `read_counter` must be safe to call with any counter number the page names while
/// it allows user-space reads.
pub unsafe fn read_counter_page(
    page: NonNull<perf_event_mmap_page>,
    mut read_counter: impl FnMut(u32) -> u64,
    mut read_cycles: impl FnMut() -> u64,
) -> Option<PageReading> {
    let page = page.as_ptr();
    macro_rules! field {
        ($($path:ident).+) => { field!($($path).+; Ordering::Relaxed) };
        ($($path:ident).+; $order:expr) => {{
            // SAFETY: the caller guarantees `page` points to a live page; this only computes a
            // field's address, which stays in bounds.
            let field = unsafe { &raw const (*page).$($path).+ };
            // SAFETY: the field is in the live page, naturally aligned in bindgen's `repr(C)`
            // layout, and only written atomically.
            unsafe { PageWord::load(field, $order) }
        }};
    }

    loop {
        let sequence: u32 = field!(lock; Ordering::Acquire);
        if sequence & 1 != 0 {
            spin_loop();
            continue;
        }

        let capabilities = perf_event_mmap_page__bindgen_ty_1 {
            capabilities: field!(__bindgen_anon_1.capabilities),
        };
        // SAFETY: both union members are plain integers, so any bits are a valid bitfield.
        let capabilities = unsafe { capabilities.__bindgen_anon_1 };
        if capabilities.cap_user_rdpmc() == 0 || capabilities.cap_user_time() == 0 {
            return None;
        }

        let index: u32 = field!(index);
        let mut count: i64 = field!(offset);
        if index != 0 {
            let width: u16 = field!(pmc_width);
            count = count.wrapping_add(sign_extend_counter(read_counter(index - 1), width));
        }
        let clock = PageClock {
            shift: field!(time_shift),
            multiplier: field!(time_mult),
            offset: field!(time_offset),
            short: capabilities.cap_user_time_short() != 0,
            short_base: field!(time_cycles),
            short_mask: field!(time_mask),
        };
        let delta = clock.convert_cycles(read_cycles());
        let enabled: u64 = field!(time_enabled);
        let running: u64 = field!(time_running);
        let running = if index == 0 {
            running
        } else {
            running.wrapping_add(delta)
        };

        fence(Ordering::Acquire);
        let unchanged: u32 = field!(lock);
        if unchanged == sequence {
            return Some(PageReading {
                value: count as u64,
                enabled_nanos: enabled.wrapping_add(delta),
                running_nanos: running,
            });
        }
    }
}

/// # Page Word
///
/// A page field type, loaded through its atomic counterpart.
trait PageWord: Copy {
    /// # Safety
    ///
    /// `field` must be aligned, point into memory that stays readable for the call, and only be
    /// written atomically.
    unsafe fn load(field: *const Self, order: Ordering) -> Self;
}

macro_rules! impl_page_word {
    ($($word:ty => $atomic:ty),+) => {$(
        impl PageWord for $word {
            unsafe fn load(field: *const Self, order: Ordering) -> Self {
                // SAFETY: the caller guarantees alignment, liveness and atomic-only writes. It's
                // only loaded, and plain atomic loads of up to 8 bytes are allowed on read-only
                // memory such as the mapped page.
                unsafe { <$atomic>::from_ptr(field.cast_mut()) }.load(order)
            }
        }
    )+};
}

impl_page_word!(u16 => AtomicU16, u32 => AtomicU32, u64 => AtomicU64, i64 => AtomicI64);

/// `rdpmc`: hardware counter `counter`'s raw value. `rdpmc` isn't serializing, so without the
/// `lfence` earlier instructions could still be in flight and the count would jitter. Not marked
/// `nomem`, so the compiler orders it like a fence too. Faults unless the kernel allows `rdpmc`
/// and `counter` is one it set up, which callers check through the page.
#[cfg(target_arch = "x86_64")]
fn read_performance_counter(counter: u32) -> u64 {
    let (low, high): (u32, u32);
    // SAFETY: `lfence` and `rdpmc` only read a counter into `eax:edx`; callers only pass counter
    // numbers the kernel published while it allows user-space `rdpmc`.
    unsafe {
        std::arch::asm!(
            "lfence",
            "rdpmc",
            in("ecx") counter,
            out("eax") low,
            out("edx") high,
            options(nostack, preserves_flags),
        );
    }
    (u64::from(high) << 32) | u64::from(low)
}

/// `rdtsc`: the timestamp counter.
#[cfg(target_arch = "x86_64")]
fn read_timestamp_counter() -> u64 {
    // SAFETY: `rdtsc` only reads the timestamp counter, which user space may always do on Linux.
    unsafe { std::arch::x86_64::_rdtsc() }
}
