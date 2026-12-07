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
    sync::atomic::{Ordering, compiler_fence},
    time::Duration,
};

use perf_event_open_sys::bindings::perf_event_mmap_page;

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
        let length = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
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
        return unsafe {
            read_counter_page(self.page, read_performance_counter, || {
                std::arch::x86_64::_rdtsc()
            })
        };
        #[cfg(not(target_arch = "x86_64"))]
        return None;
    }
}

// The page is only read through `read_sample`, and thread counters refuse other threads anyway.
unsafe impl Send for UserCounterPage {}

impl Drop for UserCounterPage {
    fn drop(&mut self) {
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
/// write is in progress (odd `lock`) or happened during the read. `read_counter` stands in for
/// `rdpmc`, called with the hardware counter number only while the counter is on the hardware,
/// and `read_cycles` for `rdtsc`. `None` when the page doesn't allow user-space reads.
///
/// # Safety
///
/// `page` must point to a readable `perf_event_mmap_page` for the whole call, and `read_counter`
/// must be safe to call with any counter number the page names.
pub unsafe fn read_counter_page(
    page: NonNull<perf_event_mmap_page>,
    mut read_counter: impl FnMut(u32) -> u64,
    mut read_cycles: impl FnMut() -> u64,
) -> Option<RawSample> {
    let page = page.as_ptr();
    macro_rules! field {
        ($name:ident) => {
            unsafe { ptr::read_volatile(&raw const (*page).$name) }
        };
    }

    loop {
        let sequence = field!(lock);
        if sequence & 1 != 0 {
            spin_loop();
            continue;
        }
        compiler_fence(Ordering::SeqCst);

        let capabilities = field!(__bindgen_anon_1);
        let capabilities = unsafe { capabilities.__bindgen_anon_1 };
        if capabilities.cap_user_rdpmc() == 0 || capabilities.cap_user_time() == 0 {
            return None;
        }

        let index = field!(index);
        let mut count = field!(offset);
        if index != 0 {
            count = count.wrapping_add(sign_extend_counter(
                read_counter(index - 1),
                field!(pmc_width),
            ));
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
        let enabled = field!(time_enabled).wrapping_add(delta);
        let running = match index {
            0 => field!(time_running),
            _ => field!(time_running).wrapping_add(delta),
        };

        compiler_fence(Ordering::SeqCst);
        if field!(lock) == sequence {
            return Some(RawSample {
                value: count as u64,
                time_enabled: Duration::from_nanos(enabled),
                time_running: Duration::from_nanos(running),
            });
        }
    }
}

/// `rdpmc`: hardware counter `counter`'s raw value. `rdpmc` isn't serializing, so without the
/// `lfence` earlier instructions could still be in flight and the count would jitter. Not marked
/// `nomem`, so the compiler orders it like a fence too.
#[cfg(target_arch = "x86_64")]
fn read_performance_counter(counter: u32) -> u64 {
    let (low, high): (u32, u32);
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
