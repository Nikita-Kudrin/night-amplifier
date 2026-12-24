//! `ASICamera2.h` answered by an ASI2600 (6248x4176, bins 1 and 2) that keeps the header's
//! rules, does what it is told and logs what that was.

use std::cell::Cell;

use super::*;
use crate::camera::call_log::record;

pub(in crate::camera::zwo) const CAMERA_ID: c_int = 3;
const OK: ASI_ERROR_CODE = ASI_ERROR_CODE_ASI_SUCCESS;

thread_local! {
    static INIT_FAILS: Cell<bool> = const { Cell::new(false) };
    static ROI: Cell<(c_int, c_int, c_int, ASI_IMG_TYPE)> = const { Cell::new((6248, 4176, 1, ASI_IMG_TYPE_ASI_IMG_RAW8)) };
}

/// From now on `ASIInitCamera` fails, as it does on a bus in trouble.
pub(in crate::camera::zwo) fn fail_init() {
    INIT_FAILS.set(true);
}

/// Getters and setters no test here needs an answer from.
macro_rules! unanswered {
    ($($name:ident($($ty:ty),*);)*) => {$(
        unsafe extern "C" fn $name(_id: c_int, $(_: $ty),*) -> ASI_ERROR_CODE {
            unimplemented!(stringify!($name))
        }
    )*};
}

/// Commands that log themselves and succeed.
macro_rules! commands {
    ($($name:ident($($arg:ident: $ty:ty),*);)*) => {$(
        unsafe extern "C" fn $name(_id: c_int, $($arg: $ty),*) -> ASI_ERROR_CODE {
            let args: Vec<String> = vec![$($arg.to_string()),*];
            record(format!("{}({})", stringify!($name).trim_start_matches("ASI"), args.join(", ")));
            OK
        }
    )*};
}

unanswered! {
    ASIGetNumOfControls(*mut c_int);
    ASIGetControlCaps(c_int, *mut ASI_CONTROL_CAPS);
    ASIGetControlValue(c_int, *mut c_long, *mut ASI_BOOL);
    ASIGetStartPos(*mut c_int, *mut c_int);
    ASIGetID(*mut ASI_ID);
}

commands! {
    ASIOpenCamera();
    ASICloseCamera();
    ASISetControlValue(control: c_int, value: c_long, auto: ASI_BOOL);
    ASISetStartPos(x: c_int, y: c_int);
    ASIStartExposure(dark: ASI_BOOL);
    ASIStopExposure();
    ASIStartVideoCapture();
    ASIStopVideoCapture();
}

unsafe extern "C" fn ASIInitCamera(_id: c_int) -> ASI_ERROR_CODE {
    record("InitCamera()");
    if INIT_FAILS.get() { ASI_ERROR_CODE_ASI_ERROR_GENERAL_ERROR } else { OK }
}

unsafe extern "C" fn ASIGetNumOfConnectedCameras() -> c_int {
    1
}

unsafe extern "C" fn ASIGetCameraProperty(info: *mut ASI_CAMERA_INFO, _index: c_int) -> ASI_ERROR_CODE {
    let info = &mut *info;
    info.CameraID = CAMERA_ID;
    (info.MaxWidth, info.MaxHeight) = (6248, 4176);
    info.SupportedBins[..2].copy_from_slice(&[1, 2]);
    info.SupportedVideoFormat[..3].copy_from_slice(&[
        ASI_IMG_TYPE_ASI_IMG_RAW8,
        ASI_IMG_TYPE_ASI_IMG_RAW16,
        ASI_IMG_TYPE_ASI_IMG_END,
    ]);
    info.IsCoolerCam = ASI_BOOL_ASI_TRUE;
    OK
}

/// "Make sure iWidth%8 == 0", "Make sure iHeight%2 == 0".
unsafe extern "C" fn ASISetROIFormat(
    _id: c_int,
    width: c_int,
    height: c_int,
    bin: c_int,
    format: ASI_IMG_TYPE,
) -> ASI_ERROR_CODE {
    record(format!("SetROIFormat({width}, {height}, {bin}, {format})"));
    if width % 8 != 0 || height % 2 != 0 {
        return ASI_ERROR_CODE_ASI_ERROR_INVALID_SIZE;
    }
    ROI.set((width, height, bin, format));
    OK
}

unsafe extern "C" fn ASIGetROIFormat(
    _id: c_int,
    width: *mut c_int,
    height: *mut c_int,
    bin: *mut c_int,
    format: *mut ASI_IMG_TYPE,
) -> ASI_ERROR_CODE {
    (*width, *height, *bin, *format) = ROI.get();
    OK
}

unsafe extern "C" fn ASIGetExpStatus(_id: c_int, status: *mut ASI_EXPOSURE_STATUS) -> ASI_ERROR_CODE {
    *status = ASI_EXPOSURE_STATUS_ASI_EXP_SUCCESS;
    OK
}

/// "bufSize must be >= the data size": width x height, twice that for RAW16.
fn read(size: c_long) -> ASI_ERROR_CODE {
    let (width, height, _, format) = ROI.get();
    let bytes = if format == ASI_IMG_TYPE_ASI_IMG_RAW16 { 2 } else { 1 };
    if crate::ffi_safety::from_sdk_long(size) < i64::from(width) * i64::from(height) * bytes {
        return ASI_ERROR_CODE_ASI_ERROR_BUFFER_TOO_SMALL;
    }
    OK
}

unsafe extern "C" fn ASIGetVideoData(_id: c_int, _data: *mut c_uchar, size: c_long, _wait_ms: c_int) -> ASI_ERROR_CODE {
    read(size)
}

unsafe extern "C" fn ASIGetDataAfterExp(_id: c_int, _data: *mut c_uchar, size: c_long) -> ASI_ERROR_CODE {
    read(size)
}

pub(in crate::camera::zwo) static API: ZwoSdkApi = ZwoSdkApi {
    ASIGetNumOfConnectedCameras,
    ASIGetCameraProperty,
    ASIOpenCamera,
    ASIInitCamera,
    ASICloseCamera,
    ASIGetNumOfControls,
    ASIGetControlCaps,
    ASIGetControlValue,
    ASISetControlValue,
    ASISetROIFormat,
    ASIGetROIFormat,
    ASISetStartPos,
    ASIGetStartPos,
    ASIStartExposure,
    ASIStopExposure,
    ASIStartVideoCapture,
    ASIStopVideoCapture,
    ASIGetVideoData,
    ASIGetExpStatus,
    ASIGetDataAfterExp,
    ASIGetID,
};
