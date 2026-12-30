//! `nvt poke <addr_hex> <data_hex> <interval_ms> <count>`

use crate::io::{arg_bytes, parse_hex, parse_hex_num, parse_u64, Out};
use crate::spi::{restore_event_page, xfer_silent, NVTSPI};
use crate::sys::{sleep_ms, sys_close, sys_exit, sys_openat};

pub(crate) unsafe fn run(_argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
