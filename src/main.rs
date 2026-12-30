//! Tiny no_std ARM64 helper for the Oplus/Novatek debug proc mailbox.
//!
//! `/proc/NVTSPI` and `/proc/NVTModeSet` are created by nvt_flash_proc_init().
//! Their read handler treats the *user output buffer* as a request packet:
//!   byte 0: bit7 = write(1)/read(0); bits6..0 = payload length bits 14..8
//!   byte 1: payload length bits 7..0
//!   byte 2..: payload (sent for writes, overwritten with data for reads)
//!
//! Usage:
//!   nvt <proc-path> <op> [<op> ...]
//! Ops:
//!   w:<hex>    raw SPI write through the proc mailbox
//!   r:<n>      raw SPI read of n bytes
//!   s:<ms>     sleep
//!   x:<hex>    write raw bytes to /dev/kmsg (debug marker, optional)

#![no_std]
#![no_main]

use core::arch::global_asm;
use core::ffi::CStr;
use core::panic::PanicInfo;

const NVTSPI: &CStr = c"/proc/NVTSPI";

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

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "mov x0, sp",
    "bl rust_entry",
    "mov x8, #93",
    "svc #0",
);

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
unsafe fn sys_openat(path: *const u8) -> isize {
    syscall3(SYS_OPENAT, AT_FDCWD, path as usize, O_RDONLY)
}

#[inline(always)]
unsafe fn sys_read(fd: isize, buf: *mut u8, len: usize) -> isize {
    syscall3(SYS_READ, fd as usize, buf as usize, len)
}

#[inline(always)]
unsafe fn sys_write(fd: isize, buf: *const u8, len: usize) -> isize {
    syscall3(SYS_WRITE, fd as usize, buf as usize, len)
}

#[inline(always)]
unsafe fn sys_close(fd: isize) {
    syscall3(SYS_CLOSE, fd as usize, 0, 0);
}

#[inline(always)]
fn sys_exit(code: i32) -> ! {
    unsafe {
        syscall3(SYS_EXIT, code as usize, 0, 0);
    }
    loop {
        core::hint::spin_loop();
    }
}

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

fn sleep_ms(ms: u64) {
    let ts = Timespec {
        tv_sec: (ms / 1000) as i64,
        tv_nsec: ((ms % 1000) * 1_000_000) as i64,
    };
    unsafe {
        syscall3(SYS_NANOSLEEP, &ts as *const Timespec as usize, 0, 0);
    }
}

fn mono_ms() -> u64 {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        syscall3(SYS_CLOCK_GETTIME, 1, &mut ts as *mut Timespec as usize, 0);
    }
    (ts.tv_sec as u64) * 1000 + (ts.tv_nsec as u64) / 1_000_000
}

fn mono_us() -> u64 {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        syscall3(SYS_CLOCK_GETTIME, 1, &mut ts as *mut Timespec as usize, 0);
    }
    (ts.tv_sec as u64) * 1_000_000 + (ts.tv_nsec as u64) / 1_000
}

struct Out;

impl Out {
    fn bytes(&self, s: &[u8]) {
        unsafe {
            sys_write(1, s.as_ptr(), s.len());
        }
    }
    fn str(&self, s: &str) {
        self.bytes(s.as_bytes());
    }
    fn hexbyte(&self, b: u8) {
        const H: &[u8; 16] = b"0123456789abcdef";
        let pair = [H[(b >> 4) as usize], H[(b & 15) as usize]];
        self.bytes(&pair);
    }
    fn hex(&self, data: &[u8]) {
        for &b in data {
            self.hexbyte(b);
        }
    }
    fn dec(&self, mut v: u64) {
        let mut buf = [0u8; 24];
        let mut i = buf.len();
        if v == 0 {
            self.str("0");
            return;
        }
        while v > 0 {
            i -= 1;
            buf[i] = b'0' + (v % 10) as u8;
            v /= 10;
        }
        self.bytes(&buf[i..]);
    }
    fn hexdump(&self, data: &[u8]) {
        let mut i = 0;
        while i < data.len() {
            if i != 0 {
                self.str(" ");
            }
            self.hexbyte(data[i]);
            i += 1;
        }
    }
}

