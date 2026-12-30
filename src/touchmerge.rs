#![no_std]
#![no_main]

use core::arch::global_asm;
use core::ffi::c_void;
use core::panic::PanicInfo;

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "mov x0, sp",
    "bl rust_main",
    "mov x8, #93",
    "svc #0",
);

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {}
}

#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

const SYS_IOCTL: usize = 29;
const SYS_OPENAT: usize = 56;
const SYS_CLOSE: usize = 57;
const SYS_READ: usize = 63;
const SYS_WRITE: usize = 64;
const SYS_PPOLL: usize = 73;
const SYS_NANOSLEEP: usize = 101;
const SYS_CLOCK_GETTIME: usize = 113;

const AT_FDCWD: usize = (-100isize) as usize;
const O_RDONLY: usize = 0;
const O_WRONLY: usize = 1;
const O_NONBLOCK: usize = 0x800;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;

const BTN_TOOL_PEN: u16 = 0x140;
const BTN_TOOL_FINGER: u16 = 0x145;
const BTN_TOUCH: u16 = 0x14a;
const BTN_STYLUS: u16 = 0x14b;
const BTN_STYLUS2: u16 = 0x14c;

const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_TOUCH_MAJOR: u16 = 0x30;
const ABS_MT_WIDTH_MAJOR: u16 = 0x32;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TOOL_TYPE: u16 = 0x37;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const ABS_MT_PRESSURE: u16 = 0x3a;
const ABS_MT_DISTANCE: u16 = 0x3b;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_PRESSURE: u16 = 0x18;
const ABS_DISTANCE: u16 = 0x19;

const MT_TOOL_FINGER: i32 = 0;
const MT_TOOL_PEN: i32 = 1;

const INPUT_PROP_DIRECT: usize = 1;

const UI_DEV_CREATE: usize = 0x5501;
const UI_DEV_SETUP: usize = 0x405c5503;
const UI_ABS_SETUP: usize = 0x401c5504;
const UI_SET_EVBIT: usize = 0x40045564;
const UI_SET_KEYBIT: usize = 0x40045565;
const UI_SET_ABSBIT: usize = 0x40045567;
const UI_SET_PROPBIT: usize = 0x4004556e;

const EVIOCGRAB: usize = 0x40044590;

const POLLIN: i16 = 0x0001;

