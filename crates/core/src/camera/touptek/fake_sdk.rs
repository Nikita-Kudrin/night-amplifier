//! `toupcam.h` answered by a 640x480 RAW16 camera that does what it is told and logs what
//! that was. As the header says, `get_Size` is the unbinned size and a frame the final one.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::*;
use crate::camera::call_log::record;

pub(in crate::camera::touptek) const WIDTH: c_int = 640;
pub(in crate::camera::touptek) const HEIGHT: c_int = 480;

thread_local! {
    static OPTIONS: RefCell<HashMap<c_uint, c_int>> = RefCell::default();
    static UNSUPPORTED: Cell<Option<c_uint>> = const { Cell::new(None) };
}

const E_NOTIMPL: c_int = 0x8000_4001_u32 as c_int;

/// From now on the camera answers `E_NOTIMPL` to setting this option.
pub(in crate::camera::touptek) fn lacks_option(option: c_uint) {
    UNSUPPORTED.set(Some(option));
}

fn option(option: c_uint) -> c_int {
    OPTIONS.with_borrow(|options| options.get(&option).copied().unwrap_or(0))
}

/// Setters that log themselves with their value and answer `S_OK`.
macro_rules! setters {
    ($($name:ident($($arg:ident: $ty:ty),*);)*) => {$(
        unsafe extern "C" fn $name(_h: HToupcam, $($arg: $ty),*) -> c_int {
            let args: Vec<String> = vec![$($arg.to_string()),*];
            record(format!("{}({})", stringify!($name).trim_start_matches("Toupcam_"), args.join(", ")));
            0
        }
    )*};
}

/// Getters no test here needs an answer from.
macro_rules! unanswered {
    ($($name:ident($($ty:ty),*);)*) => {$(
        unsafe extern "C" fn $name(_h: HToupcam, $(_: $ty),*) -> c_int {
            unimplemented!(stringify!($name))
        }
    )*};
}

setters! {
    Toupcam_Stop();
    Toupcam_put_ExpoTime(us: c_uint);
    Toupcam_put_ExpoAGain(gain: c_ushort);
    Toupcam_put_AutoExpoEnable(mode: c_int);
    Toupcam_put_Size(width: c_int, height: c_int);
    Toupcam_put_eSize(index: c_uint);
    Toupcam_put_Roi(x: c_uint, y: c_uint, width: c_uint, height: c_uint);
    Toupcam_put_Temperature(tenths: c_short);
    Toupcam_put_Speed(speed: c_ushort);
}

unanswered! {
    Toupcam_get_ExpoTime(*mut c_uint);
    Toupcam_get_ExpoAGain(*mut c_ushort);
    Toupcam_get_ExpoAGainRange(*mut c_ushort, *mut c_ushort, *mut c_ushort);
    Toupcam_get_ExpTimeRange(*mut c_uint, *mut c_uint, *mut c_uint);
    Toupcam_get_Temperature(*mut c_short);
    Toupcam_get_RawFormat(*mut c_uint, *mut c_uint);
    Toupcam_get_MonoMode();
    Toupcam_get_MaxBitDepth();
    Toupcam_get_SerialNumber(*mut c_char);
    Toupcam_get_PixelSize(c_uint, *mut f32, *mut f32);
    Toupcam_get_MaxSpeed();
    Toupcam_get_ResolutionNumber();
    Toupcam_get_Resolution(c_uint, *mut c_int, *mut c_int);
    Toupcam_PullImageV3(*mut c_void, c_int, c_int, c_int, *mut ToupcamFrameInfoV3);
}

unsafe extern "C" fn Toupcam_EnumV2(_devices: *mut ToupcamDeviceV2) -> c_uint {
    0
}

unsafe extern "C" fn Toupcam_Open(_id: *const TChar) -> HToupcam {
    OPTIONS.take();
    std::ptr::NonNull::dangling().as_ptr()
}

unsafe extern "C" fn Toupcam_Close(_h: HToupcam) {
    record("Close");
}

unsafe extern "C" fn Toupcam_StartPullModeWithCallback(
    _h: HToupcam,
    _event: PTOUPCAM_EVENT_CALLBACK,
    _context: *mut c_void,
) -> c_int {
    record("Start");
    0
}

unsafe extern "C" fn Toupcam_put_Option(_h: HToupcam, id: c_uint, value: c_int) -> c_int {
    record(format!("put_Option({id:#04x}, {value})"));
    if UNSUPPORTED.get() == Some(id) {
        return E_NOTIMPL;
    }
    OPTIONS.with_borrow_mut(|options| options.insert(id, value));
    0
}

unsafe extern "C" fn Toupcam_get_Option(_h: HToupcam, id: c_uint, value: *mut c_int) -> c_int {
    *value = option(id);
    0
}

unsafe extern "C" fn Toupcam_get_Size(_h: HToupcam, width: *mut c_int, height: *mut c_int) -> c_int {
    (*width, *height) = (WIDTH, HEIGHT);
    0
}

unsafe extern "C" fn Toupcam_WaitImageV3(
    _h: HToupcam,
    _wait_ms: c_uint,
    _image: *mut c_void,
    _still: c_int,
    _bits: c_int,
    _row_pitch: c_int,
    info: *mut ToupcamFrameInfoV3,
) -> c_int {
    let bin = option(TOUPCAM_OPTION_BINNING).max(1);
    ((*info).width, (*info).height) = ((WIDTH / bin) as c_uint, (HEIGHT / bin) as c_uint);
    0
}

pub(in crate::camera::touptek) static API: TouptekSdkApi = TouptekSdkApi {
    Toupcam_EnumV2,
    Toupcam_Open,
    Toupcam_Close,
    Toupcam_StartPullModeWithCallback,
    Toupcam_Stop,
    Toupcam_PullImageV3,
    Toupcam_WaitImageV3,
    Toupcam_put_ExpoTime,
    Toupcam_get_ExpoTime,
    Toupcam_put_ExpoAGain,
    Toupcam_get_ExpoAGain,
    Toupcam_get_ExpoAGainRange,
    Toupcam_get_ExpTimeRange,
    Toupcam_put_AutoExpoEnable,
    Toupcam_put_Size,
    Toupcam_get_Size,
    Toupcam_put_eSize,
    Toupcam_put_Roi,
    Toupcam_put_Option,
    Toupcam_get_Option,
    Toupcam_get_Temperature,
    Toupcam_put_Temperature,
    Toupcam_get_RawFormat,
    Toupcam_get_MonoMode,
    Toupcam_get_MaxBitDepth,
    Toupcam_get_SerialNumber,
    Toupcam_get_PixelSize,
    Toupcam_get_MaxSpeed,
    Toupcam_put_Speed,
    Toupcam_get_ResolutionNumber,
    Toupcam_get_Resolution,
};
