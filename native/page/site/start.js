// Menyalakan Tilik di halaman ini, dan mengurus yang hanya bisa dilakukan halamannya: alamat dan riwayat.
// Gambarnya dikerjakan nsh.js, isinya tilik.wasm. Pasangannya di Rust: frame_web.rs.
const q = new URLSearchParams(location.search), ticket = q.get("ticket");
if (ticket) {
  q.delete("ticket");
  history.replaceState(history.state, "", location.pathname + (q.size ? "?" + q : "") + location.hash);
}
/** Kunci dari sebuah tautan, kalau halaman ini dibuka dari komputer lain. Di belakangnya ada kunci orangnya, kalau ia sudah pernah minta ikut menyunting presentasinya. */
const link = location.pathname.startsWith("/s/") ? location.pathname.split("/")[2] : null, guest = link !== null;
/** Tautannya bisa dibuka di jendela Tilik, yang hanya menerima alamat berupa angka dan tidak ada untuk ponsel. iPad mengaku sebagai Mac. */
const desk = guest && /^\d+(\.\d+){3}:\d+$/.test(location.host) && !/Android|iPhone|iPad|Mobile/.test(navigator.userAgent) && !(/Mac/.test(navigator.platform) && navigator.maxTouchPoints > 1);

/** Mesinnya hanya menjawab yang memegang kuncinya. Kuncinya baru setiap kali Tilik menyala, dan didapat dengan karcis di alamat yang dibuka Tilik. */
const ask = (path, key, body) => fetch(path, { method: body ? "POST" : "GET", headers: { "X-Tilik": key || "-", "Content-Type": "application/json" }, body: body && JSON.stringify(body) });
const got = ticket && !guest ? await ask("/api/enter", "", { ticket }) : null;
if (got?.ok) localStorage.setItem("key", (await got.json()).key);
const pass = guest && localStorage.getItem("pass " + link);
const key = (pass ? link + "." + pass : link) ?? localStorage.getItem("key") ?? "", known = (await (guest ? ask("/api/boot", key) : ask("/api/window", key, { do: "hello" })).catch(() => null))?.ok;

// Nomor halaman hanya berlaku sampai halamannya dimuat ulang. Setelah itu yang dipakai alamatnya.
const run = String(Math.random());
let pos = history.state?.pos ?? 0, busy = false, back = 0, muted = false, late = null, player;
const here = () => location.pathname + location.search + location.hash;
const arrive = () => player.hostEvent("at", { id: history.state?.run === run ? history.state.id : 0, path: here() });

/** Catat alamatnya. Isi yang terlalu panjang untuk sebuah alamat tidak ikut. Salah: browser menolaknya. */
const write = (how, state, path) => {
  for (const to of new Set([path, path.split("#")[0]])) {
    try { history[how](state, "", to); return true; } catch (e) { console.warn(e); }
  }
  return false;
};
/** Safari menolak lebih dari 100 perubahan tiap 10 detik, jadi perubahan saat mengetik dicatat paling sering empat kali sedetik. */
const save = () => {
  const { id, at, path, timer } = late ?? {}, now = history.state;
  clearTimeout(timer);
  late = null;
  if (id && now?.run === run && now.id === id && path !== here()) write("replaceState", { ...now, at }, path);
};

/** Ketikan terakhir di halaman yang ditinggal sebelum sempat dicatat di alamatnya. Dicatat begitu halamannya terbuka lagi. */
const leave = () => {
  if (late && late.id !== history.state?.id) try { sessionStorage.setItem("left", JSON.stringify({ run, id: late.id, path: late.path })); } catch (e) { console.warn(e); }
  save();
};
const restore = () => {
  const now = history.state, was = JSON.parse(sessionStorage.getItem("left"));
  if (!was || now?.run !== was.run || now.id !== was.id) return;
  sessionStorage.removeItem("left");
  if (was.path !== here()) write("replaceState", now, was.path);
};