#[repr(C)]
#[derive(Copy, Clone)]
struct InputEvent {
    tv_sec: i64,
    tv_usec: i64,
    typ: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct InputAbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
struct UinputAbsSetup {
    code: u16,
    pad: u16,
    absinfo: InputAbsInfo,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

#[inline(always)]
unsafe fn syscall4(nr: usize, a0: usize, a1: usize, a2: usize, a3: usize) -> isize {
    let ret: isize;
    core::arch::asm!(
        "svc 0",
        in("x8") nr,
        in("x0") a0,
        in("x1") a1,
        in("x2") a2,
        in("x3") a3,
        lateout("x0") ret,
        options(nostack)
    );
    ret
}

#[inline(always)]
unsafe fn syscall3(nr: usize, a0: usize, a1: usize, a2: usize) -> isize {
    syscall4(nr, a0, a1, a2, 0)
}

#[inline(always)]
unsafe fn openat(path: *const u8, flags: usize) -> isize {
    syscall4(SYS_OPENAT, AT_FDCWD, path as usize, flags, 0)
}

#[inline(always)]
unsafe fn ioctl(fd: isize, req: usize, arg: usize) -> isize {
    syscall3(SYS_IOCTL, fd as usize, req, arg)
}

#[inline(always)]
unsafe fn close(fd: isize) {
    let _ = syscall3(SYS_CLOSE, fd as usize, 0, 0);
}

fn sleep_ms(ms: u64) {
    let ts = Timespec {
        tv_sec: (ms / 1000) as i64,
        tv_nsec: ((ms % 1000) * 1_000_000) as i64,
    };
    unsafe {
        let _ = syscall3(SYS_NANOSLEEP, &ts as *const Timespec as usize, 0, 0);
    }
}

unsafe fn write_str(fd: isize, s: &[u8]) {
    let _ = syscall3(SYS_WRITE, fd as usize, s.as_ptr() as usize, s.len());
}

// ---- libc shims ----
#[no_mangle]
pub unsafe extern "C" fn memset(dst: *mut c_void, c: i32, n: usize) -> *mut c_void {
    let p = dst as *mut u8;
    let mut i = 0;
    while i < n {
        *p.add(i) = c as u8;
        i += 1;
    }
    dst
}

#[no_mangle]
pub unsafe extern "C" fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    let d = dst as *mut u8;
    let s = src as *const u8;
    let mut i = 0;
    while i < n {
        *d.add(i) = *s.add(i);
        i += 1;
    }
    dst
}

#[no_mangle]
pub unsafe extern "C" fn memmove(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    let d = dst as *mut u8;
    let s = src as *const u8;
    if (d as usize) <= (s as usize) {
        let mut i = 0;
        while i < n {
            *d.add(i) = *s.add(i);
            i += 1;
        }
    } else {
        let mut i = n;
        while i > 0 {
            i -= 1;
            *d.add(i) = *s.add(i);
        }
    }
    dst
}

#[no_mangle]
pub unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32 {
    let pa = a as *const u8;
    let pb = b as *const u8;
    let mut i = 0;
    while i < n {
        let x = *pa.add(i);
        let y = *pb.add(i);
        if x != y {
            return x as i32 - y as i32;
        }
        i += 1;
    }
    0
}

// ---- uinput + relay ----

const MAX_EVENTS: usize = 512;
const FINGER_SLOTS: usize = 10;
const PEN_SLOT: i32 = 10;

// When the stylus enters hover range, the firmware briefly releases and
// re-acquires a touching finger on the next scan frame. Hold that UP for up
// to one/two scan frames around the pen-enter transition and suppress the
// matching re-DOWN so an ongoing long-press is not broken.
const FINGER_UP_DEBOUNCE_MS: i64 = 13;
const PEN_ENTER_GRACE_MS: i64 = 25;

// Raw evdev timestamps are in microseconds since boot.
fn event_ms(ev: &InputEvent) -> i64 {
    ev.tv_sec * 1000 + ev.tv_usec / 1000
}

fn monotonic_ms() -> i64 {
    let mut ts = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        let _ = syscall3(
            SYS_CLOCK_GETTIME,
            1, // CLOCK_MONOTONIC
            &mut ts as *mut Timespec as usize,
            0,
        );
    }
    ts.tv_sec * 1000 + ts.tv_nsec / 1_000_000
}

struct Relay {
    uinput: isize,
    ev4: isize,
    ev6: isize,
    buf: [InputEvent; MAX_EVENTS],
    blen: usize,
    out_slot: i32,

    // Debounce a one-frame finger UP that the firmware emits when the pen
    // enters hover range. The finger is re-acquired on the next scan frame;
    // suppressing the UP/DOWN pair keeps an in-progress long-press alive.
    f_active: [bool; FINGER_SLOTS],
    f_pending_up: [bool; FINGER_SLOTS],
    f_pending_deadline_ms: [i64; FINGER_SLOTS],
    pen_enter_ms: i64,
    cur_fslot: i32,
    f_mask: u16,

    out_btn_touch: bool,
    out_btn_finger: bool,

    // pen raw state
    pen_x: i32,
    pen_y: i32,
    pen_pressure: i32,
    pen_distance: i32,
    pen_touch: bool,
    pen_digi: bool,
    pen_btn1: bool,
    pen_btn2: bool,

    // pen emitted state
    pen_was_active: bool,
    pen_out_touch: bool,
    pen_out_x: i32,
    pen_out_y: i32,
    pen_out_pressure: i32,
    pen_out_distance: i32,
    pen_out_btn1: bool,
    pen_out_btn2: bool,
    pen_tid: i32,
}

impl Relay {
    fn new(uinput: isize, ev4: isize, ev6: isize) -> Self {
        Relay {
            uinput,
            ev4,
            ev6,
            buf: [InputEvent {
                tv_sec: 0,
                tv_usec: 0,
                typ: 0,
                code: 0,
                value: 0,
            }; MAX_EVENTS],
            blen: 0,
            out_slot: -1,
            f_active: [false; FINGER_SLOTS],
            f_pending_up: [false; FINGER_SLOTS],
            f_pending_deadline_ms: [0; FINGER_SLOTS],
            pen_enter_ms: 0,
            cur_fslot: 0,
            f_mask: 0,
            out_btn_touch: false,
            out_btn_finger: false,
            pen_x: 0,
            pen_y: 0,
            pen_pressure: 0,
            pen_distance: 0,
            pen_touch: false,
            pen_digi: false,
            pen_btn1: false,
            pen_btn2: false,
            pen_was_active: false,
            pen_out_touch: false,
            pen_out_x: 0,
            pen_out_y: 0,
            pen_out_pressure: 0,
            pen_out_distance: 0,
            pen_out_btn1: false,
            pen_out_btn2: false,
            pen_tid: 1000,
        }
    }

