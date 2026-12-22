#[allow(
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    dead_code,
    clippy::all
)]
pub mod Microsoft {
    pub mod Web {
        pub mod WebView2 {
            pub mod Win32 {
                mod windows_core {
                    // Changed for Tilik: the loader DLL is looked up at run time, so the program
                    // still starts (and can fall back to the browser) when it is missing.
                    macro_rules! link_webview2 {
                        ($library:literal $abi:literal fn $name:ident ($($arg:ident : $ty:ty),* $(,)?) -> $ret:ty) => (
                            unsafe fn $name($($arg: $ty),*) -> $ret {
                                match crate::loader::find(concat!(stringify!($name), "\0")) {
                                    Some(f) => unsafe {
                                        std::mem::transmute::<*const core::ffi::c_void, unsafe extern $abi fn($($ty),*) -> $ret>(f)($($arg),*)
                                    },
                                    None => ::windows_core::HRESULT(0x8007007Eu32 as i32),
                                }
                            }
                        )
                    }

                    pub(crate) use ::windows_core::*;
                    pub(crate) use link_webview2 as link;
                }

                include!("bindings.rs");
            }
        }
    }
}

pub mod declared_interfaces;

#[cfg(test)]
mod test {
    use windows_core::w;

    use crate::Microsoft::Web::WebView2::Win32::*;

    #[test]
    fn compare_eq() {
        let mut result = 1;
        unsafe { CompareBrowserVersions(w!("1.0.0"), w!("1.0.0"), &mut result) }.unwrap();
        assert_eq!(0, result);
    }

    #[test]
    fn compare_lt() {
        let mut result = 0;
        unsafe { CompareBrowserVersions(w!("1.0.0"), w!("1.0.1"), &mut result) }.unwrap();
        assert_eq!(-1, result);
    }

    #[test]
    fn compare_gt() {
        let mut result = 0;
        unsafe { CompareBrowserVersions(w!("2.0.0"), w!("1.0.1"), &mut result) }.unwrap();
        assert_eq!(1, result);
    }
}

/// Finds functions in the `WebView2Loader.dll` that the application has already loaded.
mod loader {
    use core::ffi::c_void;
    windows_core::link!("kernel32.dll" "system" fn GetModuleHandleW(name: windows_core::PCWSTR) -> *mut c_void);
    windows_core::link!("kernel32.dll" "system" fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void);

    pub fn find(name: &'static str) -> Option<*const c_void> {
        assert!(name.ends_with('\0'));
        let module = unsafe { GetModuleHandleW(windows_core::w!("WebView2Loader.dll")) };
        if module.is_null() {
            return None;
        }
        let f = unsafe { GetProcAddress(module, name.as_ptr()) };
        (!f.is_null()).then_some(f)
    }
}
