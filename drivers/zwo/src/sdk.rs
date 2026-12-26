//! The parts of ZWO's SDKs the drivers use, and their loading from `ASICamera2.dll` and
//! `EFW_filter.dll`. The libraries are loaded when a driver starts, so building Quantum needs
//! neither. Layouts follow `ASICamera2.h` (SDK 1.42) and `EFW_filter.h` (SDK 1.8.6).

use libloading::Library;
use std::ffi::{CStr, c_char, c_int, c_long};
use std::path::PathBuf;

pub const SUCCESS: c_int = 0;
pub const ERROR_CAMERA_REMOVED: c_int = 5;
pub const EFW_ERROR_REMOVED: c_int = 4;
pub const EFW_ERROR_MOVING: c_int = 5;

pub const IMG_RAW16: c_int = 2;

pub const GAIN: c_int = 0;
pub const EXPOSURE: c_int = 1;
pub const OFFSET: c_int = 5;
pub const TEMPERATURE: c_int = 8;
pub const COOLER_POWER: c_int = 15;
pub const TARGET_TEMP: c_int = 16;
pub const COOLER_ON: c_int = 17;

pub const EXPOSURE_WORKING: c_int = 1;
pub const EXPOSURE_SUCCESS: c_int = 2;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CameraInfo {
    pub name: [c_char; 64],
    pub id: c_int,
    pub max_height: c_long,
    pub max_width: c_long,
    pub is_colour: c_int,
    /// 0 RGGB, 1 BGGR, 2 GRBG, 3 GBRG.
    pub bayer_pattern: c_int,
    /// Ends with 0.
    pub supported_bins: [c_int; 16],
    pub supported_formats: [c_int; 8],
    pub pixel_size: f64,
    pub mechanical_shutter: c_int,
    pub st4_port: c_int,
    pub is_cooled: c_int,
    pub is_usb3_host: c_int,
    pub is_usb3_camera: c_int,
    pub electrons_per_adu: f32,
    pub bit_depth: c_int,
    pub is_trigger_camera: c_int,
    pub unused: [c_char; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ControlCaps {
    pub name: [c_char; 64],
    pub description: [c_char; 128],
    pub max: c_long,
    pub min: c_long,
    pub default: c_long,
    pub is_auto_supported: c_int,
    pub is_writable: c_int,
    pub control: c_int,
    pub unused: [c_char; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct WheelInfo {
    pub id: c_int,
    pub name: [c_char; 64],
    pub slots: c_int,
}

/// Text from a fixed C array, which may not be terminated.
pub fn text(chars: &[c_char]) -> String {
    let bytes: Vec<u8> = chars.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// An SDK error code.
pub type Result<T> = std::result::Result<T, c_int>;

pub trait Cameras: Send {
    fn version(&self) -> String;
    fn list(&mut self) -> Vec<CameraInfo>;
    /// Open and initialise.
    fn open(&mut self, id: c_int) -> Result<()>;
    fn close(&mut self, id: c_int);
    fn controls(&mut self, id: c_int) -> Result<Vec<ControlCaps>>;
    fn get(&mut self, id: c_int, control: c_int) -> Result<c_long>;
    fn set(&mut self, id: c_int, control: c_int, value: c_long) -> Result<()>;
    /// Width, height and position are in binned pixels; images are 16-bit.
    fn set_roi(&mut self, id: c_int, x: c_int, y: c_int, width: c_int, height: c_int, bin: c_int) -> Result<()>;
    fn start_exposure(&mut self, id: c_int, dark: bool) -> Result<()>;
    fn stop_exposure(&mut self, id: c_int);
    fn exposure_status(&mut self, id: c_int) -> Result<c_int>;
    fn data(&mut self, id: c_int, pixels: &mut [u16]) -> Result<()>;
}

pub trait Wheels: Send {
    fn version(&self) -> String;
    fn list(&mut self) -> Vec<c_int>;
    fn open(&mut self, id: c_int) -> Result<()>;
    fn close(&mut self, id: c_int);
    fn info(&mut self, id: c_int) -> Result<WheelInfo>;
    /// -1 while the wheel is turning.
    fn position(&mut self, id: c_int) -> Result<c_int>;
    fn set_position(&mut self, id: c_int, position: c_int) -> Result<()>;
    fn calibrate(&mut self, id: c_int) -> Result<()>;
    fn set_unidirectional(&mut self, id: c_int, on: bool) -> Result<()>;
}

/// `QUANTUM_ZWO_SDK`, else the folder holding the driver. Never the system search path.
fn library_path(name: &str) -> std::result::Result<PathBuf, String> {
    let file = format!("{}{name}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let folder = match std::env::var_os("QUANTUM_ZWO_SDK") {
        Some(folder) => PathBuf::from(folder),
        None => std::env::current_exe()
            .map_err(|e| e.to_string())?
            .parent()
            .ok_or("no program folder")?
            .to_path_buf(),
    };
    let path = folder.join(file);
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!("ZWO library not found at {}; run scripts/get_zwo_sdk.py", path.display()))
    }
}

/// Declare a table of functions and how to load it.
macro_rules! functions {
    ($table:ident, $library:literal, { $($field:ident = $symbol:literal ($($arg:ty),*) -> $ret:ty;)* }) => {
        struct $table {
            $($field: unsafe extern "C" fn($($arg),*) -> $ret,)*
            // Keeps the functions loaded.
            _library: Library,
        }

        impl $table {
            fn load() -> std::result::Result<Self, String> {
                let path = library_path($library)?;
                // SAFETY: loading ZWO's library runs its initialisation code; the signatures
                // above are those of its published header.
                unsafe {
                    let library = Library::new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    $(let $field = *library
                        .get::<unsafe extern "C" fn($($arg),*) -> $ret>($symbol)
                        .map_err(|e| format!("{}: {e}", path.display()))?;)*
                    Ok($table { $($field,)* _library: library })
                }
            }
        }
    };
}

functions!(AsiFunctions, "ASICamera2", {
    version = b"ASIGetSDKVersion\0" () -> *const c_char;
    count = b"ASIGetNumOfConnectedCameras\0" () -> c_int;
    property = b"ASIGetCameraProperty\0" (*mut CameraInfo, c_int) -> c_int;
    open = b"ASIOpenCamera\0" (c_int) -> c_int;
    init = b"ASIInitCamera\0" (c_int) -> c_int;
    close = b"ASICloseCamera\0" (c_int) -> c_int;
    num_controls = b"ASIGetNumOfControls\0" (c_int, *mut c_int) -> c_int;
    control_caps = b"ASIGetControlCaps\0" (c_int, c_int, *mut ControlCaps) -> c_int;
    get_control = b"ASIGetControlValue\0" (c_int, c_int, *mut c_long, *mut c_int) -> c_int;
    set_control = b"ASISetControlValue\0" (c_int, c_int, c_long, c_int) -> c_int;
    set_roi = b"ASISetROIFormat\0" (c_int, c_int, c_int, c_int, c_int) -> c_int;
    set_start = b"ASISetStartPos\0" (c_int, c_int, c_int) -> c_int;
    start_exposure = b"ASIStartExposure\0" (c_int, c_int) -> c_int;
    stop_exposure = b"ASIStopExposure\0" (c_int) -> c_int;
    exposure_status = b"ASIGetExpStatus\0" (c_int, *mut c_int) -> c_int;
    data = b"ASIGetDataAfterExp\0" (c_int, *mut u8, c_long) -> c_int;
});

functions!(EfwFunctions, "EFW_filter", {
    version = b"EFWGetSDKVersion\0" () -> *const c_char;
    count = b"EFWGetNum\0" () -> c_int;
    get_id = b"EFWGetID\0" (c_int, *mut c_int) -> c_int;
    open = b"EFWOpen\0" (c_int) -> c_int;
    close = b"EFWClose\0" (c_int) -> c_int;
    property = b"EFWGetProperty\0" (c_int, *mut WheelInfo) -> c_int;
    position = b"EFWGetPosition\0" (c_int, *mut c_int) -> c_int;
    set_position = b"EFWSetPosition\0" (c_int, c_int) -> c_int;
    calibrate = b"EFWCalibrate\0" (c_int) -> c_int;
    set_direction = b"EFWSetDirection\0" (c_int, bool) -> c_int;
});

fn check(code: c_int) -> Result<()> {
    if code == SUCCESS { Ok(()) } else { Err(code) }
}

/// # Safety
/// `pointer` must be null or a terminated string that lives for the call.
unsafe fn string(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: the caller's promise.
    unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned()
}

pub struct AsiSdk(AsiFunctions);

impl AsiSdk {
    pub fn load() -> std::result::Result<Self, String> {
        AsiFunctions::load().map(AsiSdk)
    }
}

// SAFETY (all calls below): the arguments are IDs, integers and pointers to values of the
// header's layout that live for the duration of the call.
impl Cameras for AsiSdk {
    fn version(&self) -> String {
        unsafe { string((self.0.version)()) }
    }

    fn list(&mut self) -> Vec<CameraInfo> {
        let count = unsafe { (self.0.count)() };
        (0..count)
            .filter_map(|i| {
                let mut info: CameraInfo = unsafe { std::mem::zeroed() };
                check(unsafe { (self.0.property)(&mut info, i) }).ok()?;
                Some(info)
            })
            .collect()
    }

    fn open(&mut self, id: c_int) -> Result<()> {
        check(unsafe { (self.0.open)(id) })?;
        check(unsafe { (self.0.init)(id) }).inspect_err(|_| self.close(id))
    }

    fn close(&mut self, id: c_int) {
        unsafe { (self.0.close)(id) };
    }

    fn controls(&mut self, id: c_int) -> Result<Vec<ControlCaps>> {
        let mut count = 0;
        check(unsafe { (self.0.num_controls)(id, &mut count) })?;
        (0..count)
            .map(|i| {
                let mut caps: ControlCaps = unsafe { std::mem::zeroed() };
                check(unsafe { (self.0.control_caps)(id, i, &mut caps) })?;
                Ok(caps)
            })
            .collect()
    }

    fn get(&mut self, id: c_int, control: c_int) -> Result<c_long> {
        let (mut value, mut auto) = (0, 0);
        check(unsafe { (self.0.get_control)(id, control, &mut value, &mut auto) })?;
        Ok(value)
    }

    fn set(&mut self, id: c_int, control: c_int, value: c_long) -> Result<()> {
        check(unsafe { (self.0.set_control)(id, control, value, 0) })
    }

    fn set_roi(&mut self, id: c_int, x: c_int, y: c_int, width: c_int, height: c_int, bin: c_int) -> Result<()> {
        check(unsafe { (self.0.set_roi)(id, width, height, bin, IMG_RAW16) })?;
        // Setting the size moves the start to the centre, so the start comes second.
        check(unsafe { (self.0.set_start)(id, x, y) })
    }

    fn start_exposure(&mut self, id: c_int, dark: bool) -> Result<()> {
        check(unsafe { (self.0.start_exposure)(id, c_int::from(dark)) })
    }

    fn stop_exposure(&mut self, id: c_int) {
        unsafe { (self.0.stop_exposure)(id) };
    }

    fn exposure_status(&mut self, id: c_int) -> Result<c_int> {
        let mut status = 0;
        check(unsafe { (self.0.exposure_status)(id, &mut status) })?;
        Ok(status)
    }

    fn data(&mut self, id: c_int, pixels: &mut [u16]) -> Result<()> {
        let bytes = c_long::try_from(pixels.len() * 2).map_err(|_| 8)?;
        // The buffer holds `bytes` bytes, and the SDK writes little-endian 16-bit values.
        check(unsafe { (self.0.data)(id, pixels.as_mut_ptr().cast(), bytes) })
    }
}

pub struct EfwSdk(EfwFunctions);

impl EfwSdk {
    pub fn load() -> std::result::Result<Self, String> {
        EfwFunctions::load().map(EfwSdk)
    }
}

// SAFETY (all calls below): as above.
impl Wheels for EfwSdk {
    fn version(&self) -> String {
        unsafe { string((self.0.version)()) }
    }

    fn list(&mut self) -> Vec<c_int> {
        let count = unsafe { (self.0.count)() };
        (0..count)
            .filter_map(|i| {
                let mut id = 0;
                check(unsafe { (self.0.get_id)(i, &mut id) }).ok().map(|()| id)
            })
            .collect()
    }

    fn open(&mut self, id: c_int) -> Result<()> {
        check(unsafe { (self.0.open)(id) })
    }

    fn close(&mut self, id: c_int) {
        unsafe { (self.0.close)(id) };
    }

    fn info(&mut self, id: c_int) -> Result<WheelInfo> {
        let mut info: WheelInfo = unsafe { std::mem::zeroed() };
        check(unsafe { (self.0.property)(id, &mut info) })?;
        Ok(info)
    }

    fn position(&mut self, id: c_int) -> Result<c_int> {
        let mut position = 0;
        check(unsafe { (self.0.position)(id, &mut position) })?;
        Ok(position)
    }

    fn set_position(&mut self, id: c_int, position: c_int) -> Result<()> {
        check(unsafe { (self.0.set_position)(id, position) })
    }

    fn calibrate(&mut self, id: c_int) -> Result<()> {
        check(unsafe { (self.0.calibrate)(id) })
    }

    fn set_unidirectional(&mut self, id: c_int, on: bool) -> Result<()> {
        check(unsafe { (self.0.set_direction)(id, on) })
    }
}