    #[inline(always)]
    fn push(&mut self, typ: u16, code: u16, value: i32) {
        if self.blen < MAX_EVENTS {
            self.buf[self.blen] = InputEvent {
                tv_sec: 0,
                tv_usec: 0,
                typ,
                code,
                value,
            };
            self.blen += 1;
        }
    }

    #[inline(always)]
    fn select_slot(&mut self, slot: i32) {
        if self.out_slot != slot {
            self.push(EV_ABS, ABS_MT_SLOT, slot);
            self.out_slot = slot;
        }
    }

    fn flush(&mut self) {
        if self.blen == 0 {
            return;
        }
        let bytes = unsafe {
            core::slice::from_raw_parts(
                self.buf.as_ptr() as *const u8,
                self.blen * core::mem::size_of::<InputEvent>(),
            )
        };
        let mut off = 0usize;
        while off < bytes.len() {
            let n = unsafe {
                syscall3(
                    SYS_WRITE,
                    self.uinput as usize,
                    bytes[off..].as_ptr() as usize,
                    bytes.len() - off,
                )
            };
            if n == -4 {
                continue; // EINTR
            }
            if n <= 0 {
                break;
            }
            off += n as usize;
        }
        self.blen = 0;
    }

    fn push_syn(&mut self) {
        if self.blen == 0 {
            return; // nothing changed in this frame; avoid empty SYN frames
        }
        self.push(EV_SYN, SYN_REPORT, 0);
        self.flush();
    }

    fn sync_buttons(&mut self) {
        let any_finger = self.f_mask != 0;
        let want_touch = any_finger || self.pen_touch || (self.pen_was_active && self.pen_out_touch);
        if want_touch != self.out_btn_touch {
            self.push(EV_KEY, BTN_TOUCH, if want_touch { 1 } else { 0 });
            self.out_btn_touch = want_touch;
        }
        if any_finger != self.out_btn_finger {
            self.push(EV_KEY, BTN_TOOL_FINGER, if any_finger { 1 } else { 0 });
            self.out_btn_finger = any_finger;
        }
    }

    fn expire_pending_ups(&mut self, now_ms: i64) {
        for s in 0..FINGER_SLOTS {
            if self.f_pending_up[s] && now_ms >= self.f_pending_deadline_ms[s] {
                self.f_pending_up[s] = false;
                self.f_active[s] = false;
                self.f_mask &= !(1u16 << s);
                self.select_slot(s as i32);
                self.push(EV_ABS, ABS_MT_TRACKING_ID, -1);
            }
        }
    }

    fn next_pending_deadline_ms(&self) -> Option<i64> {
        let mut best: Option<i64> = None;
        for s in 0..FINGER_SLOTS {
            if self.f_pending_up[s] {
                let dl = self.f_pending_deadline_ms[s];
                if best.map_or(true, |b| dl < b) {
                    best = Some(dl);
                }
            }
        }
        best
    }

