//! Catatan rilis dari CHANGES.md, yang muncul sebagai "What's new" sekali setelah Tilik diperbarui.
use crate::store::Store;
use crate::types::Res;
use crate::update::{Version, version};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

const FILE: &str = include_str!("../CHANGES.md");
/// Versi terakhir yang catatannya sudah ditampilkan, atau sudah dipakai sejak pertama kali.
const SEEN: &str = "notes_seen";

#[derive(Debug, PartialEq, Serialize)]
struct Part {
    name: String,
    items: Vec<String>,
}
#[derive(Debug, PartialEq, Serialize)]
struct Release {
    version: String,
    parts: Vec<Part>,
    #[serde(skip)]
    at: Version,
}

/// Yang terbaru di depan. Diambil hanya daftar perubahannya: nama yang ditebalkan di barisnya sendiri, lalu isinya. Paragraf lain,
/// misalnya cara mengunduh, hanya untuk halaman rilis. "Next" belum punya nomor, jadi belum ikut.
fn read(file: &str) -> Vec<Release> {
    let mut all: Vec<Release> = Vec::new();
    let mut on = false;
    for l in file.lines() {
        if let Some(v) = l.strip_prefix("## ") {
            let at = version(v.trim());
            on = at.is_some();
            all.extend(at.map(|at| Release { version: v.trim().into(), parts: Vec::new(), at }));
        }
        let Some(r) = all.last_mut().filter(|_| on) else { continue };
        if let Some(name) = l.strip_prefix("**").and_then(|x| x.trim_end().strip_suffix("**")) {
            r.parts.push(Part { name: name.into(), items: Vec::new() });
        } else if let (Some(t), Some(p)) = (l.strip_prefix("- "), r.parts.last_mut()) {
            p.items.push(t.trim_end().into());
        }
    }
    all.iter_mut().for_each(|r| r.parts.retain(|p| !p.items.is_empty()));
    all.sort_by_key(|r| std::cmp::Reverse(r.at));
    all
}
static ALL: LazyLock<Vec<Release>> = LazyLock::new(|| read(FILE));

/// fresh: datanya baru dibuat, jadi tidak ada versi sebelumnya untuk dibandingkan.
pub fn start(s: &Store, fresh: bool) -> Res<()> {
    if fresh { done(s) } else { Ok(()) }
}
pub fn done(s: &Store) -> Res<()> {
    ALL.first().map_or(Ok(()), |r| s.set_setting(SEEN, &r.version))
}
fn after(all: &[Release], seen: Option<&str>) -> usize {
    // Sebelum 0.7.0 ini belum dicatat, jadi yang dianggap baru hanya yang terakhir.
    let Some(seen) = seen.and_then(version) else { return all.len().min(1) };
    all.iter().take_while(|r| r.at > seen).count()
}
/// Berapa versi yang catatannya belum pernah ditampilkan.
pub fn unseen(s: &Store) -> usize {
    after(&ALL, s.setting(SEEN).as_deref())
}
pub fn list(s: &Store) -> Value {
    json!({ "unseen": unseen(s), "all": *ALL })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_changes_are_read() {
        let all = read("# Changes\n\nIntro.\n\n## Next\n\n**Soon**\n- Not yet\n\n## 1.10.0\r\n\r\n**Short.** A paragraph.\n\n### Update from 1.9.0\n\n- Copy the folder\n\n### New in 1.10.0\n\n**Maps**\r\n- A **Map**\r\n- Zoom\n\n**Empty**\n\n## 1.9.0\n\n**Old**\n- One\n");
        let of = |r: &Release| (r.version.clone(), r.parts.iter().map(|p| (p.name.clone(), p.items.join("|"))).collect::<Vec<_>>());
        assert_eq!(all.iter().map(of).collect::<Vec<_>>(), [
            ("1.10.0".into(), vec![("Maps".into(), "A **Map**|Zoom".into())]),
            ("1.9.0".into(), vec![("Old".into(), "One".into())]),
        ]);
        assert_eq!([None, Some("1.8.0"), Some("1.9.0"), Some("1.10.0"), Some("2.0.0")].map(|s| after(&all, s)), [1, 2, 1, 0, 0]);
    }

    #[test]
    fn this_version_has_notes() {
        let first = &ALL[0];
        assert_eq!(first.version, crate::update::NOW);
        assert!(first.parts.len() > 1 && first.parts.iter().all(|p| p.items.iter().all(|t| t.ends_with('.') && t.matches("**").count() % 2 == 0)));
    }
}
