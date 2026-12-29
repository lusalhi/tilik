//! Objek yang disalin di Office, dibaca langsung dari papan klip karena nsh hanya mengenal tulisan, gambar, dan berkas.
//! Isinya berkas zip kecil yang diterjemahkan mesinnya: lihat src/slides/theirs/paste.rs. Office hanya ada di Windows dan macOS, dan
//! halaman di browser tidak bisa membaca jenis ini.

/// Yang lebih besar dari ini dibiarkan, dan tulisan atau gambarnya yang ditempel.
#[cfg(any(windows, target_os = "macos"))]
const MOST: usize = 100 << 20;

#[cfg(not(any(windows, target_os = "macos")))]
pub async fn copied() -> Option<Vec<u8>> {
    None
}

/// Dibaca di utas lain, karena Office baru menyiapkan isinya saat diminta.
#[cfg(windows)]
pub async fn copied() -> Option<Vec<u8>> {
    nsh_core::prelude::blocking(win::read).await.ok().flatten()
}
#[cfg(windows)]
mod win {
    use crate::platform::windows::Win32::Foundation::HGLOBAL;
    use crate::platform::windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW};
    use crate::platform::windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use crate::platform::windows::core::w;
    use std::time::Duration;

    /// Papan klip yang sedang dibuka. Harus ditutup, supaya program lain bisa memakainya lagi.
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: hanya dibuat setelah OpenClipboard berhasil, di utas yang sama.
            let _ = unsafe { CloseClipboard() };
        }
    }
    pub fn read() -> Option<Vec<u8>> {
        // SAFETY: nama jenisnya tetap dan diakhiri nol.
        let kind = unsafe { RegisterClipboardFormatW(w!("Art::GVML ClipFormat")) };
        // SAFETY: hanya bertanya, tanpa membuka papan klipnya.
        if kind == 0 || unsafe { IsClipboardFormatAvailable(kind) }.is_err() {
            return None;
        }
        // Program lain bisa sedang memakainya sebentar.
        let _open = (0..10).find_map(|i| {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            // SAFETY: tanpa jendela pemilik, karena isinya hanya dibaca.
            unsafe { OpenClipboard(None) }.ok().map(|_| Open)
        })?;
        // SAFETY: isinya milik papan klip dan tetap ada selama papan klipnya terbuka. Yang disalin tidak lebih dari ukurannya.
        unsafe {
            let all = HGLOBAL(GetClipboardData(kind).ok()?.0);
            let size = GlobalSize(all);
            if size == 0 || size > super::MOST {
                return None;
            }
            let at = GlobalLock(all);
            if at.is_null() {
                return None;
            }
            let out = std::slice::from_raw_parts(at.cast::<u8>(), size).to_vec();
            let _ = GlobalUnlock(all);
            Some(out)
        }
    }
}

#[cfg(target_os = "macos")]
pub async fn copied() -> Option<Vec<u8>> {
    use crate::platform::objc2_app_kit::NSPasteboard;
    use crate::platform::objc2_foundation::NSString;
    let data = NSPasteboard::generalPasteboard().dataForType(&NSString::from_str("com.microsoft.Art--GVML-ClipFormat"))?;
    (1..=MOST).contains(&data.len()).then(|| data.to_vec())
}
