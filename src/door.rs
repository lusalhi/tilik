//! Siapa yang boleh memakai mesin Tilik. Semua akun di komputer ini bisa menyambung ke portnya, padahal datanya milik satu akun.
//! Jadi tiap kali menyala Tilik membuat kunci acak, dan semua permintaan ke `/api/` wajib membawanya di kepala `X-Tilik`.
//! Halaman di browser mendapat kuncinya dengan menukar karcis sekali pakai yang ada di alamat pertamanya.
use crate::types::Res;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Kuncinya, ditaruh di folder bawaan supaya Tilik kedua dan skrip uji milik akun yang sama bisa membacanya. Hilang kalau Tilik berhenti.
const FILE: &str = "tilik.key";
/// Karcis yang belum ditukar. Yang lebih lama hangus.
const KEPT: usize = 16;

pub struct Door {
    key: String,
    port: AtomicU16,
    tickets: Mutex<Vec<String>>,
}

impl Door {
    pub fn new() -> Res<Door> {
        Ok(Door { key: random()?, port: AtomicU16::new(0), tickets: Mutex::default() })
    }
    #[cfg(test)]
    pub fn at(port: u16) -> Door {
        Door { port: port.into(), ..Door::new().unwrap() }
    }
    /// Portnya sudah didapat. Catat kuncinya sebelum portnya ditulis, karena yang menunggu port itu langsung membutuhkannya.
    pub fn open(&self, port: u16, home: &Path) -> Res<()> {
        self.port.store(port, Ordering::Relaxed);
        close(home);
        let mut how = fs::OpenOptions::new();
        how.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            how.mode(0o600);
        }
        Ok(std::io::Write::write_all(&mut how.open(home.join(FILE))?, self.key.as_bytes())?)
    }
    pub fn port(&self) -> u16 {
        self.port.load(Ordering::Relaxed)
    }
    #[cfg_attr(web_window, allow(dead_code))]
    pub fn key(&self) -> &str {
        &self.key
    }
    /// Dibandingkan sampai habis, supaya lamanya tidak memberi tahu berapa huruf yang sudah benar.
    pub fn fits(&self, key: &str) -> bool {
        key.len() == self.key.len() && key.bytes().zip(self.key.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
    }

    fn tickets(&self) -> MutexGuard<'_, Vec<String>> {
        self.tickets.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Alamat sebuah halaman Tilik, dengan karcis untuk masuk. Tiap alamat hanya bisa dipakai sekali.
    pub fn link(&self, path: &str) -> Res<String> {
        let new = random()?;
        let mut all = self.tickets();
        if all.len() == KEPT {
            all.remove(0);
        }
        all.push(new.clone());
        Ok(format!("http://localhost:{}{path}{}ticket={new}", self.port(), if path.contains('?') { '&' } else { '?' }))
    }
    /// Tukar karcis dengan kuncinya.
    pub fn enter(&self, ticket: &str) -> Option<&str> {
        let mut all = self.tickets();
        let i = all.iter().position(|t| t == ticket)?;
        all.remove(i);
        Some(&self.key)
    }
    /// Sambungan ini milik akun lain. Di Linux, alamat yang dibuka di browser terlihat semua akun di daftar proses,
    /// jadi karcisnya bisa diserobot. Sistem lain tidak punya masalah itu: lihat `desk::browse`.
    pub fn stranger(&self, from: SocketAddr) -> bool {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let (Ok(me), at) = (fs::metadata("/proc/self").map(|m| m.uid()), self.port()) else { return false };
            // Pemilik komputernya (0) sudah bisa membaca apa saja, dan di WSL sambungan dari browser di Windows datang atas namanya.
            ["/proc/net/tcp", "/proc/net/tcp6"].iter().filter_map(|f| owner(&fs::read_to_string(f).ok()?, from, at)).any(|who| who != me && who != 0)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = from;
            false
        }
    }
}