unsafe fn cstr_len(mut p: *const u8) -> usize {
    let mut n = 0;
    while *p != 0 {
        n += 1;
        p = p.add(1);
    }
    n
}

unsafe fn arg_bytes<'a>(p: *const u8) -> &'a [u8] {
    core::slice::from_raw_parts(p, cstr_len(p))
}

fn hexval(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn parse_hex(s: &[u8], out: &mut [u8]) -> Option<usize> {
    if !s.len().is_multiple_of(2) || s.len() / 2 > out.len() {
        return None;
    }
    let mut i = 0;
    let mut n = 0;
    while i < s.len() {
        let hi = hexval(s[i])?;
        let lo = hexval(s[i + 1])?;
        out[n] = (hi << 4) | lo;
        n += 1;
        i += 2;
    }
    Some(n)
}

fn parse_u64(s: &[u8]) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    for &c in s {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add((c - b'0') as u64)?;
    }
    Some(v)
}

unsafe fn do_xfer(fd: isize, write: bool, payload: &[u8], out: &Out) {
    if payload.len() > 0x7fff {
        out.str("ERR payload too large\n");
        return;
    }
    let total = payload.len() + 2;
    let mut buf = [0u8; 4096];
    if total > buf.len() {
        out.str("ERR buffer limit 4094\n");
        return;
    }
    let hi = ((payload.len() >> 8) & 0x7f) as u8;
    // nvt_noflash_read(): positive flag -> CTP_SPI_WRITE, negative flag -> CTP_SPI_READ.
    buf[0] = if write { hi } else { 0x80 | hi };
    buf[1] = (payload.len() & 0xff) as u8;
    buf[2..total].copy_from_slice(payload);
    let ret = sys_read(fd, buf.as_mut_ptr(), total);
    if ret < 0 {
        out.str("READ_ERR ret=");
        out.dec(((-ret) as u64) & 0xffff_ffff);
        out.str("\n");
        return;
    }
    if write {
        out.str("W ");
        out.hex(&buf[2..total]);
        out.str(" ret=");
        out.dec(ret as u64);
        out.str("\n");
    } else {
        // nvt_noflash_read() returns 0 on success while still copying the SPI
        // result back into the user buffer, so always show the scratch payload.
        let n = if ret == 0 || (ret as usize) < 2 {
            payload.len()
        } else {
            core::cmp::min((ret as usize) - 2, payload.len())
        };
        out.str("R ");
        out.hexdump(&buf[2..2 + n]);
        out.str(" ret=");
        out.dec(ret as u64);
        out.str("\n");
    }
}

fn parse_hex_num(s: &[u8]) -> Option<u64> {
    let mut i = 0;
    if s.len() >= 2 && s[0] == b'0' && (s[1] == b'x' || s[1] == b'X') {
        i = 2;
    }
    if i >= s.len() {
        return None;
    }
    let mut v: u64 = 0;
    while i < s.len() {
        let d = hexval(s[i])? as u64;
        v = v.checked_mul(16)?.checked_add(d)?;
        i += 1;
    }
    Some(v)
}

unsafe fn xfer_silent(fd: isize, write: bool, payload: &[u8], rx_out: *mut [u8; 8]) -> isize {
    let total = payload.len() + 2;
    let mut buf = [0u8; 64];
    if total > buf.len() {
        return -999;
    }
    let hi = ((payload.len() >> 8) & 0x7f) as u8;
    buf[0] = if write { hi } else { 0x80 | hi };
    buf[1] = (payload.len() & 0xff) as u8;
    buf[2..total].copy_from_slice(payload);
    let ret = sys_read(fd, buf.as_mut_ptr(), total);
    if ret >= 0 && !rx_out.is_null() {
        let out = &mut *rx_out;
        let n = core::cmp::min(payload.len(), 8);
        out[..n].copy_from_slice(&buf[2..2 + n]);
    }
    ret
}

