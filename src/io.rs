//! Output helpers and command-line argument/hex parsing.

use crate::sys::sys_write;

pub(crate) struct Out;

impl Out {
    pub(crate) fn bytes(&self, s: &[u8]) {
        unsafe {
            sys_write(1, s.as_ptr(), s.len());
        }
    }

    pub(crate) fn str(&self, s: &str) {
        self.bytes(s.as_bytes());
    }

    pub(crate) fn hexbyte(&self, b: u8) {
        const H: &[u8; 16] = b"0123456789abcdef";
        let pair = [H[(b >> 4) as usize], H[(b & 15) as usize]];
        self.bytes(&pair);
    }

    pub(crate) fn hex(&self, data: &[u8]) {
        for &b in data {
            self.hexbyte(b);
        }
    }

    pub(crate) fn dec(&self, mut v: u64) {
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

    pub(crate) fn hexdump(&self, data: &[u8]) {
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

pub(crate) unsafe fn arg_bytes<'a>(p: *const u8) -> &'a [u8] {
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

pub(crate) fn parse_hex(s: &[u8], out: &mut [u8]) -> Option<usize> {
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

pub(crate) fn parse_u64(s: &[u8]) -> Option<u64> {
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

pub(crate) fn parse_hex_num(s: &[u8]) -> Option<u64> {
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
