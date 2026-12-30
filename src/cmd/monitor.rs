//! Live monitor commands: mon / bufmon / chgmon / evmon.

use crate::io::{arg_bytes, parse_hex, parse_hex_num, parse_u64, Out};
use crate::spi::{restore_event_page, xfer_rx, xfer_silent, NVTSPI};
use crate::sys::{
    mono_ms, mono_us, sleep_us, sys_close, sys_exit, sys_openat, sys_read,
};

// Multi-region change monitor: nvt mon <samples> <interval_us> <addr_hex>:<size_hex> [...]
// Reads all regions each cycle and prints only changed regions with a monotonic timestamp.
pub(crate) unsafe fn mon(argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
            sleep_us(interval);
        }
        i += 1;
    }
    restore_event_page(fd);
    sys_close(fd);
    sys_exit(0);
}

// Buffer monitor: nvt bufmon <addr_hex> <size_hex> <samples> <interval_us> [out_mask_hex]
// Repeatedly reads chip memory and prints one hex line per sample with a monotonic timestamp.
pub(crate) unsafe fn bufmon(_argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
            sleep_us(interval);
        }
        i += 1;
    }
    restore_event_page(fd);
    sys_close(fd);
    sys_exit(0);
}

// Change monitor: nvt chgmon <addr_hex> <size_hex> <duration_ms> <interval_us> <watch_hex> [period_ms]
// Polls chip memory and counts how often the watched byte range (at offset 0 of the read) changes.
pub(crate) unsafe fn chgmon(argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
            sleep_us(interval);
        }
    }
    restore_event_page(fd);
    sys_close(fd);
    sys_exit(0);
}

// Event monitor: nvt evmon <input_event_path> (prints EV_ABS/EV_KEY/EV_SYN with kernel timestamps)
pub(crate) unsafe fn evmon(_argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
