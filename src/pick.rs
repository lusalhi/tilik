//! Jendela pilih berkas atau folder milik sistem. Lewat jendela ini Tilik tahu lokasinya, jadi isinya bisa dibaca ulang
//! tanpa memilih lagi. Berkas yang diunggah lewat halaman tidak membawa lokasinya.
use std::path::{Path, PathBuf};

/// Akhiran berkas yang bisa dibaca.
pub const KINDS: [&str; 8] = ["xlsx", "xls", "xlsm", "xlsb", "ods", "csv", "tsv", "txt"];

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    File,
    Folder,
}

impl What {
    fn title(self) -> &'static str {
        match self {
            What::File => "Choose a file",
            What::Folder => "Choose a folder",
        }
    }
}

/// Buka jendelanya dan tunggu sampai dijawab. `start` lokasi yang ditampilkan pertama kali.
/// None kalau dibatalkan, Err kalau jendelanya tidak bisa dibuka di komputer ini.
pub fn choose(what: What, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    // Folder yang sudah tidak ada membuat jendelanya gagal di sebagian sistem.
    let start = start.and_then(|p| p.ancestors().find(|p| p.is_dir()));
    host::choose(what, start)
}

#[cfg(windows)]
mod host {
    use super::{KINDS, What};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP};
    use windows::core::{HRESULT, HSTRING, PCWSTR, w};

    pub fn choose(what: What, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
        let start = start.map(Path::to_path_buf);
        // Utas sendiri, karena jendela ini butuh COM dengan cara kerja yang belum tentu cocok dengan utas pemanggilnya.
        std::thread::spawn(move || ask(what, start.as_deref()).map_err(|e| e.message())).join().map_err(|_| "the window stopped unexpectedly".to_string())?
    }

    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: pasangan CoInitializeEx yang berhasil di utas yang sama.
            unsafe { CoUninitialize() };
        }
    }

    /// Jendela yang memiliki jendela pilihan, supaya selalu tampil di depan.
    struct Owner(HWND, bool);
    impl Owner {
        fn find() -> Owner {
            // SAFETY: semua dipanggil dengan nilai yang sah, dan jendela buatan sendiri ditutup di utas yang sama.
            unsafe {
                let (front, mut pid) = (GetForegroundWindow(), 0);
                GetWindowThreadProcessId(front, Some(&mut pid));
                if !front.is_invalid() && pid == GetCurrentProcessId() {
                    return Owner(front, false);
                }
                // Tilik tampil di browser, jadi pemiliknya jendela kosong yang selalu di atas.
                match CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("STATIC"), w!("Tilik"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) {
                    Ok(h) => {
                        let _ = SetForegroundWindow(h);
                        Owner(h, true)
                    }
                    Err(_) => Owner(HWND::default(), false),
                }
            }
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            if self.1 {
                // SAFETY: jendelanya dibuat di utas ini.
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain([0]).collect()
    }

    fn ask(what: What, start: Option<&Path>) -> windows::core::Result<Option<PathBuf>> {
        // SAFETY: COM dinyalakan dulu di utas ini, dan semua teks yang ditunjuk hidup sampai jendelanya selesai.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let _com = Com;
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let own = if what == What::Folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST };
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | own)?;
            d.SetTitle(&HSTRING::from(what.title()))?;
            let all = HSTRING::from(KINDS.map(|k| format!("*.{k}")).join(";"));
            if what == What::File {
                d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Excel and CSV files"), pszSpec: PCWSTR(all.as_ptr()) }, COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") }])?;
            }
            if let Some(p) = start
                && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(p).as_ptr()), None)
            {
                let _ = d.SetFolder(&item);
            }
            let owner = Owner::find();
            match d.Show(Some(owner.0)) {
                Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
                r => r?,
            }
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(std::ffi::OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0.cast()));
            Ok(Some(path))
        }
    }
}

/// Program kecil bawaan sistem yang membuka jendelanya, lalu menulis lokasi yang dipilih.
#[cfg(not(windows))]
mod host {
    use super::{KINDS, What};
    use std::os::unix::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    #[cfg(target_os = "macos")]
    pub fn choose(what: What, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
        read(Command::new("osascript").args(["-e", &script(what)]).arg(start.map_or("", |p| p.to_str().unwrap_or(""))), false)?.ok_or_else(|| "osascript is missing".into())
    }

