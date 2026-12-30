//! Dump commands: dump / fastdump.

use crate::io::{arg_bytes, parse_hex_num, Out};
use crate::spi::{restore_event_page, xfer_rx, xfer_silent, NVTSPI};
use crate::sys::{sys_close, sys_exit, sys_openat};

// Fast dump mode: nvt fastdump <start_hex> <size_hex> (512-byte SPI reads, one hex line per chunk)
pub(crate) unsafe fn fastdump(_argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
pub(crate) unsafe fn dump(_argc: usize, argv: *const *const u8, out: &Out) -> ! {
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
