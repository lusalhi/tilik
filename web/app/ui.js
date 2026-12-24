// Komponen dasar: tombol, menu, dialog, pemberitahuan, dan isian.
import { html, useState, useEffect, useLayoutEffect, useRef, useMemo, createPortal, store, cls } from "./kit.js";
import { ICONS } from "./icons.js";

export const Icon = ({ n, size = 16, fill, class: c }) =>
  html`<svg class=${cls("icon", c)} width=${size} height=${size} viewBox="0 0 24 24" fill=${fill ? "currentColor" : "none"} stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" dangerouslySetInnerHTML=${{ __html: ICONS[n] || "" }} />`;

/** kind: main (utama), soft (biasa), bare (tanpa latar), danger. */
export function Btn({ kind = "soft", icon, end, small, busy, children, class: c, btnRef, ...p }) {
  return html`<button type="button" ref=${btnRef} class=${cls("btn", kind, small && "small", !children && "square", c)} disabled=${busy || p.disabled} ...${p}>
    ${busy ? html`<${Spin} />` : icon && html`<${Icon} n=${icon} size=${small ? 14 : 16} />`}${children && html`<span>${children}</span>`}${end && html`<${Icon} n=${end} size=${14} />`}
  </button>`;
}
export const Spin = ({ size = 16 }) => html`<span class="spin" style=${{ width: size, height: size }} role="status" aria-label="Loading"></span>`;

// Panel melayang

const within = (node, el) => {
  // Panel di dalam panel tetap dihitung sebagai bagian dari panel induknya.
  for (let n = node; n; n = n.parentElement || n.__owner) {
    if (n === el) return true;
    if (n.__owner && within(n.__owner, el)) return true;
  }
  return false;
};

/** `quiet` untuk panel yang muncul karena disorot: fokusnya baru dipindah kalau panelnya diklik. */
export function Pop({ at, onClose, children, width, align = "start", side = "bottom", class: c, label, quiet }) {
  const ref = useRef(null);
  const [pos, set] = useState(null);
  const el = at?.nodeType ? at : null;
  const root = el?.closest("dialog") || document.querySelector("dialog[open]:last-of-type") || document.body;
  const place = () => {
    const me = ref.current;
    if (!me) return;
    const r = el ? el.getBoundingClientRect() : { left: at.x, right: at.x, top: at.y, bottom: at.y, width: 0 };
    const w = me.offsetWidth, h = me.offsetHeight, W = innerWidth, H = innerHeight, gap = el ? 6 : 2;
    let x = side === "right" ? r.right + gap : align === "end" ? r.right - w : r.left;
    let y = side === "right" ? r.top : r.bottom + gap;
    if (side === "right" && x + w > W - 8) x = r.left - w - gap;
    if (side !== "right" && y + h > H - 8 && r.top - gap - h > 8) y = r.top - gap - h;
    x = Math.max(8, Math.min(x, W - w - 8));
    y = Math.max(8, Math.min(y, H - h - 8));
    set((o) => (o && o.x === x && o.y === y ? o : { x, y }));
  };
  useLayoutEffect(() => {
    const me = ref.current;
    me.__owner = el;
    place();
    const ro = new ResizeObserver(place);
    ro.observe(me);
    addEventListener("resize", place);
    addEventListener("scroll", place, true);
    return () => {
      ro.disconnect();
      removeEventListener("resize", place);
      removeEventListener("scroll", place, true);
    };
  }, [at]);
  useEffect(() => {
    const me = ref.current, back = document.activeElement;
    const first = me.querySelector("[autofocus],input:not([type=hidden]),[role=menuitem],[role=option],button,select,textarea");
    if (!quiet) (first || me).focus({ preventScroll: true });
    const down = (e) => { if (!within(e.target, me) && !(el && el.contains(e.target))) onClose(); };
    const key = (e) => { if (e.key === "Escape") { e.stopPropagation(); e.preventDefault(); onClose(); } };
    document.addEventListener("pointerdown", down, true);
    const keys = quiet ? document : me;
    keys.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", down, true);
      keys.removeEventListener("keydown", key);
      if (me.contains(document.activeElement) || (!quiet && document.activeElement === document.body)) (el || back)?.focus?.({ preventScroll: true });
    };
  }, [quiet]);
  // Sebelum letaknya dihitung panel dibuat tembus pandang, bukan disembunyikan: elemen tersembunyi tidak bisa menerima fokus.
  return createPortal(
    html`<div ref=${ref} class=${cls("pop", c)} role="dialog" aria-label=${label} tabindex="-1" style=${{ width, left: pos?.x ?? 0, top: pos?.y ?? 0, ...(pos ? {} : { opacity: 0, pointerEvents: "none" }) }}>${children}</div>`,
    root,
  );
}