const does = {
  /** Halaman yang terbuka, atau alamatnya, berubah. */
  at({ id, at, path, title }) {
    document.title = title;
    const now = history.state;
    if (now?.run === run && now.id === id) {
      late = { id, at, path, timer: late?.timer ?? setTimeout(save, 250) };
      return;
    }
    save();
    if (now?.run === run && at > now.at) {
      if (write("pushState", { run, id, at, pos: pos + 1 }, path)) pos++;
    } else {
      write("replaceState", { run, id, at, pos }, path);
    }
  },
  turn(by) { save(); history.go(by); },
  /** Ada perubahan yang belum disimpan. */
  busy(on) { busy = on; },
  /** Browser sudah telanjur pindah, padahal pengguna belum setuju: kembali dulu. */
  stay() {
    if (!back) return;
    muted = true;
    history.go(-back);
  },
  again() { if (back) history.go(back); },
  /** Kunci tamu, yang hanya berlaku untuk tautan ini. */
  pass(key) { localStorage.setItem("pass " + link, key); },
  /** Buka tautan ini di jendela Tilik. Hanya alamat dan kunci tautannya, tanpa kunci orangnya. */
  desk() { location.href = `tilik://${location.host}/s/${link}`; },
  reload() { save(); location.reload(); },
  /** Presentasi memenuhi layar. Tidak semua browser mengizinkannya, dan tanpa itu presentasinya memenuhi halaman ini saja. */
  full(on) {
    const p = on ? document.documentElement.requestFullscreen?.() : document.fullscreenElement && document.exitFullscreen();
    p?.catch(() => {});
  },
};

const calls = {
  /** Simpan jawaban mesinnya sebagai berkas di komputer ini. Kalau ditolak, sebabnya diteruskan ke isi halamannya. */
  async keep({ path, key, body }) {
    let code = null;
    try {
      const r = await fetch(path, { method: "POST", headers: { "X-Tilik": key, "Content-Type": "application/json" }, body });
      if (!r.ok) return { code: r.status, said: await r.text() };
      const url = URL.createObjectURL(await r.blob()), a = document.createElement("a");
      a.href = url;
      a.download = decodeURIComponent(r.headers.get("Content-Disposition")?.split("''")[1] ?? "Slides");
      a.click();
      // Browser yang lambat masih membacanya sesudah ditekan.
      setTimeout(() => URL.revokeObjectURL(url), 60000);
      code = r.status;
    } catch (e) { return { code, said: String(e) }; }
    return { code };
  },
};

addEventListener("popstate", () => {
  // Alamat yang diketik sendiri belum punya catatan, dan selalu berada di depan.
  const to = history.state?.pos ?? pos + 1;
  if (!history.state) history.replaceState({ pos: to }, "", here());
  leave();
  restore();
  if (muted) { muted = false; pos = to; return; }
  back = to - pos;
  pos = to;
  arrive();
});
/** Yang ditempel di luar kotak tulisan, misalnya ke sebuah slide. Browser hanya memberikannya tanpa bertanya lewat peristiwa ini. */
addEventListener("paste", async (e) => {
  if (!player || e.composedPath()[0].closest?.("input, textarea, [contenteditable]")) return;
  const text = e.clipboardData.getData("text/plain"), file = [...e.clipboardData.files].find((f) => f.type.startsWith("image/"));
  // Lembar kerja juga menyertakan potret isinya, dan di situ yang dicari tulisannya. Berkas yang disalin menyertakan namanya.
  const picture = file && (!text || text.split(/[\r\n]/)[0] === file.name) ? file : null;
  const data = picture && picture.size <= 50 << 20 ? await new Promise((done) => {
    const r = new FileReader();
    r.onload = () => done(r.result);
    r.onerror = () => done("");
    r.readAsDataURL(picture);
  }) : "";
  player.hostEvent("paste", picture ? { picture: data, name: picture.name } : { text });
});
addEventListener("beforeunload", (e) => { save(); if (busy) e.preventDefault(); });

/** Ganti isi halaman dengan sebuah pesan. */
const instead = (id) => {
  const box = document.getElementById(id);
  document.getElementById("app").remove();
  box.hidden = false;
  return box;
};
/** Kirim tulisan ke isi halamannya, satu huruf demi satu huruf. */
const spell = (to, text) => { for (const c of "\0" + text) to(c.charCodeAt(0)); };
/** Beri tahu isi halamannya kunci yang harus dipakai. */
const give = (key) => spell(player.wasm.tilik_key, key);
// Halaman lain di browser ini baru dibuka Tilik, jadi kuncinya bisa ikut dipakai di sini.
addEventListener("storage", (e) => {
  if (e.key !== "key" || !e.newValue || guest) return;
  if (player) give(e.newValue); else if (!known) location.reload();
});

if (!known) instead(guest ? "off" : "shut");
else try {
  const { createPlayer } = await import("/nsh.js");
  player = await createPlayer(document.getElementById("app"), { wasm: "/tilik.wasm", dialogs: "viewport", idiom: "desktop", history: false, baseURL: "/", host: { call: (name, args) => calls[name](args), post: (name, args) => does[name]?.(args) } });
  give(key);
  spell(player.wasm.tilik_from, location.origin);
  player.wasm.tilik_start(/Mac|iPhone|iPad/.test(navigator.platform), guest, desk);
  player.runRust();
  restore();
  arrive();
} catch (e) {
  console.error(e);
  if (!player) instead("old");
}
