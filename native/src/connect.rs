//! Dialog untuk menyambungkan database, atau mengubah sambungan yang ada.
use crate::app::{Page, Shell};
use crate::data::{Fail, Source, post, put};
use crate::look::*;
use crate::over::{Go, away, select};
use crate::ui::*;
use nsh_core::prelude::*;
use serde_json::{Map, Value, json};
use std::rc::Rc;

pub const ENGINE: [(&str, &str); 5] = [("sqlite", "SQLite"), ("duckdb", "DuckDB"), ("postgres", "PostgreSQL"), ("mysql", "MySQL / MariaDB"), ("oracle", "Oracle")];
pub fn engine(k: &str) -> &'static str {
    ENGINE.iter().find(|e| e.0 == k).map_or("Database", |e| e.1)
}
/// Database yang berupa satu berkas di komputer ini.
fn lite(k: &str) -> bool {
    matches!(k, "sqlite" | "duckdb")
}
/// Oracle juga menerima alamat lengkap `(DESCRIPTION=...)` di kolom host.
pub fn is_full(host: &str) -> bool {
    host.trim_start().starts_with('(')
}
/// Isian contoh untuk database yang berjalan di server: port dan pengguna.
fn usual(k: &str) -> (&'static str, &'static str) {
    match k {
        "mysql" => ("3306", "root"),
        "oracle" => ("1521", "system"),
        _ => ("5432", "postgres"),
    }
}

/// Yang diketik di dialognya.
#[derive(Clone, Debug, Default, PartialEq)]
struct Form {
    engine: String,
    name: String,
    path: String,
    host: String,
    port: String,
    base: String,
    user: String,
    password: String,
    ssl: String,
    ca: String,
}
impl Form {
    fn of(s: Option<&Source>) -> Form {
        let Some(s) = s else { return Form { engine: "postgres".into(), host: "localhost".into(), ssl: "auto".into(), ..Form::default() } };
        let t = |k: &str| match &s.spec[k] {
            Value::String(t) => t.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        };
        Form { engine: s.engine.clone(), name: s.name.clone(), path: t("path"), host: t("host"), port: t("port"), base: t("database"), user: t("user"), password: String::new(), ssl: t("ssl"), ca: t("ca_path") }
    }
    fn full(&self) -> bool {
        self.engine == "oracle" && is_full(&self.host)
    }
    /// Oracle tidak bisa mencoba enkripsi lalu mundur sendiri, jadi pilihannya hanya dua.
    fn tls(&self) -> &str {
        match (self.engine.as_str(), self.ssl.as_str()) {
            ("oracle", "verify") => "verify",
            ("oracle", _) => "off",
            (_, "") => "auto",
            (_, s) => s,
        }
    }
    fn ready(&self) -> bool {
        let has = |t: &str| !t.trim().is_empty();
        if lite(&self.engine) { has(&self.path) } else { has(&self.host) && (self.full() || has(&self.base)) }
    }
    /// kept: kata sandi yang lama tetap dipakai kalau kolomnya dibiarkan kosong.
    fn body(&self, id: Option<i64>, kept: bool) -> Value {
        let mut x = Map::new();
        if lite(&self.engine) {
            x.insert("path".into(), self.path.trim().into());
        } else {
            x.insert("host".into(), self.host.trim().into());
            if let (false, Ok(n)) = (self.full(), self.port.trim().parse::<u32>()) {
                x.insert("port".into(), n.into());
            }
            x.insert("user".into(), self.user.clone().into());
            if !self.password.is_empty() || !kept {
                x.insert("password".into(), self.password.clone().into());
            }
            if !self.full() {
                x.insert("database".into(), self.base.trim().into());
            }
            x.insert("ssl".into(), self.tls().into());
            if !self.ca.is_empty() {
                x.insert("ca_path".into(), self.ca.clone().into());
            }
        }
        let base = if lite(&self.engine) {
            let file = self.path.trim().rsplit(['/', '\\']).next().unwrap_or_default();
            file.rsplit_once('.').map_or(file, |f| f.0).to_string()
        } else if self.full() {
            String::new()
        } else {
            self.base.trim().to_string()
        };
        let name = [self.name.trim().to_string(), base].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| engine(&self.engine).into());
        let mut out = json!({ "name": name, "engine": self.engine, "spec": x });
        if let Some(id) = id {
            out["id"] = id.into();
        }
        out
    }
}

