// Pintu tunggal ke Preact, ditambah beberapa hook kecil yang dipakai di mana-mana.
import { useState, useEffect, useLayoutEffect, useRef, useCallback } from "/vendor/preact.js";
export * from "/vendor/preact.js";

/**
 * Ukuran elemen yang selalu mengikuti tata letak.
 * up: yang diukur wadah luarnya. Dipakai isi yang ukurannya sendiri bergantung pada tempat yang ada.
 */
export function useSize(up) {
  const ref = useRef(null);
  const [size, set] = useState({ w: 0, h: 0 });
  useLayoutEffect(() => {
    const el = up ? ref.current?.parentElement : ref.current;
    if (!el) return;
    const read = () => set((old) => {
      const w = Math.floor(el.clientWidth), h = Math.floor(el.clientHeight);
      return old.w === w && old.h === h ? old : { w, h };
    });
    read();
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [up]);
  return [ref, size];
}

/** Jalankan pekerjaan asinkron setiap kali kuncinya berubah. Yang lama dibatalkan. */
export function useLoad(work, deps) {
  const [s, set] = useState({ data: null, error: null, busy: true });
  const [turn, again] = useState(0);
  useEffect(() => {
    const stop = new AbortController();
    set((o) => ({ ...o, busy: true, error: null }));
    Promise.resolve(work(stop.signal)).then(
      (data) => !stop.signal.aborted && set({ data, error: null, busy: false }),
      (error) => !stop.signal.aborted && set({ data: null, error, busy: false }),
    );
    return () => stop.abort();
  }, [...deps, turn]);
  return { ...s, again: useCallback(() => again((n) => n + 1), []) };
}

/** Fungsi yang isinya selalu terbaru, tapi identitasnya tetap. */
export function useLatest(fn) {
  const ref = useRef(fn);
  ref.current = fn;
  return useCallback((...a) => ref.current(...a), []);
}

export function useKey(test, run, deps = []) {
  useEffect(() => {
    const on = (e) => { if (test(e)) { e.preventDefault(); run(e); } };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  }, deps);
}

/** Penyimpanan kecil yang bisa didengar banyak komponen. */
export function store(init) {
  let value = init;
  const subs = new Set();
  return {
    get: () => value,
    set(next) {
      value = typeof next === "function" ? next(value) : next;
      for (const f of subs) f(value);
    },
    use() {
      const [, tick] = useState(0);
      useEffect(() => {
        const f = () => tick((n) => n + 1);
        subs.add(f);
        return () => subs.delete(f);
      }, []);
      return value;
    },
  };
}

export const cls = (...a) => a.filter(Boolean).join(" ");
export const clone = (x) => (x === undefined ? undefined : JSON.parse(JSON.stringify(x)));
export const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
