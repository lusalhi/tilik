//! Undangan menyunting presentasi di komputer lain: `tilik://192.168.1.5:7400/s/<kunci>`, yaitu tautannya sendiri dengan awalan yang membuka
//! Tilik. Situs mana pun bisa membuka tautan seperti ini, jadi yang diterima hanya alamat dan kuncinya, ditulis persis seperti yang dibuat Tilik.
use std::net::{Ipv4Addr, SocketAddrV4};

#[derive(Clone, Debug, PartialEq)]
pub struct Invite {
    pub at: SocketAddrV4,
    pub token: String,
}
impl Invite {
    /// Tulisan ini tautan untuk Tilik, belum tentu yang benar.
    pub fn like(s: &str) -> bool {
        s.get(..6).is_some_and(|s| s.eq_ignore_ascii_case("tilik:"))
    }
    /// None: bukan undangan yang dibuat Tilik.
    pub fn read(link: &str) -> Option<Invite> {
        let rest = link.get(6..).filter(|_| Invite::like(link))?.strip_prefix("//")?;
        // Sebagian sistem menambahkan garis miring di ujungnya.
        let (to, token) = rest.strip_suffix('/').unwrap_or(rest).split_once("/s/")?;
        // Nama komputer tidak diterima, karena yang ditunjukkannya bisa berganti setelah disetujui.
        let at: SocketAddrV4 = to.parse().ok()?;
        let fair = at.to_string() == to && at.port() != 0 && elsewhere(*at.ip());
        let key = token.len() == 32 && token.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        (fair && key).then(|| Invite { at, token: token.into() })
    }
    /// Tautan yang sama untuk browser.
    pub fn web(&self) -> String {
        format!("http://{}/s/{}", self.at, self.token)
    }
    /// Alamatnya di jaringan lokal, atau di jaringan pribadi seperti Tailscale.
    pub fn near(&self) -> bool {
        let ip = self.at.ip();
        ip.is_private() || ip.is_link_local() || matches!(ip.octets(), [100, 64..=127, ..])
    }
}
/// Alamat satu komputer di jaringan. Yang menunjuk ke komputer ini sendiri tidak, karena di sana ada mesin milik penggunanya.
fn elsewhere(ip: Ipv4Addr) -> bool {
    matches!(ip.octets()[0], 1..=126 | 128..=223)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn an_invitation_holds_an_address_and_a_key() {
        let i = Invite::read(&format!("tilik://192.168.1.5:7400/s/{KEY}")).unwrap();
        assert_eq!((i.at.to_string().as_str(), i.token.as_str(), i.near()), ("192.168.1.5:7400", KEY, true));
        assert_eq!(i.web(), format!("http://192.168.1.5:7400/s/{KEY}"));
        // Browser dan sistemnya boleh menulis awalannya dengan huruf besar, dan menambahkan garis miring.
        assert_eq!(Invite::read(&format!("TILIK://192.168.1.5:7400/s/{KEY}/")), Some(i));
        let near = |ip: &str| Invite::read(&format!("tilik://{ip}:7400/s/{KEY}")).unwrap().near();
        assert_eq!(["10.0.0.2", "172.16.0.9", "169.254.3.3", "100.100.1.1", "8.8.8.8", "100.128.0.1"].map(near), [true, true, true, true, false, false]);
    }

    #[test]
    fn nothing_else_gets_through() {
        let at = |to: &str| format!("tilik://{to}/s/{KEY}");
        let mut odd: Vec<String> = [
            // Komputer ini sendiri, dan yang bukan alamat satu komputer.
            "127.0.0.1:7373", "127.8.8.8:7373", "0.0.0.0:7373", "224.0.0.1:80", "255.255.255.255:80", "localhost:7373", "[::1]:7373", "[::ffff:127.0.0.1]:7373",
            // Cara lain menulis alamat yang sama.
            "2130706433:7373", "0x7f.0.0.1:7373", "0177.0.0.1:7373", "127.1:7373", "192.168.001.5:7400", "192.168.1.5:07400",
            // Tanpa port, nama komputer, dan yang menyelipkan alamat lain.
            "192.168.1.5", "192.168.1.5:", "192.168.1.5:0", "192.168.1.5:70000", "tilik.example:7400", "me@192.168.1.5:7400", "192.168.1.5:7400@evil.example:80", "192.168.1.5:7400#", " 192.168.1.5:7400", "192.168.1.5:7400/x", "",
        ].map(at).into();
        for tail in ["", "0", "0123", &format!("{KEY}0"), &KEY.to_uppercase(), &format!("{KEY}.pass"), &format!("{KEY}?a=1"), &format!("{KEY}#a"), &format!("{KEY}//"), &format!("{KEY}\" --data-dir x"), "../../api/boot/0123456789abcdef0", "0123456789abcdef0123456789abcde\n", "0123456789abcdef0123456789abcd\u{e9}"] {
            odd.push(format!("tilik://192.168.1.5:7400/s/{tail}"));
        }
        for whole in ["", "tilik:", "tilik://", "tili", "tilik\u{e9}", "--data-dir"] {
            odd.push(whole.into());
        }
        odd.extend([format!("http://192.168.1.5:7400/s/{KEY}"), format!("tilik:192.168.1.5:7400/s/{KEY}"), format!("tilik:///192.168.1.5:7400/s/{KEY}"), format!("tilik://192.168.1.5:7400/api/{KEY}"), format!(" tilik://192.168.1.5:7400/s/{KEY}"), format!("tilik://192.168.1.5:7400/s/{KEY}\0")]);
        for x in odd {
            assert_eq!(Invite::read(&x), None, "{x:?}");
        }
    }
}