/// Isian ini tidak mencatat apa-apa di luar dialognya, jadi kata sandi hilang begitu dialognya ditutup.
pub fn connect(sh: Shell, old: Option<Source>) {
    sh.dialog(if old.is_some() { "Edit connection" } else { "Connect database" }, 540.0, move || {
        let old = old.clone();
        let f = Form::of(old.as_ref());
        let (id, kept) = (old.as_ref().map(|s| s.id), old.as_ref().is_some_and(|s| s.has_password));
        let kind = signal(f.engine);
        let [name, path, host, port, base, user, password, ssl, ca] = [f.name, f.path, f.host, f.port, f.base, f.user, f.password, f.ssl, f.ca].map(signal);
        let form = move || Form { engine: kind.get(), name: name.get(), path: path.get(), host: host.get(), port: port.get(), base: base.get(), user: user.get(), password: password.get(), ssl: ssl.get(), ca: ca.get() };
        let (busy, told) = (signal(None::<&'static str>), signal(None::<Result<String, Fail>>));
        // Hasil uji yang lama tidak berlaku lagi begitu isiannya berubah.
        effect(move || {
            form();
            told.set(None);
        });
        let ready = computed(move || form().ready());
        let open = move || untracked(|| ready.get() && busy.get().is_none());
        let test = move || if open() {
            busy.set(Some("test"));
            let body = untracked(form).body(id, kept);
            spawn(async move {
                let got = post::<Value>("/api/sources/test", body).await;
                told.set(Some(got.map(|v| v["version"].as_str().unwrap_or_default().to_string())));
                busy.set(None);
            });
        };
        let save: Go = Rc::new(move || if open() {
            busy.set(Some("save"));
            let body = untracked(form).body(id, kept);
            spawn(async move {
                let done = match id {
                    Some(id) => put(format!("/api/sources/{id}"), body).await,
                    None => post::<Value>("/api/sources", body).await,
                };
                match done {
                    Ok(v) => {
                        let id = id.or(v["id"].as_i64()).unwrap_or_default();
                        sh.go(Page::Source(id));
                        sh.dialog.set(None);
                        sh.watch_sources().await;
                    }
                    Err(e) => {
                        told.set(Some(Err(e)));
                        busy.set(None);
                    }
                }
            });
        });
        let enter = save.clone();
        let put_in = move |t: Signal<String>, hold: &'static str, first: bool| {
            let go = enter.clone();
            typed(t, hold, first, move || away(&go))
        };
        let two = |a: View, b: View, wide: f32| view().flex_row().items_start().gap(p(12.0)).child(a.flex_1().flex_grow(wide).min_w(p(0.0))).child(b.flex_1().min_w(p(0.0)));
        let hinted = |v: View, t: &'static str| if t.is_empty() { v } else { v.child(say(t, 450, 12.5, 18.75).text_color(INK2)) };
        let first = old.is_none();
        let (one, two_in, done) = (put_in.clone(), put_in.clone(), save.clone());
        let sent = move |i: Input| {
            let go = done.clone();
            boxed(i.on_submit(move |_: &str| away(&go)))
        };
        let ask = dynamic(move || {
            let k = kind.get();
            if lite(&k) {
                let (ext, hold) = if k == "sqlite" { ("Full path of a .db or .sqlite file on this computer.", if cfg!(windows) { "C:\\data\\store.db" } else { "/home/me/store.db" }) } else { ("Full path of a .duckdb or .db file on this computer.", if cfg!(windows) { "C:\\data\\store.duckdb" } else { "/home/me/store.duckdb" }) };
                let pick = move || {
                    spawn(async move {
                        if let Ok(Some(f)) = file_dialog().title("Choose a database file").open_file().await {
                            path.set(f.to_string_lossy().into_owned());
                        }
                    });
                };
                return vec![hinted(field("File location", row().gap(p(8.0)).child(sent(line(path, hold, first).font_family(MONO).text_size(p(13.0)).value(move || path.get())).flex_1()).child(button(Kind::Soft, "", "Browse").on_press(pick))), ext)];
            }
            let ora = k == "oracle";
            let (full, strict) = (computed(move || kind.get() == "oracle" && host.with(|h| is_full(h))), computed(move || form().tls() == "verify"));
            let (at, own) = usual(&k);
            let (whole, checked) = (full.get(), strict.get());
            let mut out = Vec::new();
            let place = hinted(field("Host", one(host, "localhost", first)), if ora { "Or paste a full (DESCRIPTION=...) address." } else { "" });
            if whole {
                out.push(place);
            } else {
                out.push(two(place, field("Port", one(port, if ora && checked { "2484" } else { at }, false)), 2.4));
                out.push(hinted(field(if ora { "Service name" } else { "Database name" }, one(base, if ora { "ORCLPDB1" } else { "" }, false)), if ora { "A SID works too." } else { "" }));
            }
            out.push(two(field("User", one(user, own, false)), field("Password", sent(line(password, if kept { "Unchanged" } else { "" }, false).masked(true))), 1.0));
            if !whole {
                let ways = [("auto", "Use if the server supports it"), ("verify", "Require, and verify the certificate"), ("off", "Don't use")];
                out.push(field("Encryption (TLS)", select(sh, "Encryption (TLS)", move || form().tls().to_string(), ways.into_iter().skip(ora as usize).map(|(a, b)| (a.to_string(), b.to_string())).collect(), move |v| ssl.set(v))));
            }
            if ora && (whole || checked) {
                out.push(hinted(field("Wallet folder", one(ca, "/path/to/wallet", false)), "The folder that contains ewallet.pem. Leave empty if you don't need one."));
            } else if !ora && checked {
                out.push(hinted(field("CA certificate file", one(ca, "/path/to/ca.pem", false)), "Leave empty if the server has a publicly trusted certificate."));
            }
            out.push(note("lock", "The password stays on this computer. It's safest to use a database account that can only read.", false));
            out
        });
        let body = view().gap(p(13.0))
            .when(first, |v| v.child(seg("Database type", move || kind.get().to_string(), ENGINE.iter().map(|(k, t)| (k.to_string(), *t, "")).collect(), move |k| kind.set(k))))
            .child(hinted(field("Name", two_in(name, "e.g. Production", false)), "How it appears in Tilik. Optional."))
            .child(view().gap(p(13.0)).child(ask))
            .child(dynamic(move || Some(match told.get()? {
                Ok(v) => note("ok", format!("Connected to {v}."), true),
                Err(e) => problem(&e, None),
            })));
        let faint = move |b: View, me: &'static str| b.opacity(move || if !ready.get() || busy.get().is_some_and(|n| n != me) { 0.5f32 } else { 1.0 });
        let turn = move |me: &'static str| when(move || busy.get() == Some(me), || spinner(14.0));
        (body, vec![
            faint(button(Kind::Soft, "", "Test connection"), "test").child(turn("test")).on_press(test),
            view().flex_1(),
            button(Kind::Bare, "", "Cancel").on_press(move || sh.dialog.set(None)),
            faint(button(Kind::Main, "", if first { "Connect" } else { "Save" }), "save").child(turn("save")).on_press(move || away(&save)),
        ])
    });
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_connection_sends_only_what_was_filled_in() {
        let f = Form { engine: "postgres".into(), host: " db.local ".into(), base: "shop".into(), user: "me".into(), ..Form::default() };
        assert!(f.ready());
        assert_eq!(f.body(None, false), json!({ "name": "shop", "engine": "postgres", "spec": { "host": "db.local", "user": "me", "password": "", "database": "shop", "ssl": "auto" } }));
        // Kata sandi yang dibiarkan kosong saat mengedit tidak boleh menghapus yang lama.
        assert!(f.body(Some(3), true)["spec"].get("password").is_none());
        assert_eq!(f.body(Some(3), true)["id"], 3);
    }

    #[test]
    fn a_full_oracle_address_needs_no_port_or_service() {
        let f = Form { engine: "oracle".into(), host: "(DESCRIPTION=(HOST=x))".into(), port: "1521".into(), base: "OLD".into(), ssl: "auto".into(), ..Form::default() };
        assert!(f.ready());
        let b = f.body(None, false);
        assert_eq!((b["name"].as_str(), b["spec"]["ssl"].as_str()), (Some("Oracle"), Some("off")));
        assert!(b["spec"].get("port").is_none() && b["spec"].get("database").is_none());
    }

    #[test]
    fn a_file_database_is_named_after_its_file() {
        let f = Form { engine: "sqlite".into(), path: "C:\\data\\toko kopi.db".into(), ..Form::default() };
        assert_eq!(f.body(None, false), json!({ "name": "toko kopi", "engine": "sqlite", "spec": { "path": "C:\\data\\toko kopi.db" } }));
        assert!(!Form { engine: "duckdb".into(), path: "  ".into(), ..Form::default() }.ready());
    }
}
