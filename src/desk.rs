//! Urusan dengan sistem operasi: kotak pesan, folder Downloads, dan hal khusus Windows.
use crate::types::{Fail, Res};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Pesan untuk pengguna yang tidak membuka Tilik dari terminal.
pub fn tell(title: &str, text: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW};
        let (t, x) = (wide(title), wide(text));
        // SAFETY: kedua teks diakhiri nol dan hidup sampai kotaknya ditutup.
        unsafe { MessageBoxW(std::ptr::null_mut(), x.as_ptr(), t.as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND) };
    }
    #[cfg(target_os = "macos")]
    quiet(Command::new("/usr/bin/osascript").args(["-e", "on run argv", "-e", "display dialog (item 2 of argv) with title (item 1 of argv) buttons {\"OK\"} default button 1 with icon caution", "-e", "end run", title, text])).ok();
    #[cfg(not(any(windows, target_os = "macos")))]
    if quiet(Command::new("notify-send").args(["--app-name=Tilik", title, text])).is_err() {
        quiet(Command::new("zenity").args(["--warning", "--no-markup", "--title", title, "--text", text])).ok();
    }
}

/// Tanya pengguna yang tidak membuka Tilik dari terminal. None: tidak ada cara bertanya di sini.
/// `yes` tulisan tombolnya. Windows hanya punya Yes dan No, jadi `text` harus berupa pertanyaan.
pub fn ask(title: &str, text: &str, yes: &str) -> Option<bool> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO, MessageBoxW};
        let _ = yes;
        let (t, x) = (wide(title), wide(text));
        // SAFETY: kedua teks diakhiri nol dan hidup sampai kotaknya ditutup. Nol berarti kotaknya tidak bisa dibuka.
        let got = unsafe { MessageBoxW(std::ptr::null_mut(), x.as_ptr(), t.as_ptr(), MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND) };
        (got != 0).then_some(got == IDYES)
    }
    #[cfg(not(windows))]
    {
        use std::io::IsTerminal;
        if std::io::stderr().is_terminal() {
            return None;
        }
        eprintln!("\n  {title}\n  {}\n", text.replace('\n', "\n  "));
        // Tombol yang tidak dipilih, dan jendela yang ditutup, sama-sama keluar dengan kode 1.
        let run = |c: &mut Command| c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().ok()?.code().filter(|c| [0, 1].contains(c)).map(|c| c == 0);
        #[cfg(target_os = "macos")]
        let got = run(Command::new("/usr/bin/osascript").args(["-e", "on run argv", "-e", "display dialog (item 2 of argv) with title (item 1 of argv) buttons {\"Cancel\", item 3 of argv} default button 2 cancel button 1 with icon caution", "-e", "end run", title, text, yes]));
        #[cfg(not(target_os = "macos"))]
        let got = run(Command::new("zenity").args(["--question", "--no-markup", "--title", title, "--text", text, "--ok-label", yes, "--cancel-label", "Cancel"]))
            .or_else(|| run(Command::new("kdialog").args(["--title", title, "--yes-label", yes, "--no-label", "Cancel", "--yesno", text])));
        got
    }
}

#[cfg(not(windows))]
fn quiet(c: &mut Command) -> std::io::Result<()> {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|_| ())
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
unsafe extern "C" {
    fn mallopt(what: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
    fn malloc_trim(pad: usize) -> std::ffi::c_int;
}

/// Batasi memori bekas yang ditahan glibc di Linux. Tanpa ini batasnya naik sendiri setelah ada berkas besar,
/// sampai puluhan MB per utas, dan bagian itu tidak bisa dilepas oleh `release_memory`.
/// Dipanggil sekali, sebelum ada utas lain.
pub fn limit_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        const M_TRIM_THRESHOLD: std::ffi::c_int = -1;
        const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
        // SAFETY: hanya mengubah dua setelan glibc, dengan nilai yang diizinkan.
        unsafe {
            mallopt(M_TRIM_THRESHOLD, 1 << 20);
            mallopt(M_MMAP_THRESHOLD, 1 << 20);
        }
    }
}

/// Kembalikan memori bekas ke sistem setelah pekerjaan besar selesai. Tanpa ini, glibc di Linux dan heap di Windows
/// menyimpannya untuk dipakai lagi, jadi Tilik terlihat tetap besar.
pub fn release_memory() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact, HeapOptimizeResources, HeapSetInformation};
        // Susunan HEAP_OPTIMIZE_RESOURCES_INFORMATION: versinya 1, tanpa pilihan lain.
        let how: [u32; 2] = [1, 0];
        // SAFETY: boleh dipanggil dari utas mana pun, dan hanya menyentuh memori yang sudah dilepas. Tanpa heap yang
        // disebut, HeapSetInformation mengosongkan simpanan di semua heap. HeapCompact hanya untuk heap utama, karena
        // heap milik pustaka lain belum tentu boleh disentuh dari utas ini.
        unsafe {
            HeapSetInformation(std::ptr::null_mut(), HeapOptimizeResources, how.as_ptr().cast(), size_of_val(&how));
            HeapCompact(GetProcessHeap(), 0);
        }
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: boleh dipanggil dari utas mana pun, dan hanya menyentuh memori yang sudah dilepas.
    unsafe {
        malloc_trim(0);
    }
}