/** Tombol yang membuka panel. `panel` menerima fungsi penutup. */
export function Drop({ panel, width, align, class: c, popClass, label, children, ...p }) {
  const [on, set] = useState(false);
  const ref = useRef(null);
  return html`<button type="button" ref=${ref} class=${c || "btn soft"} aria-expanded=${on} aria-haspopup="dialog" aria-label=${label} title=${label} ...${p} onClick=${() => set(!on)}>${children}</button>
    ${on && html`<${Pop} at=${ref.current} width=${width} align=${align} class=${popClass} label=${label} onClose=${() => set(false)}>${panel(() => set(false))}<//>`}`;
}

/** Daftar pilihan. Isi: {label, icon, hint, on, danger, disabled, checked} atau "-" atau {title}. */
export function MenuList({ items, onClose }) {
  const ref = useRef(null);
  const move = (e) => {
    const all = [...ref.current.querySelectorAll("[role=menuitem]:not(:disabled)")];
    const i = all.indexOf(document.activeElement);
    const to = e.key === "ArrowDown" ? i + 1 : e.key === "ArrowUp" ? i - 1 : e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : null;
    if (to === null) return;
    e.preventDefault();
    all[(to + all.length) % all.length]?.focus();
  };
  return html`<div class="menu" role="menu" ref=${ref} onKeyDown=${move}>
    ${items.filter(Boolean).map((x) =>
      x === "-" ? html`<hr />` : x.title ? html`<div class="menu-title">${x.title}</div>` : html`<button type="button" role="menuitem" class=${cls("menu-item", x.danger && "danger")} disabled=${x.disabled} onClick=${() => { onClose(); x.on?.(); }}>
        ${x.icon !== undefined && html`<${Icon} n=${x.icon} fill=${x.fill} />`}<span class="grow">${x.label}</span>${x.hint && html`<span class="hint">${x.hint}</span>`}${x.checked !== undefined && html`<span class="tick">${x.checked && html`<${Icon} n="check" />`}</span>`}
      </button>`)}
  </div>`;
}
export const Menu = ({ items, icon = "more", label = "More", children, align = "end", class: c = "btn bare square", width }) =>
  html`<${Drop} class=${c} align=${align} width=${width} label=${children ? undefined : label} panel=${(close) => html`<${MenuList} items=${typeof items === "function" ? items() : items} onClose=${close} />`}>${children || html`<${Icon} n=${icon} />`}<//>`;

// Dialog

export function Dialog({ title, onClose, children, foot, width = 480, class: c, sub }) {
  const ref = useRef(null);
  useEffect(() => {
    const d = ref.current;
    d.showModal();
    d.querySelector("[autofocus]")?.focus();
    return () => d.close();
  }, []);
  const press = useRef(false);
  return createPortal(
    html`<dialog ref=${ref} class=${cls("dialog", c)} style=${{ width }} aria-label=${title} onCancel=${(e) => { e.preventDefault(); if (e.target === ref.current) onClose(); }}
      onPointerDown=${(e) => (press.current = e.target === ref.current)} onClick=${(e) => e.target === ref.current && press.current && onClose()}>
      <div class="dialog-in">
        <header><div class="grow"><h2>${title}</h2>${sub && html`<p class="muted">${sub}</p>`}</div><${Btn} kind="bare" icon="x" aria-label="Close" onClick=${onClose} /></header>
        <div class="dialog-body">${children}</div>
        ${foot && html`<footer>${foot}</footer>`}
      </div>
    </dialog>`,
    document.body,
  );
}

