// One way to show dates and times everywhere in the app, chosen in Settings (ISSUE-259). Before this each page used
// the WebView's own locale, so some showed 12/2/2026 (month first) and others 2 ธ.ค.
import { ui } from "./uilang.svelte.js";
import { locale } from "./i18n.js";

/** [value, label] — the label is an example of the format itself */
export const DATE_FORMATS = [
  ["dmy", "dd/mm/yyyy — 02/12/2026"],
  ["mdy", "mm/dd/yyyy — 12/02/2026"],
  ["ymd", "yyyy-mm-dd — 2026-12-02"],
  ["dmon", "d MMM yyyy — 2 ธ.ค. 2026"],
  ["dmy_be", "dd/mm/พ.ศ. — 02/12/2569"],
];
export const TIME_FORMATS = [
  ["24", "24 ชั่วโมง — 14:05"],
  ["12", "12 ชั่วโมง — 2:05 PM"],
];

export const fmt = $state({ date: "dmy", time: "24" });

/** Take the saved settings (`date_format`, `time_format`); anything unknown falls back to dd/mm/yyyy HH:mm. */
export function setDateFormats(s) {
  fmt.date = DATE_FORMATS.some(([v]) => v === s?.date_format) ? s.date_format : "dmy";
  fmt.time = s?.time_format === "12" ? "12" : "24";
}

const pad = (n) => String(n).padStart(2, "0");
/** seconds since 1970, milliseconds, a Date or an ISO string → Date (null when empty or not a date) */
function toDate(t) {
  if (t == null || t === "" || t === 0) return null;
  let d;
  if (t instanceof Date) d = t;
  else if (typeof t === "number") d = new Date(t < 1e12 ? t * 1000 : t);
  else d = new Date(/^\d{4}-\d{2}-\d{2}$/.test(t) ? t + "T00:00:00" : t);
  return isNaN(d) ? null : d;
}

function datePart(d, short, how = fmt.date) {
  const D = pad(d.getDate()), M = pad(d.getMonth() + 1);
  const keepYear = !short || d.getFullYear() !== new Date().getFullYear();
  const Y = how === "dmy_be" ? d.getFullYear() + 543 : d.getFullYear();
  switch (how) {
    case "mdy": return keepYear ? `${M}/${D}/${Y}` : `${M}/${D}`;
    case "ymd": return keepYear ? `${Y}-${M}-${D}` : `${M}-${D}`;
    case "dmon": {
      const mon = d.toLocaleDateString(locale(ui.lang), { month: "short" });
      return keepYear ? `${d.getDate()} ${mon} ${Y}` : `${d.getDate()} ${mon}`;
    }
    default: return keepYear ? `${D}/${M}/${Y}` : `${D}/${M}`;
  }
}

function timePart(d, how = fmt.time) {
  if (how === "12") {
    const h = d.getHours() % 12 || 12;
    return `${h}:${pad(d.getMinutes())} ${d.getHours() < 12 ? "AM" : "PM"}`;
  }
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** "02/12/2026" — `short`: without the year when it is this year */
export function fmtDate(t, { short = false } = {}) {
  const d = toDate(t);
  return d ? datePart(d, short) : "";
}
/** "14:05" or "2:05 PM" */
export function fmtTime(t) {
  const d = toDate(t);
  return d ? timePart(d) : "";
}
/** "02/12/2026 14:05" — `short`: without the year when it is this year */
export function fmtDateTime(t, { short = false } = {}) {
  const d = toDate(t);
  return d ? `${datePart(d, short)} ${timePart(d)}` : "";
}
/** a sample with given formats (for the picker in Settings) */
export function fmtSample(date, time) {
  const d = new Date();
  return `${datePart(d, false, date)} ${timePart(d, time)}`;
}