/// Tempat menaruh hasil unduhan: folder Downloads, atau folder rumah kalau tidak ada.
pub fn downloads() -> Res<PathBuf> {
    let u = directories::UserDirs::new().ok_or_else(|| Fail::new("Your Downloads folder could not be found."))?;
    // Linux tanpa pengaturan folder pengguna tidak menyebut letaknya, jadi nama bawaannya ikut dicoba.
    let usual = u.home_dir().join("Downloads");
    Ok([u.download_dir(), Some(usual.as_path())].into_iter().flatten().find(|d| d.is_dir()).unwrap_or(u.home_dir()).to_path_buf())
}

/// Nama yang belum dipakai di folder itu: laporan.csv, laporan (2).csv, dan seterusnya.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let dot = if ext.is_empty() { "" } else { "." };
    (1..).map(|n| dir.join(if n == 1 { name.to_string() } else { format!("{stem} ({n}){dot}{ext}") })).find(|p| !p.exists()).unwrap_or_else(|| dir.join(name))
}

/// Buka halaman Tilik di browser. Alamatnya memuat karcis dari `door`, yang tidak boleh terbaca akun lain di komputer ini.
/// Di macOS perintah `open` terlihat semua akun di daftar proses, jadi alamatnya diserahkan lewat masukan `osascript`.
/// Di Linux tidak ada jalan lain, dan `door` yang memeriksa siapa yang menukarnya. Windows menutup perintahnya dari akun lain.
pub fn browse(url: &str) -> std::io::Result<()> {
    // Alamatnya dari sini sendiri, tapi letak halamannya dari antarmuka.
    if !url.starts_with("http://localhost:") || !url.bytes().all(|b| b.is_ascii_graphic() && !b"\"\\".contains(&b)) {
        return Err(std::io::Error::other("this address can't be opened"));
    }
    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        let mut c = Command::new("/usr/bin/osascript").arg("-").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        if let Some(mut to) = c.stdin.take() {
            writeln!(to, "open location \"{url}\"")?;
        }
        if c.wait()?.success() { Ok(()) } else { Err(std::io::Error::other("the browser did not open")) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        open::that_detached(url)
    }
}

/// Tunjukkan berkasnya di pengelola berkas.
pub fn reveal(path: &Path) -> Res<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer punya aturan kutip sendiri, jadi argumennya ditulis utuh.
        Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn()?;
    }
    #[cfg(target_os = "macos")]
    Command::new("/usr/bin/open").arg("-R").arg(path).stdin(Stdio::null()).spawn()?;
    #[cfg(not(any(windows, target_os = "macos")))]
    open::that_detached(path.parent().unwrap_or(path))?;
    Ok(())
}

/// Nyalakan ulang diri sendiri sebagai proses terpisah. Keluarannya ditulis ke tilik.log di folder data.
pub fn detach(dir: &Path) -> Res<()> {
    let log = std::fs::File::create(dir.join("tilik.log"))?;
    let rest = std::env::args_os().skip(1).filter(|a| a != "--detach");
    let mut c = Command::new(std::env::current_exe()?);
    c.args(rest).arg("--behind").stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Grup proses sendiri, supaya tidak ikut dimatikan saat induknya selesai.
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NEW_GROUP_WITHOUT_CONSOLE: u32 = 0x0000_0208;
        c.creation_flags(NEW_GROUP_WITHOUT_CONSOLE);
    }
    c.spawn()?;
    Ok(())
}

/// Buka sebuah tautan `tilik://` di jendela dan proses yang terpisah. Di sistem selain macOS, sistemnya sendiri yang menjalankan prosesnya.
#[cfg(target_os = "macos")]
pub fn follow(link: &str) {
    let out = match tilik_native::Invite::read(link) {
        Some(_) => std::env::current_exe().and_then(|x| Command::new(x).arg(link).stdin(Stdio::null()).spawn()).map(drop).map_err(|e| e.to_string()),
        None => Err(BAD_LINK.into()),
    };
    if let Err(e) = out {
        // Kotak pesannya menunggu ditutup, dan jendelanya tidak boleh ikut menunggu.
        std::thread::spawn(move || tell("Tilik can't open this link", &e));
    }
}
pub const BAD_LINK: &str = "This isn't a link that Tilik made, or it is not complete. Go back to the page in your browser and continue there.";

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Tilik.exe tidak membawa jendela terminal. Kalau dipanggil dari terminal, tulisannya disambungkan ke sana.
pub fn join_terminal() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: tanpa syarat. Gagal kalau tidak ada terminal, dan itu tidak apa-apa.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

/// Windows hanya mengizinkan program yang baru diklik memindahkan jendela ke depan.
/// Izin itu diteruskan ke Tilik yang sudah berjalan.
pub fn pass_focus() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        // SAFETY: tanpa syarat.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_files_never_replace_each_other() {
        let d = std::env::temp_dir().join(format!("tilik-names-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for want in ["sales.csv", "sales (2).csv", "sales (3).csv"] {
            let p = free_name(&d, "sales.csv");
            assert_eq!(p.file_name().unwrap(), want);
            std::fs::write(&p, "x").unwrap();
        }
        assert_eq!(free_name(&d, "plain").file_name().unwrap(), "plain");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
