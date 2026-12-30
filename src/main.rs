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
//!
//! Subcommands live in `cmd/`; syscall wrappers and libc shims in `sys.rs`,
//! formatting/parsing in `io.rs`, and `/proc/NVTSPI` transfers in `spi.rs`.

#![no_std]
#![no_main]

mod cmd;
mod io;
mod spi;
mod sys;

use core::arch::global_asm;
use core::panic::PanicInfo;
use io::{arg_bytes, Out};

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "mov x0, sp",
    "bl rust_entry",
    "mov x8, #93",
    "svc #0",
);

/// # Safety
///
/// `sp` must point to the valid initial Linux arm64 stack (`argc` followed by
/// `argc + 1` argv pointers, each pointing to a NUL-terminated argument).
#[no_mangle]
pub unsafe extern "C" fn rust_entry(sp: *const usize) -> ! {
    let out = Out;
    let argc = *sp;
    let argv = sp.add(1) as *const *const u8;
    let name: &[u8] = if argc >= 2 { arg_bytes(*argv.add(1)) } else { b"" };

    match name {
        b"poke" if argc >= 6 => cmd::poke::run(argc, argv, &out),
        b"mon" if argc >= 5 => cmd::monitor::mon(argc, argv, &out),
        b"bufmon" if argc >= 6 => cmd::monitor::bufmon(argc, argv, &out),
        b"chgmon" if argc >= 7 => cmd::monitor::chgmon(argc, argv, &out),
        b"evmon" if argc >= 3 => cmd::monitor::evmon(argc, argv, &out),
        b"cat" if argc >= 3 => cmd::cat::run(argc, argv, &out),
        b"fastdump" if argc >= 4 => cmd::dump::fastdump(argc, argv, &out),
        b"dump" if argc >= 4 => cmd::dump::dump(argc, argv, &out),
        b"scan" if argc >= 5 => cmd::scan::run(argc, argv, &out),
        _ => cmd::raw::run(argc, argv, &out),
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    unsafe {
        sys::sys_write(2, b"panic\n".as_ptr(), 6);
    }
    sys::sys_exit(101);
}
