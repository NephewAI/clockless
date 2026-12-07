//! This module holds `UserCounterPage`: a counter's mmapped `perf_event_mmap_page`, which lets the
//! thread it counts read it with `rdpmc` and `rdtsc` instead of a `read()` syscall. That only
//! works on x86-64, for a counter on the calling thread, when the kernel allows it.

use std::{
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
        return self.read_with_rdpmc();
        #[cfg(not(target_arch = "x86_64"))]
        return None;
    }

    /// The seqlock read from `linux/perf_event.h`: retry until `lock` is unchanged across it.
    #[cfg(target_arch = "x86_64")]
    fn read_with_rdpmc(&self) -> Option<RawSample> {
        let page = self.page.as_ptr();
        let field = |offset: fn(*mut perf_event_mmap_page) -> *const u64| unsafe {
            ptr::read_volatile(offset(page))
        };
        loop {
            let sequence = unsafe { ptr::read_volatile(&raw const (*page).lock) };
            compiler_fence(Ordering::SeqCst);

            let capabilities = unsafe { ptr::read_volatile(&raw const (*page).__bindgen_anon_1) };
            let capabilities = unsafe { capabilities.__bindgen_anon_1 };
            if capabilities.cap_user_rdpmc() == 0 || capabilities.cap_user_time() == 0 {
                return None;
            }

            let mut enabled = field(|page| unsafe { &raw const (*page).time_enabled });
            let mut running = field(|page| unsafe { &raw const (*page).time_running });
            let index = unsafe { ptr::read_volatile(&raw const (*page).index) };
            let mut count = unsafe { ptr::read_volatile(&raw const (*page).offset) };
            if index != 0 {
                let width = u32::from(unsafe { ptr::read_volatile(&raw const (*page).pmc_width) });
                let unused = 64 - width.min(64);
                let raw = read_performance_counter(index - 1);
                count = count.wrapping_add(((raw << unused) as i64) >> unused);
            }

            let delta = self.read_time_delta(capabilities.cap_user_time_short() != 0);
            enabled = enabled.wrapping_add(delta);
            if index != 0 {
                running = running.wrapping_add(delta);
            }

            compiler_fence(Ordering::SeqCst);
            if unsafe { ptr::read_volatile(&raw const (*page).lock) } == sequence {
                return Some(RawSample {
                    value: count as u64,
                    time_enabled: Duration::from_nanos(enabled),
                    time_running: Duration::from_nanos(running),
                });
            }
        }
    }

    /// Nanoseconds since the kernel last updated the page's times, from the TSC.
    #[cfg(target_arch = "x86_64")]
    fn read_time_delta(&self, short_counter: bool) -> u64 {
        let page = self.page.as_ptr();
        let (shift, multiplier, time_offset, time_cycles, time_mask) = unsafe {
            (
                u32::from(ptr::read_volatile(&raw const (*page).time_shift)),
                u64::from(ptr::read_volatile(&raw const (*page).time_mult)),
                ptr::read_volatile(&raw const (*page).time_offset),
                ptr::read_volatile(&raw const (*page).time_cycles),
                ptr::read_volatile(&raw const (*page).time_mask),
            )
        };

        let mut cycles = unsafe { std::arch::x86_64::_rdtsc() };
        if short_counter {
            cycles = time_cycles.wrapping_add(cycles.wrapping_sub(time_cycles) & time_mask);
        }
        let quotient = cycles >> shift;
        let remainder = cycles & ((1u64 << shift) - 1);
        time_offset
            .wrapping_add(quotient.wrapping_mul(multiplier))
            .wrapping_add(remainder.wrapping_mul(multiplier) >> shift)
    }
}

// The page is only read through `read_sample`, and thread counters refuse other threads anyway.
unsafe impl Send for UserCounterPage {}

impl Drop for UserCounterPage {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.page.as_ptr().cast(), self.length) };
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
