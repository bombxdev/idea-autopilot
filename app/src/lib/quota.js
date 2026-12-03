// Quota in plain words for many accounts (quota_parts.rs, ISSUE-193). A window account's week is four parts that add up
// to 100: คุณใช้ (outside the app) · บอทใช้ (anything sent through the app) · กันไว้ให้คุณ · บอทใช้ได้อีก.
// Pay-as-you-go and daily-limit accounts have no such week: they are told in words and not counted in the overall.

export const PARTS = [
  ["you", "คุณใช้", "ใช้นอก Idea Autopilot"],
  ["bot", "บอทใช้", "ทุกอย่างที่สั่งผ่าน Idea Autopilot — บอท แชต มือถือ Telegram"],
  ["keep", "กันไว้ให้คุณ", "เก็บไว้ให้คุณใช้เอง"],
  ["left", "บอทใช้ได้อีก", "ส่วนที่เหลือให้บอทใช้"],
];

export const hasWeek = (a) => !!a?.parts && typeof a.parts === "object";

/// An account with no weekly quota read, in words.
export function words(a) {
  if (a?.loading) return "กำลังอ่านโควต้า…";
  if (a?.limit === "paid") return "จ่ายตามใช้ — ไม่มีโควต้ารายสัปดาห์";
  if (a?.limit === "daily") return "ลิมิตรายวัน — หยุดเองเมื่อชนลิมิตของวัน";
  return "ยังอ่านโควต้าไม่ได้ — จะเห็นหลังใช้ครั้งแรก";
}

/// The average of each part over the window accounts (null with fewer than two).
export function overall(list) {
  const w = list.filter(hasWeek);
  if (w.length < 2) return null;
  const avg = (k) => Math.round(w.reduce((s, a) => s + (a.parts[k] ?? 0), 0) / w.length);
  const p = { you: avg("you"), bot: avg("bot"), left: avg("left") };
  p.keep = Math.max(0, 100 - p.you - p.bot - p.left);
  p.today_left = Math.round(w.reduce((s, a) => s + (a.parts.today_left ?? 0), 0) / w.length);
  return { count: w.length, parts: p };
}

/// "วันนี้บอทใช้ได้อีกราว 6%" / "วันนี้ใช้ครบแล้ว" — never a negative number.
export function todayLine(p) {
  if (!p) return "";
  if ((p.left ?? 0) <= 0) return "สัปดาห์นี้บอทใช้ครบแล้ว";
  return (p.today_left ?? 0) > 0 ? `วันนี้บอทใช้ได้อีกราว ${p.today_left}%` : "วันนี้บอทใช้ครบโควต้าของวันแล้ว";
}
