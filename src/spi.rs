//! `/proc/NVTSPI` mailbox transfers and event-buffer page restoration.

use core::ffi::CStr;

use crate::io::Out;
use crate::sys::sys_read;

pub(crate) const NVTSPI: &CStr = c"/proc/NVTSPI";

pub(crate) unsafe fn do_xfer(fd: isize, write: bool, payload: &[u8], out: &Out) {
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

pub(crate) unsafe fn xfer_silent(
    fd: isize,
    write: bool,
    payload: &[u8],
    rx_out: *mut [u8; 8],
) -> isize {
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
pub(crate) unsafe fn restore_event_page(fd: isize) {
    let _ = xfer_silent(fd, true, &[0xffu8, 0x26, 0x12], core::ptr::null_mut());
}

pub(crate) unsafe fn xfer_rx(fd: isize, write: bool, payload: &[u8], rx: &mut [u8]) -> isize {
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
