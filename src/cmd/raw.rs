//! Raw proc mailbox ops: `nvt <proc> <w:hex|r:n|q:hex|s:ms>...`.

use crate::io::{arg_bytes, parse_hex, parse_u64, Out};
use crate::spi::do_xfer;
use crate::sys::{sleep_ms, sys_close, sys_exit, sys_openat};

pub(crate) unsafe fn run(argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
                        do_xfer(fd, true, &payload[..n], out);
                    } else {
                        out.str("ERR bad hex\n");
                    }
                }
                b'r' => {
                    if let Some(n) = parse_u64(&a[2..]) {
                        let n = n as usize;
                        if n <= payload.len() {
                            payload[..n].fill(0);
                            do_xfer(fd, false, &payload[..n], out);
                        } else {
                            out.str("ERR read too large\n");
                        }
                    } else {
                        out.str("ERR bad len\n");
                    }
                }
                b'q' => {
                    if let Some(n) = parse_hex(&a[2..], &mut payload) {
                        do_xfer(fd, false, &payload[..n], out);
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