    fn handle_event4(&mut self, ev: InputEvent) {
        if ev.typ == EV_SYN && ev.code == SYN_REPORT {
            let now = event_ms(&ev);
            self.expire_pending_ups(now);
            self.sync_buttons();
            self.push_syn();
            return;
        }
        if ev.typ == EV_SYN {
            return;
        }
        if ev.typ == EV_KEY {
            // Original BTN_TOUCH / BTN_TOOL_FINGER are recomputed globally.
            return;
        }
        if ev.typ != EV_ABS {
            return;
        }
        match ev.code {
            ABS_MT_SLOT => {
                self.cur_fslot = ev.value;
            }
            ABS_MT_TRACKING_ID => {
                let slot = self.cur_fslot;
                if slot < 0 || slot >= FINGER_SLOTS as i32 {
                    return;
                }
                let idx = slot as usize;
                if ev.value >= 0 {
                    if self.f_pending_up[idx] {
                        // Same finger re-acquired while its UP was debounced:
                        // keep the original pointer and tracking id alive.
                        self.f_pending_up[idx] = false;
                        return;
                    }
                    self.select_slot(slot);
                    self.push(EV_ABS, ABS_MT_TRACKING_ID, ev.value);
                    if !self.f_active[idx] {
                        self.f_active[idx] = true;
                        self.f_mask |= 1u16 << slot;
                        self.push(EV_ABS, ABS_MT_TOOL_TYPE, MT_TOOL_FINGER);
                        self.push(EV_ABS, ABS_MT_DISTANCE, 0);
                    }
                } else {
                    let now = event_ms(&ev);
                    let near_pen_enter = self.pen_was_active
                        && now >= self.pen_enter_ms
                        && now - self.pen_enter_ms <= PEN_ENTER_GRACE_MS;
                    if self.f_active[idx] && near_pen_enter {
                        if !self.f_pending_up[idx] {
                            self.f_pending_up[idx] = true;
                            self.f_pending_deadline_ms[idx] =
                                now + FINGER_UP_DEBOUNCE_MS;
                        }
                    } else {
                        self.f_pending_up[idx] = false;
                        self.select_slot(slot);
                        self.push(EV_ABS, ABS_MT_TRACKING_ID, -1);
                        self.f_active[idx] = false;
                        self.f_mask &= !(1u16 << slot);
                    }
                }
            }
            ABS_MT_POSITION_X | ABS_MT_POSITION_Y | ABS_MT_TOUCH_MAJOR | ABS_MT_WIDTH_MAJOR => {
                let slot = self.cur_fslot;
                if slot < 0 || slot >= FINGER_SLOTS as i32 || !self.f_active[slot as usize] {
                    return;
                }
                self.select_slot(slot);
                self.push(EV_ABS, ev.code, ev.value);
            }
            ABS_MT_PRESSURE => {
                let slot = self.cur_fslot;
                if slot < 0 || slot >= FINGER_SLOTS as i32 || !self.f_active[slot as usize] {
                    return;
                }
                let v = if ev.value <= 0 { 1 } else { ev.value };
                self.select_slot(slot);
                self.push(EV_ABS, ABS_MT_PRESSURE, v);
            }
            _ => {}
        }
    }

    fn handle_event6(&mut self, ev: InputEvent) {
        match ev.typ {
            EV_SYN if ev.code == SYN_REPORT => {
                self.finish_pen(event_ms(&ev));
                self.push_syn();
            }
            EV_SYN => {}
            EV_KEY => match ev.code {
                BTN_TOUCH => self.pen_touch = ev.value != 0,
                BTN_TOOL_PEN => self.pen_digi = ev.value != 0,
                BTN_STYLUS => self.pen_btn1 = ev.value != 0,
                BTN_STYLUS2 => self.pen_btn2 = ev.value != 0,
                _ => {}
            },
            EV_ABS => match ev.code {
                ABS_X => self.pen_x = ev.value,
                ABS_Y => self.pen_y = ev.value,
                ABS_PRESSURE => self.pen_pressure = ev.value,
                ABS_DISTANCE => self.pen_distance = ev.value,
                _ => {}
            },
            _ => {}
        }
    }

