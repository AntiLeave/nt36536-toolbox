//! Register fuzz/scan command: `nvt scan <host|ext|raw> <start_hex> <end_hex> [arg_hex] [hold_ms]`.

use crate::io::{arg_bytes, parse_hex_num, parse_u64, Out};
use crate::spi::{xfer_silent, NVTSPI};
use crate::sys::{mono_ms, sleep_ms, sys_close, sys_exit, sys_openat};

pub(crate) unsafe fn run(argc: usize, argv: *const *const u8, out: &Out) -> ! {
    let mode = arg_bytes(*argv.add(2));
    let start = parse_hex_num(arg_bytes(*argv.add(3))).unwrap_or(0) as u32;
    let end = parse_hex_num(arg_bytes(*argv.add(4))).unwrap_or(0) as u32;
    let arg: Option<u8> = if argc >= 6 {
        parse_hex_num(arg_bytes(*argv.add(5))).map(|v| v as u8)
    } else {
        None
    };
    let hold: u64 = if argc >= 7 {
        parse_u64(arg_bytes(*argv.add(6))).unwrap_or(20)
    } else {
        20
    };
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
        if c == 0xff {
            break;
        }
        c += 1;
        sleep_ms(5);
    }
    sys_close(fd);
    sys_exit(0);
}
