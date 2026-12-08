//! The C functions of liblarod.so.1 this crate calls, from larod.h of ACAP Native SDK 12.11.0
//! (larod 3.6). Only the calls of larod 3 are here: a device is a name, not a chip number.

use acapkit_dl::library;
use std::ffi::{c_char, c_int, c_void};

pub type Ptr = *mut c_void;
pub type Str = *const c_char;
/// `larodError**`
pub type Err = *mut *mut Error;

/// The library, under the name every device with larod 3 has.
pub const FILE: &str = "liblarod.so.1";

/// `larodError`
#[repr(C)]
pub struct Error {
    pub code: c_int,
    pub msg: Str,
}

/// `larodTensorDims`
#[repr(C)]
pub struct Dims {
    pub dims: [usize; 12],
    pub len: usize,
}

/// `LAROD_ACCESS_PRIVATE`: only this connection sees the model.
pub const ACCESS_PRIVATE: c_int = 1;
/// `LAROD_FD_PROP_READWRITE | LAROD_FD_PROP_MAP`: memory that is read, written and mapped.
pub const FD_READWRITE_MAP: u32 = 1 | 2;
/// `LAROD_ERROR_POWER_NOT_AVAILABLE` (larod 3.2, AXIS OS 11.4): try again a little later.
pub const POWER_NOT_AVAILABLE: c_int = -15;
/// `LAROD_INVALID_FD`
pub const INVALID_FD: c_int = c_int::MIN;

library! {
    Lib {
        fn larodClearError(Err);
        fn larodConnect(*mut Ptr, Err) -> bool;
        fn larodDisconnect(*mut Ptr, Err) -> bool;
        fn larodListDevices(Ptr, *mut usize, Err) -> *const Ptr;
        fn larodGetDevice(Ptr, Str, u32, Err) -> Ptr;
        fn larodGetDeviceName(Ptr, Err) -> Str;
        fn larodLoadModel(Ptr, c_int, Ptr, c_int, Str, Ptr, Err) -> Ptr;
        fn larodDeleteModel(Ptr, Ptr, Err) -> bool;
        fn larodDestroyModel(*mut Ptr);
        fn larodAllocModelInputs(Ptr, Ptr, u32, *mut usize, Ptr, Err) -> *mut Ptr;
        fn larodAllocModelOutputs(Ptr, Ptr, u32, *mut usize, Ptr, Err) -> *mut Ptr;
        fn larodDestroyTensors(Ptr, *mut *mut Ptr, usize, Err) -> bool;
        fn larodGetTensorFd(Ptr, Err) -> c_int;
        fn larodGetTensorFdSize(Ptr, *mut usize, Err) -> bool;
        fn larodGetTensorDims(Ptr, Err) -> *const Dims;
        fn larodGetTensorName(Ptr, Err) -> Str;
        fn larodCreateJobRequest(Ptr, *mut Ptr, usize, *mut Ptr, usize, Ptr, Err) -> Ptr;
        fn larodDestroyJobRequest(*mut Ptr);
        fn larodRunJob(Ptr, Ptr, Err) -> bool;
        fn larodSetJobRequestParams(Ptr, Ptr, Err) -> bool;
        fn larodCreateMap(Err) -> Ptr;
        fn larodDestroyMap(*mut Ptr);
        fn larodMapSetStr(Ptr, Str, Str, Err) -> bool;
        fn larodMapSetInt(Ptr, Str, i64, Err) -> bool;
        fn larodMapSetIntArr2(Ptr, Str, i64, i64, Err) -> bool;
        fn larodMapSetIntArr4(Ptr, Str, i64, i64, i64, i64, Err) -> bool;
    }
}