    fn finish_pen(&mut self, now_ms: i64) {
        let active = self.pen_digi || self.pen_touch || self.pen_distance > 0 || self.pen_pressure > 0;
        let touching = active && (self.pen_touch || self.pen_pressure > 0);
        let out_pressure = if touching {
            if self.pen_pressure > 0 { self.pen_pressure } else { 1 }
        } else {
            0
        };
        let out_distance = if touching {
            0
        } else if active {
            if self.pen_distance > 0 { self.pen_distance } else { 1 }
        } else {
            0
        };

        if active && !self.pen_was_active {
            self.pen_enter_ms = now_ms;
            self.pen_tid = self.pen_tid.wrapping_add(1);
            if self.pen_tid >= 60000 {
                self.pen_tid = 1000;
            }
            self.select_slot(PEN_SLOT);
            self.push(EV_ABS, ABS_MT_TRACKING_ID, self.pen_tid);
            self.push(EV_ABS, ABS_MT_TOOL_TYPE, MT_TOOL_PEN);
            self.push(EV_ABS, ABS_MT_POSITION_X, self.pen_x);
            self.push(EV_ABS, ABS_MT_POSITION_Y, self.pen_y);
            self.push(EV_ABS, ABS_MT_PRESSURE, out_pressure);
            self.push(EV_ABS, ABS_MT_DISTANCE, out_distance);
            self.push(EV_ABS, ABS_MT_TOUCH_MAJOR, 1);
            self.pen_out_x = self.pen_x;
            self.pen_out_y = self.pen_y;
            self.pen_out_pressure = out_pressure;
            self.pen_out_distance = out_distance;
            self.pen_out_touch = touching;
        } else if active {
            self.select_slot(PEN_SLOT);
            if self.pen_x != self.pen_out_x {
                self.push(EV_ABS, ABS_MT_POSITION_X, self.pen_x);
                self.pen_out_x = self.pen_x;
            }
            if self.pen_y != self.pen_out_y {
                self.push(EV_ABS, ABS_MT_POSITION_Y, self.pen_y);
                self.pen_out_y = self.pen_y;
            }
            if out_pressure != self.pen_out_pressure {
                self.push(EV_ABS, ABS_MT_PRESSURE, out_pressure);
                self.pen_out_pressure = out_pressure;
            }
            if out_distance != self.pen_out_distance {
                self.push(EV_ABS, ABS_MT_DISTANCE, out_distance);
                self.pen_out_distance = out_distance;
            }
            self.pen_out_touch = touching;
        } else if self.pen_was_active {
            self.select_slot(PEN_SLOT);
            self.push(EV_ABS, ABS_MT_TRACKING_ID, -1);
            self.pen_out_touch = false;
        }
        self.pen_was_active = active;

        if self.pen_btn1 != self.pen_out_btn1 {
            self.push(EV_KEY, BTN_STYLUS, if self.pen_btn1 { 1 } else { 0 });
            self.pen_out_btn1 = self.pen_btn1;
        }
        if self.pen_btn2 != self.pen_out_btn2 {
            self.push(EV_KEY, BTN_STYLUS2, if self.pen_btn2 { 1 } else { 0 });
            self.pen_out_btn2 = self.pen_btn2;
        }
        self.sync_buttons();
    }

    fn run(&mut self) -> ! {
        let mut pfds = [
            PollFd {
                fd: self.ev4 as i32,
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: self.ev6 as i32,
                events: POLLIN,
                revents: 0,
            },
        ];
        let mut raw = [InputEvent {
            tv_sec: 0,
            tv_usec: 0,
            typ: 0,
            code: 0,
            value: 0,
        }; 64];
        loop {
            pfds[0].revents = 0;
            pfds[1].revents = 0;
            let mut timeout = Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            let timeout_ptr = if let Some(dl) = self.next_pending_deadline_ms() {
                let wait_ms = dl - monotonic_ms();
                let wait_ms = if wait_ms < 1 { 1 } else { wait_ms };
                timeout.tv_sec = wait_ms / 1000;
                timeout.tv_nsec = (wait_ms % 1000) * 1_000_000;
                &timeout as *const Timespec as usize
            } else {
                0 // no pending debounce; wait forever
            };
            let pr = unsafe {
                syscall4(
                    SYS_PPOLL,
                    pfds.as_mut_ptr() as usize,
                    2,
                    timeout_ptr,
                    0, // sigmask=NULL
                )
            };
            if pr == 0 {
                // Timeout: flush any debounced finger UP even if event4 is
                // silent after the finger lifted.
                self.expire_pending_ups(monotonic_ms());
                self.sync_buttons();
                self.push_syn();
                continue;
            }
            if pr < 0 {
                continue;
            }
            // Drain event6 (stylus) before event4 (touch), because the pen
            // hover-enter transition happens just before the firmware emits
            // its one-frame finger release that we debounce.
            for k in 0..2 {
                let i = 1 - k;
                if pfds[i].revents & POLLIN == 0 {
                    continue;
                }
                let fd = pfds[i].fd as isize;
                loop {
                    let n = unsafe {
                        syscall3(
                            SYS_READ,
                            fd as usize,
                            raw.as_mut_ptr() as usize,
                            raw.len() * core::mem::size_of::<InputEvent>(),
                        )
                    };
                    if n == -4 {
                        continue; // EINTR
                    }
                    if n <= 0 {
                        break;
                    }
                    let cnt = n as usize / core::mem::size_of::<InputEvent>();
                    for j in 0..cnt {
                        let ev = raw[j];
                        if i == 0 {
                            self.handle_event4(ev);
                        } else {
                            self.handle_event6(ev);
                        }
                    }
                    if (n as usize) < raw.len() * core::mem::size_of::<InputEvent>() {
                        break;
                    }
                }
            }
        }
    }
}

