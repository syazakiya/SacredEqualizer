//! Sacred Master 4: stereo VST2 effect for Equalizer APO's x64 host.
#![allow(non_snake_case)] // DLL and exported entry point have fixed names.

#[path = "../../src/limiter.rs"]
mod limiter;

use limiter::Limiter;
use std::alloc::{Layout, alloc};
use std::ffi::{CStr, c_void};
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

type Dispatch = unsafe extern "C" fn(*mut Effect, i32, i32, isize, *mut c_void, f32) -> isize;
type Process = unsafe extern "C" fn(*mut Effect, *mut *mut f32, *mut *mut f32, i32);

#[repr(C)]
pub struct Effect {
    magic: i32,
    dispatch: Dispatch,
    process: Process,
    set: unsafe extern "C" fn(*mut Effect, i32, f32),
    get: unsafe extern "C" fn(*mut Effect, i32) -> f32,
    programs: i32,
    parameters: i32,
    inputs: i32,
    outputs: i32,
    flags: i32,
    reserved: [isize; 2],
    latency: i32,
    realtime: i32,
    offline: i32,
    ratio: f32,
    object: *mut c_void,
    user: *mut c_void,
    id: i32,
    version: i32,
    replace: Process,
    doubles: *mut c_void,
    padding: [u8; 56],
}

const _: () = assert!(size_of::<Effect>() == 192 && std::mem::offset_of!(Effect, replace) == 120);

// The host owns the returned instance from VSTPluginMain until effClose.
// The first field is the VST header; only Drive is shared across callbacks.
#[repr(C)]
struct Master {
    effect: Effect,
    drive: AtomicU32,
}

unsafe extern "C" fn set(effect: *mut Effect, index: i32, value: f32) {
    if index == 0 {
        let drive = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        unsafe {
            (*effect.cast::<Master>())
                .drive
                .store(drive.to_bits(), Ordering::Relaxed)
        };
    }
}

unsafe extern "C" fn get(effect: *mut Effect, index: i32) -> f32 {
    if index != 0 {
        return 0.0;
    }
    f32::from_bits(unsafe { (*effect.cast::<Master>()).drive.load(Ordering::Relaxed) })
}

unsafe extern "C" fn dispatch(
    effect: *mut Effect,
    opcode: i32,
    index: i32,
    _: isize,
    data: *mut c_void,
    _: f32,
) -> isize {
    let text = |name: &CStr| {
        if data.is_null() {
            return 0;
        }
        // VST supplies an 8-byte parameter buffer or a longer name buffer.
        let bytes = name.to_bytes_with_nul();
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len()) };
        1
    };
    match opcode {
        0 | 10 | 12 | 35 => 1, // open, sample rate, mains, effect category
        1 => {
            // effClose is the host's final call for this instance.
            unsafe { drop(Box::from_raw(effect.cast::<Master>())) };
            1
        }
        5 => text(c"Master"),
        6 => text(c"dB"),
        8 if index == 0 => text(c"Drive"),
        26 => isize::from(index == 0),
        45 | 48 => text(c"Sacred Master"),
        47 => text(c"Sacred Equalizer"),
        49 => 4000,
        58 => 2400,
        _ => 0,
    }
}

unsafe extern "C" fn process(
    effect: *mut Effect,
    input: *mut *mut f32,
    output: *mut *mut f32,
    count: i32,
) {
    if input.is_null() || output.is_null() || count <= 0 {
        return;
    }
    // Each pointer array has two planar buffers. A host may process in place,
    // so read both samples before writing either, without aliasing Rust slices.
    let (l, r, a, b) = unsafe { (*input, *input.add(1), *output, *output.add(1)) };
    if l.is_null() || r.is_null() || a.is_null() || b.is_null() {
        return;
    }
    let limiter = Limiter::new(unsafe { get(effect, 0) } as f64);
    for i in 0..count as usize {
        unsafe {
            let frame = limiter.process([*l.add(i) as f64, *r.add(i) as f64]);
            *a.add(i) = frame[0] as f32;
            *b.add(i) = frame[1] as f32;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn VSTPluginMain(_host: Option<Dispatch>) -> *mut Effect {
    // Return null on allocation failure, as required by the host ABI.
    let master = unsafe { alloc(Layout::new::<Master>()).cast::<Master>() };
    if master.is_null() {
        return ptr::null_mut();
    }
    let effect = Effect {
        magic: 0x56737450,
        dispatch,
        process,
        set,
        get,
        programs: 1,
        parameters: 1,
        inputs: 2,
        outputs: 2,
        flags: 16,
        reserved: [0; 2],
        latency: 0,
        realtime: 0,
        offline: 0,
        ratio: 1.0,
        object: master.cast(),
        user: ptr::null_mut(),
        id: 0x53634D34,
        version: 4000,
        replace: process,
        doubles: ptr::null_mut(),
        padding: [0; 56],
    };
    unsafe {
        master.write(Master {
            effect,
            drive: AtomicU32::new(0),
        })
    };
    master.cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vst_host_round_trip() {
        let p = VSTPluginMain(None);
        assert!(!p.is_null());
        unsafe {
            assert_eq!((*p).magic, 0x56737450);
            assert_eq!((*p).id, 0x53634D34);
            let dispatch = (*p).dispatch;
            assert_eq!(dispatch(p, 0, 0, 0, ptr::null_mut(), 0.0), 1);
            assert_eq!(dispatch(p, 49, 0, 0, ptr::null_mut(), 0.0), 4000);
            let mut name = [0u8; 8];
            dispatch(p, 8, 0, 0, name.as_mut_ptr().cast(), 0.0);
            assert_eq!(&name[..6], b"Drive\0");
            for (value, expected) in [(f32::NAN, 0.0), (-1.0, 0.0), (2.0, 1.0)] {
                ((*p).set)(p, 0, value);
                assert_eq!(((*p).get)(p, 0), expected);
            }
            let mut left = [0.00001, f32::NAN, 1.0, 0.0, 0.00001];
            let mut right = left.map(|x| x * -0.25);
            let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
            let buffers = channels.as_mut_ptr();
            ((*p).replace)(p, buffers, buffers, left.len() as i32);
            assert_eq!(left[1], 0.0);
            assert!(left[2] > 0.54 && left[2] <= 0.63);
            assert_eq!(left[0], left[4]);
            assert!((left[0] - 0.0025118864).abs() < 1e-9);
            assert_eq!(left, right.map(|x| -4.0 * x));
            assert_eq!(dispatch(p, 1, 0, 0, ptr::null_mut(), 0.0), 1);
        }
    }
}
