//! Camera libraries are opened at run time (dlopen), never linked: the binary starts on any device
//! and reports what is missing instead of failing to load.

/// The loader, so that a crate that declares a library needs no dependency of its own.
pub use libloading;

/// Opens a library by name. The error names the library.
pub fn open(name: &str) -> Result<libloading::Library, String> {
    unsafe { libloading::Library::new(name) }.map_err(|e| format!("{name}: {e}"))
}

/// Looks up a function as a plain function pointer that stays valid while the library is held.
///
/// # Safety
/// `T` must be the `unsafe extern "C" fn` type of the C declaration.
pub unsafe fn symbol<T: Copy>(library: &libloading::Library, name: &str) -> Result<T, String> {
    // dlsym gives no reason of its own; on a device the reason is the AXIS OS.
    library.get::<T>(name.as_bytes()).map(|s| *s).map_err(|_| format!("the AXIS OS of this device has no function {name}"))
}

/// Declares a struct of C functions and an `open(file)` that looks every one of them up.
/// The field names are the C names.
///
/// A second block, `optional { .. }`, holds functions that an older AXIS OS does not have: each
/// is an `Option`, `None` where the device lacks it, and the library still opens. Use it for a
/// function that came later than the library, and say in a comment since when it exists.
#[macro_export]
macro_rules! library {
    ($(#[$meta:meta])* $name:ident { $( fn $f:ident($($a:ty),* $(,)?) $(-> $r:ty)?; )* } $(optional { $( fn $of:ident($($oa:ty),* $(,)?) $(-> $or:ty)?; )* })?) => {
        $(#[$meta])*
        #[allow(non_snake_case)]
        pub struct $name {
            $( pub $f: unsafe extern "C" fn($($a),*) $(-> $r)?, )*
            $($( pub $of: Option<unsafe extern "C" fn($($oa),*) $(-> $or)?>, )*)?
            #[allow(dead_code)]
            pub library: $crate::libloading::Library,
        }
        impl $name {
            pub fn open(file: &str) -> Result<Self, String> {
                unsafe {
                    let library = $crate::open(file)?;
                    Ok(Self { $( $f: $crate::symbol(&library, stringify!($f))?, )* $($( $of: $crate::symbol(&library, stringify!($of)).ok(), )*)? library })
                }
            }
        }
    };
}

#[cfg(test)]
mod tests {
    crate::library! {
        /// A library that no machine has.
        #[allow(dead_code)]
        Nowhere {
            fn nothing_at_all(i32) -> i32;
        }
    }

    #[test]
    fn a_missing_library_is_an_error_that_names_it() {
        let error = Nowhere::open("libacapkit-nowhere.so.9").err().expect("there is no such library");
        assert!(error.starts_with("libacapkit-nowhere.so.9: "), "{error}");
    }
}
