// Isian yang bisa diubah pembaca: saringan dashboard dan variabel SQL.
import { html, useState, cls } from "./kit.js";
import { isTime, date } from "./format.js";
import { Drop, Icon, Input, Btn } from "./ui.js";
import { DateFilter, FilterEditor } from "./filters.js";
import { condText } from "./model.js";

export const filled = (v) => v !== undefined && v !== null && v !== "" && !(Array.isArray(v) && !v.length);

const text = (p, v, col) => {
  if (!filled(v)) return null;
  if (typeof v === "object" && !Array.isArray(v)) return condText(v.op, v.args, col);
  if (p.type === "date") return date(v);
  return [].concat(v).join(", ");
};

/** Satu isian. p: {name, type: date|text|number|field|day, col, within}; col: kolom asal pilihannya, within: filter lain yang menyempitkannya. */
export function Param({ p, value, onChange, extra }) {
  const col = p.col;
  const t = text(p, value, col);
  return html`<span class=${cls("param", filled(value) && "set")}>
    <${Drop} class="param-b" width=${320} panel=${(close) => {
      const save = (v) => { onChange(v); close(); };
      if (p.type === "day") return html`<${One} type="date" value=${value} onSave=${save} />`;
      if (p.type === "plain") return html`<${One} type="text" value=${value} onSave=${save} />`;
      if (p.type === "count") return html`<${One} type="number" value=${value} onSave=${save} />`;
      if (p.type === "date" || (p.type === "field" && col && isTime(col.ty))) return html`<${DateFilter} value=${value} onSave=${save} blanks=${false} clock=${col ? col.ty === "datetime" : true} />`;
      return html`<${FilterEditor} item=${{ ...(col || { ty: p.type === "number" ? "float" : "text", ref: {} }), within: p.within }} value=${value} onSave=${save} />`;
    }}><span class="param-n">${p.name}</span>${t && html`<b>${t}</b>`}<${Icon} n="chevDown" size=${13} /><//>
    ${filled(value) && html`<button type="button" class="chip-x" aria-label=${`Clear ${p.name}`} onClick=${() => onChange(undefined)}><${Icon} n="x" size=${12} /></button>`}${extra}
  </span>`;
}

function One({ type, value, onSave }) {
  const [v, set] = useState(value ?? "");
  const save = () => onSave(v === "" ? undefined : type === "number" ? Number(v) : v);
  return html`<div class="form"><${Input} autofocus type=${type} value=${v} onInput=${set} aria-label="Value" onKeyDown=${(e) => e.key === "Enter" && save()} /><div class="pop-foot"><span class="grow"></span><${Btn} kind="main" onClick=${save}>Apply<//></div></div>`;
}

/** Jenis isian untuk satu variabel SQL. */
export function varParam(name, v, S) {
  const hit = v.type === "field" && v.field && S?.fields.get(v.field);
  const col = hit && { ty: hit.f.coerce ? "datetime" : hit.f.ty, semantic: hit.f.semantic, field: hit.f, ref: {} };
  return { id: name, name: v.label || name, type: v.type === "field" ? "field" : v.type === "number" ? "count" : v.type === "date" ? "day" : "plain", col: col || undefined };
}