// Restore the chip's page/index register to the event buffer (0x130900: ff 26 12).
// The Novatek driver's IRQ path reads the event buffer without re-setting the page,
// so leaving the page on any other address makes the driver read garbage (checksum
// mismatch) until the page is restored or the firmware is reloaded.
unsafe fn restore_event_page(fd: isize) {
    let _ = xfer_silent(fd, true, &[0xffu8, 0x26, 0x12], core::ptr::null_mut());
}

unsafe fn xfer_rx(fd: isize, write: bool, payload: &[u8], rx: &mut [u8]) -> isize {
    let total = payload.len() + 2;
    let mut buf = [0u8; 600];
    if total > buf.len() || rx.len() > payload.len() {
        return -999;
    }
    let hi = ((payload.len() >> 8) & 0x7f) as u8;
    buf[0] = if write { hi } else { 0x80 | hi };
    buf[1] = (payload.len() & 0xff) as u8;
    buf[2..total].copy_from_slice(payload);
    let ret = sys_read(fd, buf.as_mut_ptr(), total);
    if ret >= 0 {
        rx.copy_from_slice(&buf[2..2 + rx.len()]);
    }
    ret
}

/// # Safety
///
/// `sp` must point to the valid initial Linux arm64 stack (`argc` followed by
/// `argc + 1` argv pointers, each pointing to a NUL-terminated argument).
#[no_mangle]
pub unsafe extern "C" fn rust_entry(sp: *const usize) -> ! {
    let out = Out;
    let argc = *sp;
    let argv = sp.add(1) as *const *const u8;
    // Poke mode: nvt poke <addr_hex> <data_hex> <interval_ms> <count>
    // Repeatedly writes data at chip address addr through /proc/NVTSPI.
    if argc >= 6 && arg_bytes(*argv.add(1)) == b"poke" {
        let addr = parse_hex_num(arg_bytes(*argv.add(2))).unwrap_or(0);
        let data_arg = arg_bytes(*argv.add(3));
        let mut data = [0u8; 64];
        let dlen = match parse_hex(data_arg, &mut data) {
            Some(n) => n,
            None => {
                out.str("BAD_DATA\n");
                sys_exit(2);
            }
        };
        let interval = parse_u64(arg_bytes(*argv.add(4))).unwrap_or(2);
        let count = parse_u64(arg_bytes(*argv.add(5))).unwrap_or(1);
        let off = (addr & 0x7f) as usize;
        if off + dlen > 128 {
            out.str("CROSS_PAGE\n");
            sys_exit(2);
        }
        let fd = sys_openat(NVTSPI.as_ptr().cast());
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        let page = [0xffu8, ((addr >> 15) & 0xff) as u8, ((addr >> 7) & 0xff) as u8];
        let mut tx = [0u8; 66];
        tx[0] = off as u8;
        tx[1..1 + dlen].copy_from_slice(&data[..dlen]);
        let mut i = 0u64;
        while i < count {
            xfer_silent(fd, true, &page, core::ptr::null_mut());
            xfer_silent(fd, true, &tx[..1 + dlen], core::ptr::null_mut());
            if interval > 0 && i + 1 < count {
                sleep_ms(interval);
            }
            i += 1;
        }
        restore_event_page(fd);
        sys_close(fd);
        sys_exit(0);
    }
    // Multi-region change monitor: nvt mon <samples> <interval_us> <addr_hex>:<size_hex> [...]
    // Reads all regions each cycle and prints only changed regions with a monotonic timestamp.
    if argc >= 5 && arg_bytes(*argv.add(1)) == b"mon" {
        let samples = parse_u64(arg_bytes(*argv.add(2))).unwrap_or(100);
        let interval = parse_u64(arg_bytes(*argv.add(3))).unwrap_or(1000);
        let nreg = argc - 4;
        if nreg == 0 || nreg > 8 {
            out.str("BAD_REGS\n");
            sys_exit(2);
        }
        let mut addrs = [0u32; 8];
        let mut sizes = [0usize; 8];
        let mut ok = true;
        for r in 0..nreg {
            let spec = arg_bytes(*argv.add(4 + r));
            let ci = match spec.iter().position(|&ch| ch == b':') {
                Some(c) if c > 0 && c + 1 < spec.len() => c,
                _ => {
                    ok = false;
                    break;
                }
            };
            let a = match parse_hex_num(&spec[..ci]) {
                Some(v) => v as u32,
                None => {
                    ok = false;
                    break;
                }
            };
            let sz = match parse_hex_num(&spec[ci + 1..]) {
                Some(v) => v as usize,
                None => {
                    ok = false;
                    break;
                }
            };
            let off = (a & 0x7f) as usize;
            if sz == 0 || sz > 128 || off + sz > 128 {
                ok = false;
                break;
            }
            addrs[r] = a;
            sizes[r] = sz;
        }
        if !ok {
            out.str("BAD_SPEC\n");
            sys_exit(2);
        }
        let fd = sys_openat(NVTSPI.as_ptr().cast());
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        let mut prev = [[0u8; 128]; 8];
        let mut cur = [0u8; 128];
        let mut have = [false; 8];
        let mut tx = [0u8; 130];
        let mut rx = [0u8; 130];
        let mut i = 0u64;
        while i < samples {
            for r in 0..nreg {
                let a = addrs[r];
                let sz = sizes[r];
                let page = [0xffu8, ((a >> 15) & 0xff) as u8, ((a >> 7) & 0xff) as u8];
                let off = (a & 0x7f) as usize;
                tx[0] = off as u8;
                let n = sz + 1;
                xfer_silent(fd, true, &page, core::ptr::null_mut());
                let t = mono_us();
                let _ = xfer_rx(fd, false, &tx[..n], &mut rx[..n]);
                cur[..sz].copy_from_slice(&rx[1..n]);
                let changed = if have[r] {
                    prev[r][..sz] != cur[..sz]
                } else {
                    true
                };
                if changed {
                    out.dec(t);
                    out.str(" ");
                    out.hex(&[(a >> 24) as u8, (a >> 16) as u8, (a >> 8) as u8, a as u8]);
                    out.str(" ");
                    out.hexdump(&cur[..sz]);
                    out.str("\n");
                    prev[r][..sz].copy_from_slice(&cur[..sz]);
                    have[r] = true;
                }
            }
            if interval > 0 {
                let ts = Timespec {
                    tv_sec: (interval / 1_000_000) as i64,
                    tv_nsec: ((interval % 1_000_000) * 1000) as i64,
                };
                unsafe {
                    syscall3(SYS_NANOSLEEP, &ts as *const Timespec as usize, 0, 0);
                }
            }
            i += 1;
        }
        restore_event_page(fd);
        sys_close(fd);
        sys_exit(0);
    }
    // Buffer monitor: nvt bufmon <addr_hex> <size_hex> <samples> <interval_us> [out_mask_hex]
    // Repeatedly reads chip memory and prints one hex line per sample with a monotonic timestamp.
    if argc >= 6 && arg_bytes(*argv.add(1)) == b"bufmon" {
        let addr = parse_hex_num(arg_bytes(*argv.add(2))).unwrap_or(0);
        let size = parse_hex_num(arg_bytes(*argv.add(3))).unwrap_or(64) as usize;
        let samples = parse_u64(arg_bytes(*argv.add(4))).unwrap_or(100);
        let interval = parse_u64(arg_bytes(*argv.add(5))).unwrap_or(1000);
        let off = (addr & 0x7f) as usize;
        if size == 0 || off + size > 128 {
            out.str("BAD_RANGE\n");
            sys_exit(2);
        }
        let fd = sys_openat(NVTSPI.as_ptr().cast());
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        let page = [0xffu8, ((addr >> 15) & 0xff) as u8, ((addr >> 7) & 0xff) as u8];
        let mut tx = [0u8; 130];
        let mut rx = [0u8; 130];
        tx[0] = off as u8;
        let n = size + 1;
        let mut i = 0u64;
        while i < samples {
            xfer_silent(fd, true, &page, core::ptr::null_mut());
            let t = mono_us();
            let _ = xfer_rx(fd, false, &tx[..n], &mut rx[..n]);
            out.dec(t);
            out.str(" ");
            out.hexdump(&rx[1..n]);
            out.str("\n");
            if interval > 0 {
                let ts = Timespec {
                    tv_sec: (interval / 1_000_000) as i64,
                    tv_nsec: ((interval % 1_000_000) * 1000) as i64,
                };
                unsafe {
                    syscall3(SYS_NANOSLEEP, &ts as *const Timespec as usize, 0, 0);
                }
            }
            i += 1;
        }
        restore_event_page(fd);
        sys_close(fd);
        sys_exit(0);
    }
    // Change monitor: nvt chgmon <addr_hex> <size_hex> <duration_ms> <interval_us> <watch_hex> [period_ms]
    // Polls chip memory and counts how often the watched byte range (at offset 0 of the read) changes.
    if argc >= 7 && arg_bytes(*argv.add(1)) == b"chgmon" {
        let addr = parse_hex_num(arg_bytes(*argv.add(2))).unwrap_or(0);
        let size = parse_hex_num(arg_bytes(*argv.add(3))).unwrap_or(64) as usize;
        let duration = parse_u64(arg_bytes(*argv.add(4))).unwrap_or(2000);
        let interval = parse_u64(arg_bytes(*argv.add(5))).unwrap_or(500);
        let mut watch = [0u8; 32];
        let wlen = parse_hex(arg_bytes(*argv.add(6)), &mut watch).unwrap_or(6);
        let period = if argc >= 8 { parse_u64(arg_bytes(*argv.add(7))).unwrap_or(250) } else { 250 };
        // Optional in-loop poke: params at argv[8]=addr_hex argv[9]=data_hex argv[10]=interval_us
        let poke_enable = argc >= 11;
        let poke_addr = if poke_enable { parse_hex_num(arg_bytes(*argv.add(8))).unwrap_or(0) } else { 0 };
        let mut poke_data = [0u8; 32];
        let poke_len = if poke_enable { parse_hex(arg_bytes(*argv.add(9)), &mut poke_data).unwrap_or(0) } else { 0 };
        let poke_interval = if poke_enable { parse_u64(arg_bytes(*argv.add(10))).unwrap_or(2000) } else { 2000 };
        let poke_off = (poke_addr & 0x7f) as usize;
        let poke_page = [0xffu8, ((poke_addr >> 15) & 0xff) as u8, ((poke_addr >> 7) & 0xff) as u8];
        let mut poke_tx = [0u8; 34];
        poke_tx[0] = poke_off as u8;
        poke_tx[1..1 + poke_len].copy_from_slice(&poke_data[..poke_len]);
        let mut last_poke_us = 0u64;
        let off = (addr & 0x7f) as usize;
        if size == 0 || off + size > 128 || wlen > size {
            out.str("BAD_RANGE\n");
            sys_exit(2);
        }
        let fd = sys_openat(NVTSPI.as_ptr().cast());
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        let page = [0xffu8, ((addr >> 15) & 0xff) as u8, ((addr >> 7) & 0xff) as u8];
        let mut tx = [0u8; 130];
        let mut rx = [0u8; 130];
        tx[0] = off as u8;
        let n = size + 1;
        let mut last = [0u8; 32];
        let mut have = false;
        let mut changes = 0u64;
        let t_start = mono_ms();
        let mut next_report = t_start + period;
        loop {
            let now = mono_ms();
            if now - t_start >= duration {
                break;
            }
            xfer_silent(fd, true, &page, core::ptr::null_mut());
            let _ = xfer_rx(fd, false, &tx[..n], &mut rx[..n]);
            let cur = &rx[1..1 + wlen];
            if have && cur != &last[..wlen] {
                changes += 1;
            }
            last[..wlen].copy_from_slice(&cur[..wlen]);
            have = true;
            if poke_enable && poke_len > 0 && poke_off + poke_len <= 128 {
                let pus = mono_us();
                if last_poke_us == 0 || pus - last_poke_us >= poke_interval {
                    xfer_silent(fd, true, &poke_page, core::ptr::null_mut());
                    xfer_silent(fd, true, &poke_tx[..1 + poke_len], core::ptr::null_mut());
                    last_poke_us = pus;
                }
            }
            if now >= next_report {
                out.dec(now - t_start);
                out.str(" ");
                out.dec(changes);
                out.str(" ");
                out.hex(&cur[..core::cmp::min(wlen, 12)]);
                out.str("\n");
                changes = 0;
                next_report += period;
            }
            if interval > 0 {
                let ts = Timespec {
                    tv_sec: (interval / 1_000_000) as i64,
                    tv_nsec: ((interval % 1_000_000) * 1000) as i64,
                };
                unsafe {
                    syscall3(SYS_NANOSLEEP, &ts as *const Timespec as usize, 0, 0);
                }
            }
        }
        restore_event_page(fd);
        sys_close(fd);
        sys_exit(0);
    }
    // Event monitor: nvt evmon <input_event_path> (prints EV_ABS/EV_KEY/EV_SYN with kernel timestamps)
    if argc >= 3 && arg_bytes(*argv.add(1)) == b"evmon" {
        let fd = sys_openat(*argv.add(2));
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        out.str("READY\n");
        let mut buf = [0u8; 24];
        loop {
            let mut got = 0usize;
            while got < 24 {
                let n = sys_read(fd, buf.as_mut_ptr().add(got), 24 - got);
                if n <= 0 {
                    sys_close(fd);
                    sys_exit(0);
                }
                got += n as usize;
            }
            let sec = i64::from_le_bytes([buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7]]);
            let usec = i64::from_le_bytes([buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15]]);
            let typ = u16::from_le_bytes([buf[16], buf[17]]);
            let code = u16::from_le_bytes([buf[18], buf[19]]);
            let val = i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]);
            if typ == 0 || typ == 3 || typ == 1 {
                out.str("EV ");
                out.dec(sec as u64);
                out.str(".");
                if usec < 100000 { out.str("0"); }
                if usec < 10000 { out.str("0"); }
                if usec < 1000 { out.str("0"); }
                if usec < 100 { out.str("0"); }
                if usec < 10 { out.str("0"); }
                out.dec(usec as u64);
                out.str(" ");
                out.dec(typ as u64);
                out.str(" ");
                out.dec(code as u64);
                out.str(" ");
                if val < 0 {
                    out.str("-");
                    out.dec((-(val as i64)) as u64);
                } else {
                    out.dec(val as u64);
                }
                out.str("\n");
            }
        }
    }
    // Helper mode: nvt cat <path> [uid]  (drops uid to read root/system-owned pstore files)
    if argc >= 3 && arg_bytes(*argv.add(1)) == b"cat" {
        let path = *argv.add(2);
        let mut uid: u64 = 1000;
        if argc >= 4 {
            if let Some(u) = parse_u64(arg_bytes(*argv.add(3))) {
                uid = u;
            }
        }
        syscall3(SYS_SETGID, uid as usize, 0, 0);
        syscall3(SYS_SETUID, uid as usize, 0, 0);
        let fd = sys_openat(path);
        if fd < 0 {
            out.str("OPEN_ERR ret=");
            out.dec(((-fd) as u64) & 0xffff_ffff);
            out.str("\n");
            sys_exit(3);
        }
        let mut buf = [0u8; 1024];
        loop {
            let n = sys_read(fd, buf.as_mut_ptr(), buf.len());
            if n <= 0 {
                break;
            }
            out.bytes(&buf[..n as usize]);
        }
        sys_close(fd);
        sys_exit(0);
    }
    // Fast dump mode: nvt fastdump <start_hex> <size_hex> (512-byte SPI reads, one hex line per chunk)
    if argc >= 4 && arg_bytes(*argv.add(1)) == b"fastdump" {
        let start = parse_hex_num(arg_bytes(*argv.add(2))).unwrap_or(0);
        let size = parse_hex_num(arg_bytes(*argv.add(3))).unwrap_or(0) as usize;
        let fd = sys_openat(NVTSPI.as_ptr().cast());
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        let mut addr = start;
        let end = start + size as u64;
        let mut tx = [0u8; 550];
        let mut rx = [0u8; 550];
        while addr < end {
            let chunk = core::cmp::min(511, (end - addr) as usize);
            let off = (addr & 0x7f) as u8;
            xfer_silent(
                fd,
                true,
                &[0xff, ((addr >> 15) & 0xff) as u8, ((addr >> 7) & 0xff) as u8],
                core::ptr::null_mut(),
            );
            let n = chunk + 1;
            tx[0] = off;
            let ret = xfer_rx(fd, false, &tx[..n], &mut rx[..n]);
            out.str("0x");
            out.hexbyte(((addr >> 24) & 0xff) as u8);
            out.hexbyte(((addr >> 16) & 0xff) as u8);
            out.hexbyte(((addr >> 8) & 0xff) as u8);
            out.hexbyte((addr & 0xff) as u8);
            out.str(" ");
            if ret < 0 {
                out.str("ERR");
            } else {
                out.hexdump(&rx[1..n]);
            }
            out.str("\n");
            addr += chunk as u64;
        }
        restore_event_page(fd);
        sys_close(fd);
        sys_exit(0);
    }
    // Dump mode: nvt dump <start_hex> <size_hex>  (SRAM/register space via page+CTP_SPI_READ)
    if argc >= 4 && arg_bytes(*argv.add(1)) == b"dump" {
        let start = parse_hex_num(arg_bytes(*argv.add(2))).unwrap_or(0);
        let size = parse_hex_num(arg_bytes(*argv.add(3))).unwrap_or(0);
        let fd = sys_openat(NVTSPI.as_ptr().cast());
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        let mut addr = start;
        let end = start + size;
        while addr < end {
            let off = (addr & 0x7f) as usize;
            let chunk = core::cmp::min(128 - off, (end - addr) as usize);
            xfer_silent(
                fd,
                true,
                &[0xff, ((addr >> 15) & 0xff) as u8, ((addr >> 7) & 0xff) as u8],
                core::ptr::null_mut(),
            );
            let n = chunk + 1;
            let mut tx = [0u8; 160];
            let mut rxb = [0u8; 160];
            tx[0] = (addr & 0x7f) as u8;
            let ret = xfer_rx(fd, false, &tx[..n], &mut rxb[..n]);
            out.str("0x");
            out.hexbyte(((addr >> 24) & 0xff) as u8);
            out.hexbyte(((addr >> 16) & 0xff) as u8);
            out.hexbyte(((addr >> 8) & 0xff) as u8);
            out.hexbyte((addr & 0xff) as u8);
            out.str(" ");
            if ret < 0 {
                out.str("ERR ");
            } else {
                out.hexdump(&rxb[1..n]);
            }
            out.str("\n");
            addr += chunk as u64;
        }
        restore_event_page(fd);
        sys_close(fd);
        sys_exit(0);
    }
    // Fuzz mode: nvt scan <host|ext> <start_hex> <end_hex> [arg_hex]
    if argc >= 5 && arg_bytes(*argv.add(1)) == b"scan" {
        let mode = arg_bytes(*argv.add(2));
        let start = parse_hex_num(arg_bytes(*argv.add(3))).unwrap_or(0) as u32;
        let end = parse_hex_num(arg_bytes(*argv.add(4))).unwrap_or(0) as u32;
        let arg: Option<u8> = if argc >= 6 { parse_hex_num(arg_bytes(*argv.add(5))).map(|v| v as u8) } else { None };
        let hold: u64 = if argc >= 7 { parse_u64(arg_bytes(*argv.add(6))).unwrap_or(20) } else { 20 };
        let fd = sys_openat(NVTSPI.as_ptr().cast());
        if fd < 0 {
            out.str("OPEN_ERR\n");
            sys_exit(3);
        }
        let mut c = start;
        while c <= end {
            let cu = c as u8;
            let t0 = mono_ms();
            // set page to EVENT_BUF_ADDR 0x130900: ff 26 12
            xfer_silent(fd, true, &[0xff, 0x26, 0x12], core::ptr::null_mut());
            if mode == b"host" {
                xfer_silent(fd, true, &[0x50, cu], core::ptr::null_mut());
            } else if mode == b"ext" {
                if let Some(a) = arg {
                    xfer_silent(fd, true, &[0x50, 0x7f, cu, a], core::ptr::null_mut());
                } else {
                    xfer_silent(fd, true, &[0x50, 0x7f, cu], core::ptr::null_mut());
                }
            } else if mode == b"raw" {
                // single host command with extra byte: 50 cmd arg
                let a = arg.unwrap_or(0);
                xfer_silent(fd, true, &[0x50, cu, a], core::ptr::null_mut());
            }
            sleep_ms(hold);
            let mut rx = [0u8; 8];
            let n = xfer_silent(fd, false, &[0x50, 0xff, 0x00, 0x00], &mut rx);
            out.str("t=");
            out.dec(t0);
            out.str(" cmd=");
            out.hexbyte(cu);
            out.str(" n=");
            out.dec(if n > 0 { n as u64 } else { 0 });
            out.str(" rx=");
            out.hexdump(&rx[..4]);
            out.str("\n");
            if c == 0xff { break; }
            c += 1;
            sleep_ms(5);
        }
        sys_close(fd);
        sys_exit(0);
    }
    if argc < 3 {
        out.str("usage: nvt <proc> <w:hex|r:n|q:hex|s:ms>...\n");
        sys_exit(2);
    }
    let path = *argv.add(1);
    let fd = sys_openat(path);
    if fd < 0 {
        out.str("OPEN_ERR ");
        out.hex(arg_bytes(path));
        out.str(" ret=");
        out.dec(((-fd) as u64) & 0xffff_ffff);
        out.str("\n");
        sys_exit(3);
    }
    let mut payload = [0u8; 2048];
    let mut i = 2usize;
    while i < argc {
        let a = arg_bytes(*argv.add(i));
        if a.len() >= 2 && a[1] == b':' {
            match a[0] {
                b'w' => {
                    if let Some(n) = parse_hex(&a[2..], &mut payload) {
                        do_xfer(fd, true, &payload[..n], &out);
                    } else {
                        out.str("ERR bad hex\n");
                    }
                }
                b'r' => {
                    if let Some(n) = parse_u64(&a[2..]) {
                        let n = n as usize;
                        if n <= payload.len() {
                            payload[..n].fill(0);
                            do_xfer(fd, false, &payload[..n], &out);
                        } else {
                            out.str("ERR read too large\n");
                        }
                    } else {
                        out.str("ERR bad len\n");
                    }
                }
                b'q' => {
                    if let Some(n) = parse_hex(&a[2..], &mut payload) {
                        do_xfer(fd, false, &payload[..n], &out);
                    } else {
                        out.str("ERR bad hex\n");
                    }
                }
                b's' => {
                    if let Some(ms) = parse_u64(&a[2..]) {
                        sleep_ms(ms);
                    } else {
                        out.str("ERR bad ms\n");
                    }
                }
                _ => {
                    out.str("ERR op\n");
                }
            }
        } else {
            out.str("ERR arg\n");
        }
        i += 1;
    }
    sys_close(fd);
    sys_exit(0);
}