    /// Lokasi awalnya dikirim sebagai isian, bukan ditulis ke dalam naskahnya.
    #[cfg(target_os = "macos")]
    pub fn script(what: What) -> String {
        let kinds = KINDS.map(|k| format!("\"{k}\"")).join(", ");
        let ask = |at: &str| match what {
            What::File => format!("choose file with prompt \"{}\" of type {{{kinds}}}{at}", what.title()),
            What::Folder => format!("choose folder with prompt \"{}\"{at}", what.title()),
        };
        format!("on run a\nactivate\ntry\nif item 1 of a is \"\" then\nset p to {}\nelse\nset p to {}\nend if\non error number -128\nreturn \"\"\nend try\nreturn POSIX path of p\nend run", ask(""), ask(" default location (POSIX file (item 1 of a))"))
    }

    #[cfg(not(target_os = "macos"))]
    pub fn choose(what: What, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
        if !["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty())) {
            return Err(NO_SCREEN.into());
        }
        // Garis miring di ujungnya berarti isi folder itu yang ditampilkan, bukan folder di atasnya.
        let at = start.map(|p| format!("{}/", p.to_string_lossy().trim_end_matches('/'))).unwrap_or_default();
        let globs = KINDS.map(|k| format!("*.{k}")).join(" ");
        let mut z = Command::new("zenity");
        z.args(["--file-selection", "--title", what.title(), "--filename", &at]);
        let mut k = Command::new("kdialog");
        k.args(["--title", what.title()]);
        match what {
            What::File => {
                z.args(["--file-filter", &format!("Excel and CSV files | {globs}"), "--file-filter", "All files | *"]);
                k.args(["--getopenfilename", if at.is_empty() { "." } else { &at }, &format!("Excel and CSV files ({globs})")]);
            }
            What::Folder => {
                z.arg("--directory");
                k.args(["--getexistingdirectory", if at.is_empty() { "." } else { &at }]);
            }
        }
        // KDE punya jendelanya sendiri. Di tempat lain zenity lebih sering ada.
        let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"));
        for c in if kde { [&mut k, &mut z] } else { [&mut z, &mut k] } {
            if let Some(p) = read(c, true)? {
                return Ok(p);
            }
        }
        Err("neither zenity nor kdialog is installed".into())
    }

    const NO_SCREEN: &str = "Tilik has no screen to show it on";

    /// None kalau programnya tidak ada. `quiet` berarti kode 1 tanpa jawaban adalah batal.
    pub fn read(c: &mut Command, quiet: bool) -> Result<Option<Option<PathBuf>>, String> {
        let o = match c.output() {
            Ok(o) => o,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut out = o.stdout;
        if out.last() == Some(&b'\n') {
            out.pop();
        }
        let said = String::from_utf8_lossy(&o.stderr).trim().to_string();
        match (o.status.code(), out.is_empty()) {
            // Zenity memberi kode yang sama untuk dibatalkan dan untuk layar yang tidak bisa dibuka.
            (Some(1), true) if said.to_lowercase().contains("open display") => Err(NO_SCREEN.into()),
            (Some(0), true) => Ok(Some(None)),
            (Some(1), true) if quiet => Ok(Some(None)),
            (Some(0), false) => Ok(Some(Some(PathBuf::from(std::ffi::OsString::from_vec(out))))),
            _ => Err(said),
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Jendelanya tidak bisa dijawab di mesin uji, tapi naskahnya bisa diperiksa tanpa dijalankan.
    #[test]
    fn the_scripts_compile() {
        for what in [What::File, What::Folder] {
            let out = std::env::temp_dir().join(format!("tilik-pick-{what:?}-{}.scpt", std::process::id()));
            let r = std::process::Command::new("osacompile").arg("-o").arg(&out).args(["-e", &host::script(what)]).output().unwrap();
            let _ = std::fs::remove_file(&out);
            assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        }
    }
}

#[cfg(all(test, unix))]
mod answers {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_missing_screen_is_not_a_cancel() {
        let sh = |s: &str| host::read(Command::new("sh").args(["-c", s]), true);
        assert_eq!(sh("printf '/data/a b.csv\\n'"), Ok(Some(Some(PathBuf::from("/data/a b.csv")))));
        assert_eq!(sh("echo 'Gtk-Message: discouraged' >&2; exit 1"), Ok(Some(None)));
        assert!(sh("echo 'Gtk-WARNING **: Failed to open display' >&2; exit 1").is_err());
        assert_eq!(sh("echo broken >&2; exit 5"), Err("broken".into()));
        // Naskah macOS menjawab batal dengan kode 0, jadi kode 1 di sana selalu kegagalan.
        assert_eq!(host::read(Command::new("sh").args(["-c", "echo 'execution error: not allowed' >&2; exit 1"]), false), Err("execution error: not allowed".into()));
        assert_eq!(host::read(Command::new("sh").args(["-c", "echo"]), false), Ok(Some(None)));
        assert_eq!(host::read(&mut Command::new("tilik-no-such-program"), true), Ok(None));
    }
}
