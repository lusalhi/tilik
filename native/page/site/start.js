// Menyalakan Tilik di halaman ini, dan mengurus yang hanya bisa dilakukan halamannya: alamat, riwayat, dan tombol tutup.
// Gambarnya dikerjakan nsh.js, isinya tilik.wasm. Pasangannya di Rust: frame_web.rs.
const q = new URLSearchParams(location.search);
if (q.has("window")) {
  sessionStorage.setItem("window", "1");
  q.delete("window");
  history.replaceState(history.state, "", location.pathname + (q.size ? "?" + q : "") + location.hash);
}
const framed = sessionStorage.getItem("window") === "1";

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
  reload() { save(); location.reload(); },
  /** Presentasi memenuhi layar. Tidak semua browser mengizinkannya, dan tanpa itu presentasinya memenuhi halaman ini saja. */
  full(on) {
    const p = on ? document.documentElement.requestFullscreen?.() : document.fullscreenElement && document.exitFullscreen();
    p?.catch(() => {});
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
addEventListener("beforeunload", (e) => { save(); if (busy) e.preventDefault(); });

if (framed) {
  // Dipanggil jendela saat tombol tutup ditekan.
  globalThis.tilikClosing = () => player.hostEvent("closing", null);
  addEventListener("keydown", (e) => {
    if (((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "r" && !e.shiftKey) || e.key === "F5") { e.preventDefault(); location.reload(); }
    // Di luar kotak isian, tombol hapus di sebagian mesin web berarti mundur satu halaman.
    else if (e.key === "Backspace" && !e.target.closest?.("input, textarea, [contenteditable]")) e.preventDefault();
  });
  // Tombol mundur dan maju di tetikus.
  addEventListener("mouseup", (e) => { if (e.button === 3 || e.button === 4) { e.preventDefault(); history.go(e.button === 3 ? -1 : 1); } });
  // Menu klik kanan bawaan mesin web hanya berguna untuk teks.
  addEventListener("contextmenu", (e) => { if (!e.target.closest?.("input, textarea, [contenteditable]") && !String(getSelection())) e.preventDefault(); });
}

try {
  const { createPlayer } = await import("/nsh.js");
  player = await createPlayer(document.getElementById("app"), { wasm: "/tilik.wasm", dialogs: "viewport", idiom: "desktop", history: false, baseURL: "/", host: { call() {}, post: (name, args) => does[name]?.(args) } });
  player.wasm.tilik_start(Number(location.port), location.hostname === "127.0.0.1", framed, /Mac|iPhone|iPad/.test(navigator.platform));
  player.runRust();
  restore();
  arrive();
} catch (e) {
  console.error(e);
  if (!player) {
    const old = document.getElementById("old"), out = old.querySelector("button");
    document.getElementById("app").remove();
    old.hidden = false;
    out.hidden = !framed;
    out.onclick = () => fetch("/api/window", { method: "POST", headers: { "X-Tilik": "1", "Content-Type": "application/json" }, body: '{"do":"browser"}' });
  }
}