unsafe fn setup_abs(uinput: isize, code: u16, minimum: i32, maximum: i32) -> bool {
    if ioctl(uinput, UI_SET_ABSBIT, code as usize) < 0 {
        return false;
    }
    let setup = UinputAbsSetup {
        code,
        pad: 0,
        absinfo: InputAbsInfo {
            value: 0,
            minimum,
            maximum,
            fuzz: 0,
            flat: 0,
            resolution: 0,
        },
    };
    ioctl(uinput, UI_ABS_SETUP, &setup as *const UinputAbsSetup as usize) >= 0
}

unsafe fn create_uinput() -> isize {
    let path = b"/dev/uinput\0";
    let fd = openat(path.as_ptr(), O_WRONLY);
    if fd < 0 {
        write_str(2, b"open uinput failed\n");
        return -1;
    }
    let ok = |r: isize| r >= 0;
    let mut good = true;
    good &= ok(ioctl(fd, UI_SET_EVBIT, EV_SYN as usize));
    good &= ok(ioctl(fd, UI_SET_EVBIT, EV_KEY as usize));
    good &= ok(ioctl(fd, UI_SET_EVBIT, EV_ABS as usize));
    for key in [BTN_TOUCH, BTN_TOOL_FINGER, BTN_STYLUS, BTN_STYLUS2] {
        good &= ok(ioctl(fd, UI_SET_KEYBIT, key as usize));
    }
    good &= setup_abs(fd, ABS_MT_SLOT, 0, PEN_SLOT);
    good &= setup_abs(fd, ABS_MT_TOUCH_MAJOR, 0, 255);
    good &= setup_abs(fd, ABS_MT_WIDTH_MAJOR, 0, 255);
    good &= setup_abs(fd, ABS_MT_POSITION_X, 0, 23999);
    good &= setup_abs(fd, ABS_MT_POSITION_Y, 0, 33919);
    good &= setup_abs(fd, ABS_MT_TOOL_TYPE, 0, MT_TOOL_PEN);
    good &= setup_abs(fd, ABS_MT_TRACKING_ID, 0, 65535);
    good &= setup_abs(fd, ABS_MT_PRESSURE, 0, 16383);
    good &= setup_abs(fd, ABS_MT_DISTANCE, 0, 1);
    good &= ok(ioctl(fd, UI_SET_PROPBIT, INPUT_PROP_DIRECT));
    if !good {
        write_str(2, b"uinput bits failed\n");
        close(fd);
        return -1;
    }
    let mut setup = UinputSetup {
        id: InputId {
            bustype: 0x1c, // BUS_SPI
            vendor: 0,
            product: 0,
            version: 0,
        },
        name: [0u8; 80],
        ff_effects_max: 0,
    };
    let name = b"touchpanel_mt";
    for (i, b) in name.iter().enumerate() {
        setup.name[i] = *b;
    }
    if ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup as usize) < 0 {
        write_str(2, b"uinput setup failed\n");
        close(fd);
        return -1;
    }
    if ioctl(fd, UI_DEV_CREATE, 0) < 0 {
        write_str(2, b"uinput create failed\n");
        close(fd);
        return -1;
    }
    sleep_ms(150);
    fd
}

unsafe fn exit_now(code: usize) -> ! {
    let _ = syscall3(93, code, 0, 0);
    loop {}
}

#[no_mangle]
pub unsafe extern "C" fn rust_main(_sp: *const usize) -> ! {
    let uinput = create_uinput();
    if uinput < 0 {
        exit_now(1);
    }
    let ev4 = openat(b"/dev/input/event4\0".as_ptr(), O_RDONLY | O_NONBLOCK);
    let ev6 = openat(b"/dev/input/event6\0".as_ptr(), O_RDONLY | O_NONBLOCK);
    if ev4 < 0 || ev6 < 0 {
        write_str(2, b"touchmerge: open input devices failed\n");
        exit_now(1);
    }
    // Grab original devices so InputReader only sees our merged uinput device.
    if ioctl(ev4, EVIOCGRAB, 1) < 0 {
        write_str(2, b"touchmerge: grab event4 failed\n");
        exit_now(1);
    }
    if ioctl(ev6, EVIOCGRAB, 1) < 0 {
        write_str(2, b"touchmerge: grab event6 failed\n");
        exit_now(1);
    }
    write_str(2, b"touchmerge: ready\n");
    let mut relay = Relay::new(uinput, ev4, ev6);
    relay.run()
}
