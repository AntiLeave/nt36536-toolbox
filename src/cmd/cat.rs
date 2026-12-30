//! Helper command: `nvt cat <path> [uid]` (drops uid to read root/system-owned pstore files).

use crate::io::{arg_bytes, parse_u64, Out};
use crate::sys::{set_ids, sys_close, sys_exit, sys_openat, sys_read};

pub(crate) unsafe fn run(argc: usize, argv: *const *const u8, out: &Out) -> ! {
    let path = *argv.add(2);
    let mut uid: u64 = 1000;
    if argc >= 4 {
        if let Some(u) = parse_u64(arg_bytes(*argv.add(3))) {
            uid = u;
        }
    }
    set_ids(uid);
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