const asks = store([]);
/** Tanya kepastian. Hasilnya true kalau pengguna setuju. */
export const confirm = (opts) => new Promise((done) => asks.set((a) => [...a, { ...opts, done, key: Math.random() }]));
export function Confirms() {
  return asks.use().map((a) => {
    const end = (v) => { asks.set((l) => l.filter((x) => x !== a)); a.done(v); };
    return html`<${Dialog} key=${a.key} title=${a.title} width=${420} onClose=${() => end(false)}
      foot=${html`<${Btn} kind="bare" onClick=${() => end(false)}>${a.no || "Cancel"}<//><${Btn} kind=${a.danger ? "danger" : "main"} autofocus onClick=${() => end(true)}>${a.yes || "Continue"}<//>`}>
      ${a.body || html`<p>${a.text}</p>`}
    <//>`;
  });
}

// Pemberitahuan

const notes = store([]);
export function toast(text, { bad, action, ms = bad ? 9000 : 4500 } = {}) {
  const n = { text, bad, action, key: Math.random() };
  notes.set((l) => [...l.slice(-3), n]);
  setTimeout(() => notes.set((l) => l.filter((x) => x !== n)), ms);
}
export const failed = (e) => { if (e?.name !== "AbortError") toast(e.detail ? `${e.message} ${e.detail}` : e.message, { bad: true }); };
export function Toasts() {
  return html`<div class="toasts" aria-live="polite">${notes.use().map((n) => html`<div key=${n.key} class=${cls("toast", n.bad && "bad")}>
    <${Icon} n=${n.bad ? "alert" : "ok"} /><span>${n.text}</span>
    ${n.action && html`<button type="button" onClick=${() => { notes.set((l) => l.filter((x) => x !== n)); n.action.on(); }}>${n.action.label}</button>`}
    <button type="button" class="shut" aria-label="Close" onClick=${() => notes.set((l) => l.filter((x) => x !== n))}><${Icon} n="x" size=${14} /></button>
  </div>`)}</div>`;
}

// Isian

export const Field = ({ label, hint, error, children, wide }) => html`<label class=${cls("field", wide && "wide")}><span class="field-label">${label}</span>${children}${error ? html`<span class="field-error">${error}</span>` : hint && html`<span class="field-hint">${hint}</span>`}</label>`;
export const Input = ({ value, onInput, inputRef, ...p }) => html`<input class="input" ref=${inputRef} value=${value ?? ""} onInput=${(e) => onInput(e.target.value)} autocomplete="off" spellcheck=${false} ...${p} />`;
export const Area = ({ value, onInput, ...p }) => html`<textarea class="input" rows="2" value=${value ?? ""} onInput=${(e) => onInput(e.target.value)} ...${p}></textarea>`;
export const Select = ({ value, options, onChange, class: c, ...p }) => html`<span class=${cls("select", c)}><select value=${value} onChange=${(e) => onChange(options.find((o) => String(o.value) === e.target.value)?.value)} ...${p}>
  ${options.map((o) => html`<option value=${String(o.value)} selected=${String(o.value) === String(value)}>${o.label}</option>`)}
</select><${Icon} n="chevDown" size=${14} /></span>`;
export const Switch = ({ on, onChange, label }) => html`<label class="switch"><input type="checkbox" role="switch" checked=${on} onChange=${(e) => onChange(e.target.checked)} /><i></i>${label && html`<span>${label}</span>`}</label>`;
export const Check = ({ on, onChange, children, ...p }) => html`<label class="check"><input type="checkbox" checked=${on} onChange=${(e) => onChange(e.target.checked)} ...${p} /><span>${children}</span></label>`;
export const Seg = ({ value, options, onChange, label }) => html`<div class="seg" role="radiogroup" aria-label=${label}>${options.map((o) => html`<button type="button" role="radio" aria-checked=${o.value === value} class=${o.value === value && "on"} title=${o.title} onClick=${() => onChange(o.value)}>${o.icon && html`<${Icon} n=${o.icon} size=${14} />`}${o.label && html`<span>${o.label}</span>`}</button>`)}</div>`;

