//! Raw Linux aarch64 syscall wrappers and minimal libc memory shims.

use core::ffi::c_void;

const SYS_OPENAT: usize = 56;
const SYS_CLOSE: usize = 57;
const SYS_READ: usize = 63;
const SYS_WRITE: usize = 64;
const SYS_EXIT: usize = 93;
const SYS_NANOSLEEP: usize = 101;
const SYS_CLOCK_GETTIME: usize = 113;
const SYS_SETGID: usize = 144;
const SYS_SETUID: usize = 146;

const AT_FDCWD: usize = (-100isize) as usize;
const O_RDONLY: usize = 0;

#[inline(always)]
unsafe fn syscall3(nr: usize, a0: usize, a1: usize, a2: usize) -> isize {
    let ret: isize;
    core::arch::asm!(
        "svc 0",
        in("x8") nr,
        in("x0") a0,
        in("x1") a1,
        in("x2") a2,
        lateout("x0") ret,
        options(nostack)
    );
    ret
}

#[inline(always)]
pub(crate) unsafe fn sys_openat(path: *const u8) -> isize {
    syscall3(SYS_OPENAT, AT_FDCWD, path as usize, O_RDONLY)
}

#[inline(always)]
pub(crate) unsafe fn sys_read(fd: isize, buf: *mut u8, len: usize) -> isize {
    syscall3(SYS_READ, fd as usize, buf as usize, len)
}

#[inline(always)]
pub(crate) unsafe fn sys_write(fd: isize, buf: *const u8, len: usize) -> isize {
    syscall3(SYS_WRITE, fd as usize, buf as usize, len)
}

#[inline(always)]
pub(crate) unsafe fn sys_close(fd: isize) {
    syscall3(SYS_CLOSE, fd as usize, 0, 0);
}

#[inline(always)]
pub(crate) fn sys_exit(code: i32) -> ! {
    unsafe {
        syscall3(SYS_EXIT, code as usize, 0, 0);
    }
    loop {
        core::hint::spin_loop();
    }
}

#[inline(always)]
pub(crate) fn set_ids(uid: u64) {
    unsafe {
        syscall3(SYS_SETGID, uid as usize, 0, 0);
        syscall3(SYS_SETUID, uid as usize, 0, 0);
    }
}

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

pub(crate) fn sleep_ms(ms: u64) {
    let ts = Timespec {
        tv_sec: (ms / 1000) as i64,
        tv_nsec: ((ms % 1000) * 1_000_000) as i64,
    };
    unsafe {
        syscall3(SYS_NANOSLEEP, &ts as *const Timespec as usize, 0, 0);
    }
}

pub(crate) fn sleep_us(us: u64) {
    let ts = Timespec {
        tv_sec: (us / 1_000_000) as i64,
        tv_nsec: ((us % 1_000_000) * 1000) as i64,
    };
    unsafe {
        syscall3(SYS_NANOSLEEP, &ts as *const Timespec as usize, 0, 0);
    }
}

pub(crate) fn mono_ms() -> u64 {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        syscall3(SYS_CLOCK_GETTIME, 1, &mut ts as *mut Timespec as usize, 0);
    }
    (ts.tv_sec as u64) * 1000 + (ts.tv_nsec as u64) / 1_000_000
}

pub(crate) fn mono_us() -> u64 {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        syscall3(SYS_CLOCK_GETTIME, 1, &mut ts as *mut Timespec as usize, 0);
    }
    (ts.tv_sec as u64) * 1_000_000 + (ts.tv_nsec as u64) / 1_000
}

/// # Safety
///
/// `dst` must be valid for writes of `n` bytes.
#[no_mangle]
pub unsafe extern "C" fn memset(dst: *mut c_void, c: i32, n: usize) -> *mut c_void {
    let p = dst.cast::<u8>();
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(p.add(i), c as u8);
        i += 1;
    }
    dst
}

/// # Safety
///
/// `s` must point to a valid NUL-terminated byte string.
#[no_mangle]
pub unsafe extern "C" fn strlen(s: *const u8) -> usize {
    let mut n = 0;
    while core::ptr::read_volatile(s.add(n)) != 0 {
        n += 1;
    }
    n
}

/// # Safety
///
/// `dst` must be valid for writes of `n` bytes and `src` must be valid for
/// reads of `n` bytes; the two regions must not overlap.
#[no_mangle]
pub unsafe extern "C" fn memcpy(
    dst: *mut c_void,
    src: *const c_void,
    n: usize,
) -> *mut c_void {
    let d = dst.cast::<u8>();
    let s = src.cast::<u8>();
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(d.add(i), core::ptr::read_volatile(s.add(i)));
        i += 1;
    }
    dst
}

/// # Safety
///
/// `dst` must be valid for writes of `n` bytes and `src` must be valid for
/// reads of `n` bytes; the two regions may overlap.
#[no_mangle]
pub unsafe extern "C" fn memmove(
    dst: *mut c_void,
    src: *const c_void,
    n: usize,
) -> *mut c_void {
    let d = dst.cast::<u8>();
    let s = src.cast::<u8>();
    if (dst as usize) <= (src as usize) || (dst as usize) >= (src as usize) + n {
        memcpy(dst, src, n)
    } else {
        let mut i = n;
        while i > 0 {
            i -= 1;
            core::ptr::write_volatile(d.add(i), core::ptr::read_volatile(s.add(i)));
        }
        dst
    }
}

/// # Safety
///
/// `a` and `b` must each be valid for reads of `n` bytes.
#[no_mangle]
pub unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
    let pa = a.cast::<u8>();
    let pb = b.cast::<u8>();
    let mut i = 0;
    while i < n {
        let x = core::ptr::read_volatile(pa.add(i));
        let y = core::ptr::read_volatile(pb.add(i));
        if x != y {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}