/// # Safety
///
/// `dst` must be valid for writes of `n` bytes.
#[no_mangle]
pub unsafe extern "C" fn memset(dst: *mut u8, c: i32, n: usize) -> *mut u8 {
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(dst.add(i), c as u8);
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
pub unsafe extern "C" fn memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(dst.add(i), core::ptr::read_volatile(src.add(i)));
        i += 1;
    }
    dst
}

/// # Safety
///
/// `dst` must be valid for writes of `n` bytes and `src` must be valid for
/// reads of `n` bytes; the two regions may overlap.
#[no_mangle]
pub unsafe extern "C" fn memmove(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if (dst as usize) <= (src as usize) || (dst as usize) >= (src as usize) + n {
        memcpy(dst, src, n)
    } else {
        let mut i = n;
        while i > 0 {
            i -= 1;
            core::ptr::write_volatile(dst.add(i), core::ptr::read_volatile(src.add(i)));
        }
        dst
    }
}

/// # Safety
///
/// `a` and `b` must each be valid for reads of `n` bytes.
#[no_mangle]
pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    while i < n {
        let x = core::ptr::read_volatile(a.add(i));
        let y = core::ptr::read_volatile(b.add(i));
        if x != y {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    unsafe {
        sys_write(2, b"panic\n".as_ptr(), 6);
    }
    sys_exit(101);
}
