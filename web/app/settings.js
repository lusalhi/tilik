// Pengaturan. Semuanya disimpan di komputer ini.
import { html, useState } from "./kit.js";
import { boot, saveSettings, post, offline } from "./api.js";
import { Btn, Seg, Select, Input, failed, confirm, toast } from "./ui.js";
import { copy, inWindow } from "./window.js";
import { num, count, money, date } from "./format.js";

const zones = () => { try { return Intl.supportedValuesOf("timeZone"); } catch { return ["Asia/Jakarta", "Asia/Makassar", "Asia/Jayapura", "Asia/Singapore", "UTC"]; } };

export function SettingsPage() {
  const b = boot.use(), s = b.settings;
  const [cur, setCur] = useState(s.currency);
  const set = (patch) => saveSettings(patch).catch(failed);
  const quit = async () => {
    if (!(await confirm({ title: "Quit Tilik?", text: inWindow ? "The window closes. Everything you saved is kept." : "Tilik will stop and this page can't be used until you open it again.", yes: "Quit Tilik" }))) return;
    try { await post("/api/quit"); } catch { /* mesinnya memang sudah berhenti */ }
    offline.set("quit");
  };
  return html`<main class="page narrow"><header class="page-head"><h1>Settings</h1></header>
    <section class="set"><h2>Display</h2>
      <div class="set-r"><div><b>Theme</b><p>Can follow your computer's setting.</p></div><${Seg} label="Theme" value=${s.theme} options=${[{ value: "system", label: "System", icon: "monitor" }, { value: "light", label: "Light", icon: "sun" }, { value: "dark", label: "Dark", icon: "moon" }]} onChange=${(theme) => set({ theme })} /></div>
      <div class="set-r"><div><b>Number format</b><p>Example: ${num(1234567.89)}</p></div><${Seg} label="Number format" value=${s.number_style} options=${[{ value: "en", label: "1,234.5" }, { value: "id", label: "1.234,5" }]} onChange=${(number_style) => set({ number_style })} /></div>
      <div class="set-r"><div><b>Currency</b><p>Shown before values in money columns. Example: ${money(num(25000))}</p></div><${Input} class="input tiny" value=${cur} maxlength="8" aria-label="Currency" onInput=${setCur} onBlur=${() => cur !== s.currency && set({ currency: cur.trim() })} onKeyDown=${(e) => e.key === "Enter" && e.target.blur()} /></div></section>
    <section class="set"><h2>Time</h2>
      <div class="set-r"><div><b>Time zone</b><p>Decides what "today" means and how days are grouped. Now: ${date(b.now)}</p></div><${Select} value=${s.timezone} aria-label="Time zone" options=${[{ value: "system", label: `Same as computer (${s.timezone === "system" ? b.timezone : "automatic"})` }, ...zones().map((z) => ({ value: z, label: z.replace(/_/g, " ") }))]} onChange=${(timezone) => set({ timezone })} /></div>
      <div class="set-r"><div><b>Start of week</b><p>Used when data is grouped by week.</p></div><${Seg} label="Start of week" value=${s.week_start} options=${[{ value: "monday", label: "Monday" }, { value: "sunday", label: "Sunday" }]} onChange=${(week_start) => set({ week_start })} /></div></section>
    <section class="set"><h2>Queries</h2>
      <div class="set-r"><div><b>Time limit</b><p>Queries that take longer than this are stopped so the database isn't overloaded.</p></div><${Select} value=${Number(s.timeout)} aria-label="Time limit" options=${[...new Set([30, 60, 120, 300, 600, 1800, 3600, Number(s.timeout)])].sort((a, z) => a - z).map((n) => ({ value: n, label: n < 60 ? `${n} seconds` : count(n / 60, "minute") }))} onChange=${(timeout) => set({ timeout })} /></div>
      <div class="set-r"><div><b>Remember dashboard results</b><p>Dashboards open with the last results right away, then update them. The results are kept on this computer. Turning this off deletes them.</p></div><${Seg} label="Remember dashboard results" value=${s.remember} options=${[{ value: "on", label: "On" }, { value: "off", label: "Off" }]} onChange=${(remember) => set({ remember })} /></div></section>
    <section class="set"><h2>App</h2>
      <div class="set-r"><div><b>Storage location</b><p class="mono wrap">${b.data_dir}</p><p>To make a backup, quit Tilik first, then copy this folder.</p></div><${Btn} icon="copy" onClick=${() => copy(b.data_dir).then((ok) => ok && toast("Path copied."))}>Copy path<//></div>
      <div class="set-r"><div><b>Quit Tilik</b><p>${inWindow ? "Same as closing the window." : "Closing the browser tab does not stop Tilik."}</p></div><${Btn} icon="power" onClick=${quit}>Quit<//></div>
      <p class="muted small">Tilik ${b.version}. Built with several open source libraries, <a class="link" href="/vendor/LICENSES.txt" target="_blank">see their licenses</a>.</p></section>
  </main>`;
}