/** Nama yang bisa diklik lalu diedit di tempat. */
export function Rename({ value, onSave, placeholder = "Untitled", class: c, readOnly }) {
  const [v, set] = useState(value);
  useEffect(() => set(value), [value]);
  const done = () => { const t = v.trim(); if (t && t !== value) onSave(t); else set(value); };
  if (readOnly) return html`<h1 class=${c}>${value}</h1>`;
  return html`<span class=${cls("rename", c)} data-v=${v || placeholder}><input value=${v} placeholder=${placeholder} aria-label="Name" size="1" onInput=${(e) => set(e.target.value)} onBlur=${done}
    onKeyDown=${(e) => { if (e.key === "Enter") e.target.blur(); if (e.key === "Escape") { set(value); e.target.blur(); } }} /></span>`;
}

/** Daftar yang bisa dicari. items: [{title?, items:[{key,label,icon,hint,...}]}] */
export function SearchList({ groups, onPick, placeholder = "Search", empty = "No matches.", foot, autofocus = true, max = 400 }) {
  const [q, set] = useState("");
  const [cur, setCur] = useState(0);
  const ref = useRef(null);
  const shown = useMemo(() => {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    let left = max;
    return groups.map((g) => {
      const items = g.items.filter((i) => words.every((w) => `${i.label} ${i.find || ""} ${g.title || ""}`.toLowerCase().includes(w))).slice(0, left);
      left -= items.length;
      return { ...g, items };
    }).filter((g) => g.items.length);
  }, [groups, q]);
  const flat = shown.flatMap((g) => g.items);
  const at = Math.min(cur, flat.length - 1);
  useEffect(() => { ref.current?.querySelector(".at")?.scrollIntoView({ block: "nearest" }); }, [at]);
  const key = (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setCur((at + (e.key === "ArrowDown" ? 1 : -1) + flat.length) % Math.max(1, flat.length));
    } else if (e.key === "Enter" && flat[at]) {
      e.preventDefault();
      onPick(flat[at], e);
    }
  };
  let i = -1;
  return html`<div class="slist">
    <div class="slist-q"><${Icon} n="search" /><input autofocus=${autofocus} value=${q} placeholder=${placeholder} aria-label=${placeholder} spellcheck=${false} onInput=${(e) => { set(e.target.value); setCur(0); }} onKeyDown=${key} /></div>
    <div class="slist-in" role="listbox" ref=${ref}>
      ${shown.map((g) => html`${g.title && html`<div class="menu-title">${g.title}${g.sub && html`<span>${g.sub}</span>`}</div>`}${g.items.map((x) => {
        i += 1;
        const k = i;
        return html`<button type="button" role="option" aria-selected=${k === at} key=${x.key} class=${cls("menu-item", k === at && "at")} tabindex="-1" onPointerMove=${() => k !== at && setCur(k)} onClick=${(e) => onPick(x, e)}>
          ${x.icon && html`<${Icon} n=${x.icon} />`}<span class="grow">${x.label}${x.sub && html`<small>${x.sub}</small>`}</span>${x.hint && html`<span class="hint">${x.hint}</span>`}${x.checked && html`<${Icon} n="check" />`}
        </button>`;
      })}`)}
      ${!flat.length && html`<p class="slist-none">${empty}</p>`}
    </div>
    ${foot}
  </div>`;
}

// Keadaan kosong dan salah

export const Empty = ({ icon = "search", title, children, action }) => html`<div class="empty">${icon && html`<span class="empty-i"><${Icon} n=${icon} size=${22} /></span>`}<h3>${title}</h3>${children && html`<p>${children}</p>`}${action}</div>`;
/** Yang dicari sudah tidak ada, misalnya karena sudah dihapus. */
export const Gone = ({ what }) => html`<main class="page"><${Empty} icon="search" title=${`${what} doesn't exist`} action=${html`<a class="btn main" href="/">Go to home</a>`}>It may have been deleted, or the address is wrong.<//></main>`;
export const Problem = ({ error, retry }) => html`<div class="problem" role="alert"><${Icon} n="alert" size=${20} /><div><b>${error.message}</b>${error.detail && html`<pre>${error.detail}</pre>`}${retry && html`<${Btn} small icon="refresh" onClick=${retry}>Try again<//>`}</div></div>`;
export const Loading = ({ text }) => html`<div class="loading"><${Spin} size=${20} />${text && html`<span>${text}</span>`}</div>`;
export const Note = ({ icon = "info", children, kind }) => html`<p class=${cls("note", kind)}><${Icon} n=${icon} size=${15} /><span>${children}</span></p>`;