/// Akun pemilik sambungan dari `from` ke port ini, menurut daftar sambungan dari Linux.
#[cfg(target_os = "linux")]
fn owner(list: &str, from: SocketAddr, port: u16) -> Option<u32> {
    let std::net::IpAddr::V4(ip) = from.ip().to_canonical() else { return None };
    // Alamat IPv4 di daftar IPv6 ditulis di ujung.
    let (here, there) = (format!("{:08X}:{:04X}", u32::from_ne_bytes(ip.octets()), from.port()), format!(":{port:04X}"));
    list.lines().skip(1).find_map(|l| {
        let mut w = l.split_whitespace().skip(1);
        (w.next()?.ends_with(&here) && w.next()?.ends_with(&there)).then(|| w.nth(4)?.parse().ok())?
    })
}

pub fn random() -> Res<String> {
    let mut b = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).map_err(|_| crate::types::Fail::new("This computer could not make a random key."))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}
fn file(home: &Path) -> PathBuf {
    home.join(FILE)
}
/// Kunci Tilik yang sedang berjalan untuk akun ini.
pub fn read(home: &Path) -> Option<String> {
    fs::read_to_string(file(home)).ok()
}
pub fn close(home: &Path) {
    let _ = fs::remove_file(file(home));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_opens_the_door_once() {
        let d = Door::new().unwrap();
        let (a, b) = (d.link("/").unwrap(), d.link("/dashboard/1?window=1").unwrap());
        assert!(a.starts_with("http://localhost:0/?ticket=") && b.contains("/dashboard/1?window=1&ticket="), "{a} {b}");
        let ticket = a.split_once("ticket=").unwrap().1;
        assert!(d.enter("").is_none() && !d.fits("") && !d.fits(ticket) && !d.fits(&"0".repeat(64)));
        let key = d.enter(ticket).unwrap().to_string();
        assert!(d.fits(&key) && d.enter(ticket).is_none());
        assert!(!Door::new().unwrap().fits(&key));
        // Yang tidak pernah ditukar tidak menumpuk.
        for _ in 0..KEPT {
            d.link("/").unwrap();
        }
        assert!(d.enter(b.split_once("ticket=").unwrap().1).is_none() && d.tickets().len() == KEPT);
    }

    #[test]
    fn only_this_account_can_read_the_key() {
        let dir = std::env::temp_dir().join(format!("tilik-door-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // Sisa Tilik yang berhenti mendadak, dengan izin yang longgar.
        fs::write(dir.join(FILE), "old").unwrap();
        let d = Door::new().unwrap();
        d.open(7373, &dir).unwrap();
        assert!(d.fits(&read(&dir).unwrap()));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(dir.join(FILE)).unwrap().permissions()) & 0o777, 0o600);
        close(&dir);
        assert!(read(&dir).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_connection_belongs_to_an_account() {
        let list = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1CCD 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1 1 0 100 0 0 10 0
   1: 0100007F:1CCD 0100007F:C001 01 00000000:00000000 00:00000000 00000000  1000        0 2 1 0 20 4 30 10 -1
   2: 0100007F:C001 0100007F:0050 01 00000000:00000000 00:00000000 00000000     7        0 3 1 0 20 4 30 10 -1
   3: 0100007F:C001 0100007F:1CCD 01 00000000:00000000 00:00000000 00000000  1001        0 4 1 0 20 4 30 10 -1";
        let from = "127.0.0.1:49153".parse().unwrap();
        assert_eq!(owner(list, from, 7373), Some(1001));
        assert_eq!(owner(list, from, 7374), None);
        assert_eq!(owner("h\n0: 0000000000000000FFFF00000100007F:C001 0000000000000000FFFF00000100007F:1CCD 01 0:0 0:0 0 1002 0 5", from, 7373), Some(1002));

        // Sambungan yang sungguhan, dari akun ini sendiri.
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let s = std::net::TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let me = std::os::unix::fs::MetadataExt::uid(&fs::metadata("/proc/self").unwrap());
        assert_eq!(owner(&fs::read_to_string("/proc/net/tcp").unwrap(), s.local_addr().unwrap(), door.local_addr().unwrap().port()), Some(me));
    }
}
