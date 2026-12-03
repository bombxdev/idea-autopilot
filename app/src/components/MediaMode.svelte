<script>
  // The jot box's picture / video buttons (ISSUE-184): press one and it lights up; the new idea's goal is then that
  // kind of media, made the way picked here — "auto" (the order in Settings), drawing with code, or one of the
  // owner's own accounts / services that can make it.
  import { api } from "../lib/api.js";
  import { toast } from "../lib/store.svelte.js";
  import Icon from "./Icon.svelte";
  import StylePick from "./StylePick.svelte";

  let { value = $bindable(null), row = false, team = "", text = "" } = $props(); // null | { kind: "image"|"video", via }

  // the same words media.rs::looks_like_code knows: pictures that code draws better (charts, diagrams, Thai text)
  const EXACT = /\b(charts?|graphs?|diagrams?|flowcharts?|infographics?|qr|mindmap|wireframes?)\b|mind map|flow chart|กราฟ|แผนภูมิ|แผนภาพ|แผนผัง|ผังงาน|ผังองค์กร|ตาราง|อินโฟกราฟิก|คิวอาร์|ไดอะแกรม|โฟลว์ชาร์ต|มายด์แมพ/i;
  let choices = $state(null);
  const LAST = "ia-media-via";

  function lastVia(kind) {
    try { return JSON.parse(localStorage.getItem(LAST) || "{}")[kind] || "auto"; } catch { return "auto"; }
  }
  function remember(kind, via) {
    try { const m = JSON.parse(localStorage.getItem(LAST) || "{}"); m[kind] = via; localStorage.setItem(LAST, JSON.stringify(m)); } catch {}
  }

  // the words decide when the owner has not pressed anything: "สร้างภาพ…" lights the picture button by itself
  // (same rule as media.rs::wants_media, ISSUE-216); pressing it off keeps it off until the box is emptied
  const NOT = /รูปแบบ|ภาพรวม|แอป|แอพ|เว็บ|เว็ป|โปรแกรม|เกม|ระบบ|website|web app| app|game/i;
  const VIDEO = /^(สร้างวิดีโอ|ทำวิดีโอ|สร้างวีดีโอ|ทำวีดีโอ|สร้างคลิป|ทำคลิป|make a video|create a video)/i;
  const IMAGE = /^(สร้างภาพ|สร้างรูป|วาด|ทำภาพ|ทำรูป|เจนภาพ|เจนรูป|ขอภาพ|ขอรูป|อยากได้ภาพ|อยากได้รูป|generate an? (image|picture)|create an? (image|picture)|make an? (image|picture)|draw )/i;
  function wants(t) {
    t = t.trim().replace(/^[!?\s]+/, "");
    if (NOT.test(t)) return null;
    return VIDEO.test(t) ? "video" : IMAGE.test(t) ? "image" : null;
  }
  let auto = false;
  let declined = false;
  let pending = false;
  $effect(() => {
    if (row) return;
    const t = text;
    if (!t.trim()) { declined = false; auto = false; return; }
    const k = wants(t);
    if (k && !declined && !pending && value?.kind !== k && (!value || auto)) {
      pending = true;
      press(k, true).finally(() => (pending = false));
    } else if (!k && auto && value) {
      value = null;
      auto = false;
    }
  });

  async function press(kind, quiet = false) {
    if (!quiet) { declined = value?.kind === kind; auto = false; }
    if (value?.kind === kind) { value = null; return; }
    try { choices = await api.mediaChoices(team); } catch (e) { if (!quiet) toast(String(e), "err"); return; }
    if (!choices.on) { if (!quiet) toast("การสร้างภาพและวิดีโอปิดอยู่ — เปิดได้ที่ ตั้งค่า → AI และโมเดล → สร้างภาพและวิดีโอ", "err", 4500); declined = true; return; }
    if (quiet) auto = true;
    const list = choices[kind] ?? [];
    const want = lastVia(kind);
    // the lists ride along: the picker under the box is another instance of this component
    value = { kind, via: list.find((c) => c.id === want && c.ready) ? want : "auto", list, first: choices.first, crew: choices.team };
  }

  function pick(via) {
    value = { ...value, via };
    remember(value.kind, via);
  }
  const list = $derived(value?.list ?? []);
  // the choices in 3 groups by what they cost (ISSUE-217), in the order they come
  const GROUP = {
    free: { any: "แอปทำไฟล์เองฟรี — AI ช่วยคิดบทได้ (token แชทนิดเดียว)" },
    code: { any: "AI เขียนโค้ด — ใช้ token แชท ไม่มีค่าสร้างภาพ/วิดีโอ" },
    gen: { image: "AI สร้างภาพโดยตรง (เครื่องมือในตั้งค่า)", video: "AI สร้างวิดีโอโดยตรง — มีค่าใช้จ่ายต่อคลิป" },
  };
  const groupLabel = (id) => GROUP[id]?.[value?.kind] ?? GROUP[id]?.any ?? id;
  // one short line under each choice in the picker (the full sentence is the plan line below the box)
  const ABOUT = {
    auto: "AI เลือกวิธีที่เหมาะกับสิ่งที่พิมพ์",
    code: "AI วาดด้วยโค้ด — กราฟ แผนภาพ ข้อความไทยถูกต้อง",
    carousel: "ภาพ 4:5 หลายหน้า ปก + 1 หน้าต่อ 1 ข้อ",
    meme: "มีมสองช่อง ตอนคิด / ตอนทำจริง",
    comic: "การ์ตูนก้างปลา 4 ช่อง มีบับเบิลคำพูด",
    stickman: "ตัวก้างปลามีข้อต่อ หน้ามีอารมณ์ กล้องซูม",
    top: "นับถอยหลัง 5 อันดับ พร้อมรูปและเสียงพากย์",
    chat: "ข้อความแชทเด้งทีละอัน มีเสียงแจ้งเตือน",
    quiz: "คำถาม 3 ตัวเลือก นับ 3-2-1 แล้วเฉลย",
    kinetic: "ตัวหนังสือเด้งทีละคำ คำสำคัญตัวใหญ่",
    podcast: "สองคนคุยกันที่โต๊ะไมค์",
    chalkboard: "ครูเขียนกระดานทีละบรรทัด",
    rubberhose: "การ์ตูนขาวดำยุค 1930 ฟิล์มเก่า",
    blockfilm: "โลกบล็อก 3 มิติ ตัวละครทรงกล่อง",
    toon3d: "การ์ตูน 3D ของหล่นเด้งด้วยฟิสิกส์",
    retrofps: "มุมมองผู้เล่นในด่านเกมยุค 90",
    obby: "ตัวละครบล็อกสไตล์ Roblox ในโลกเกม",
    html: "ตัวหนังสือไทย อินโฟกราฟิก เคลื่อนไหวลื่น 30 fps",
    slides: "สไลด์ภาพ + ข้อความ ต่อด้วย ffmpeg",
    manim: "แอนิเมชันอธิบายแบบคณิต/กราฟ",
    motion: "โมชันกราฟิก ตัวหนังสือและรูปทรงเคลื่อนไหว",
  };
  const groups = $derived.by(() => {
    const out = [];
    for (const c of list) {
      const id = c.group ?? "";
      let g = out.find((x) => x.id === id);
      if (!g) out.push((g = { id, items: [] }));
      g.items.push(c);
    }
    return out;
  });

  // the team changed under the box: learn who in it draws with their own account (ISSUE-185)
  let seenTeam = null;
  $effect(() => {
    const t = team;
    if (!row || !value || seenTeam === t) return;
    seenTeam = t;
    api.mediaChoices(t).then((c) => { if (value) value = { ...value, crew: c.team, first: c.first }; }).catch(() => {});
  });

  // one plain sentence: what will happen with these choices — nothing to decide (ISSUE-185, "Don't make me think")
  const short = (l) => String(l ?? "").replace(/^Codex · /, "").replace(/ \(.*$/, "");
  const METHOD = { auto: "เลือกวิธีเอง", stickman: "Stickman animation ที่ AI เขียนฉาก ท่าทาง บทพูด", html: "HTML + GSAP", slides: "สไลด์ + ข้อความด้วย ffmpeg", manim: "Manim", motion: "Motion Canvas / Remotion" };
  const plan = $derived.by(() => {
    if (!value) return "";
    const crew = team && value.crew?.name ? value.crew : null;
    const doer = crew ? (/^ทีม/.test(crew.name) ? crew.name : `ทีม ${crew.name}`) : "AI ของไอเดีย";
    // rule-based styles the app makes itself from the words (no AI, no tokens)
    // the app makes the file for free; typed only a topic → the idea's AI writes the lines first (a few chat
    // tokens), so the owner need not think up everything (ISSUE-219)
    const AIW = "พิมพ์แค่หัวข้อได้ — AI ช่วยคิดบท/หาข้อมูลให้ (ใช้ token แชทนิดเดียว) แล้วแอปทำไฟล์ฟรี";
    const STYLE = {
      comic: `การ์ตูนก้างปลา 1 ประโยค = 1 ช่อง · ${AIW} · หรือพิมพ์บทเอง “ชื่อ: คำพูด” ทีละบรรทัด`,
      kinetic: `วิดีโอตัวหนังสือเด้งทีละคำ 9:16 มีเพลงและเสียงประกอบ · ${AIW} · หรือพิมพ์เอง ขึ้นบรรทัดใหม่ = ฉากใหม่`,
      chat: `วิดีโอแชทสตอรี่ 9:16 มีเพลงและเสียงแจ้งเตือน · ${AIW} · หรือพิมพ์เอง “ชื่อ: ข้อความ” ทีละบรรทัด`,
      carousel: `ภาพ Carousel 4:5 ปก + 1 หน้าต่อ 1 ข้อ + หน้าชวนบันทึก · ${AIW} · หรือพิมพ์เอง “หัวข้อ — รายละเอียด” ทีละบรรทัด`,
      meme: `มีมสองช่อง · ${AIW} · หรือพิมพ์เอง “ตอนคิด: …” / “ตอนทำจริง: …”`,
      top: `Top 5 นับถอยหลัง 9:16 รูปจริงของแต่ละที่ (AI ช่วยหารูป) เสียงพากย์เล่าแต่ละอันดับ · ${AIW} · หรือพิมพ์เอง 1 บรรทัด = 1 อันดับ (อันดับ 1 ก่อน) “ชื่อ — ทำไมต้องไป”`,
      stickman: `Stickman story 9:16 ตัวละครมีข้อต่อ หน้าตามีอารมณ์ กล้องซูม บับเบิลคำพูด เพลงและเสียงประกอบ · ${AIW} · หรือพิมพ์เอง “ชื่อ: คำพูด” ทีละบรรทัด (บรรทัดไม่มีชื่อ = คำบรรยาย)`,
      podcast: `Podcast 9:16 สองคนนั่งคุยที่โต๊ะไมค์ คนพูดสว่าง อีกคนหรี่ · ${AIW} · หรือพิมพ์เอง “ชื่อ: คำพูด” สลับกัน`,
      chalkboard: `Chalkboard 9:16 ครูเขียนกระดานทีละบรรทัดแล้ววงคำตอบ · ${AIW} · หรือพิมพ์เอง 1 บรรทัด = 1 ขั้น`,
      rubberhose: `การ์ตูนขาวดำยุค 1930 แขนขาเส้นหมี่ ฟิล์มเก่า ปิดด้วยวงกลมหุบ · ${AIW} · หรือพิมพ์เอง 1 บรรทัด = 1 ฉาก`,
      blockfilm: `Blockfilm 9:16 โลกบล็อก 3 มิติ ตัวละครทรงกล่อง หน้าพิกเซลมีอารมณ์ เงาแดด กล้องเคลื่อน · ${AIW} · หรือพิมพ์เอง “ชื่อ: คำพูด” ทีละบรรทัด`,
      toon3d: `การ์ตูน 3D ตัวกลมมีเส้นขอบ ของ ตัวเลข และคอนเฟตติหล่นเด้งด้วยฟิสิกส์จริง (matter.js) · ${AIW} · หรือพิมพ์เอง “ชื่อ: คำพูด” ทีละบรรทัด`,
      retrofps: `มุมมองผู้เล่นในด่านเกมยุค 90 ภาพพิกเซล มีแถบพลัง (ไม่มีอาวุธบนจอ) · ${AIW} · หรือพิมพ์เอง 1 บรรทัด = 1 ฉาก`,
      obby: `Obby 9:16 ตัวละครบล็อกพลาสติกสไตล์ Roblox แขนขาแกว่งแบบเกม ฝุ่นตอนก้าว พื้นปุ่มสีเทา ด่านกระโดดสีสด · ${AIW} · หรือพิมพ์เอง “ชื่อ: คำพูด” ทีละบรรทัด`,
      quiz: `วิดีโอควิซ 9:16 นับ 3-2-1 มีเสียงติ๊กและเสียงเฉลย · ${AIW} · หรือพิมพ์เอง คำถาม / “A. …” / “เฉลย: B”`,
    };

    if (STYLE[value.via]) return STYLE[value.via];
    if (value.kind === "video") return `${doer}ทำวิดีโอสั้นด้วยโค้ด (${METHOD[value.via] ?? short(list.find((c) => c.id === value.via)?.label)}) เก็บใน media/ · ใช้ token แชทเขียนโค้ด ไม่มีค่าสร้างวิดีโอ`;
    if (value.via === "code") {
      const base = crew ? `${doer} วาดด้วยโค้ดทุกคน (ฟรี ข้อความไทยถูกต้อง)` : `${doer}วาดด้วยโค้ดเอง (ฟรี ข้อความไทยถูกต้อง)`;
      // an illustration drawn with code costs a whole AI run and looks plainer (#38, ISSUE-190)
      return text.trim().length > 3 && !EXACT.test(text) ? `${base} · ภาพแนวภาพวาด/ตัวการ์ตูน เลือก “อัตโนมัติ” จะเร็วกว่าและใช้ token น้อยกว่า` : base;
    }
    // "อัตโนมัติ" decides by what was typed (ISSUE-191): charts, diagrams, tables → code; anything else → a picture tool
    const exact = value.via === "auto" && EXACT.test(text);
    if (exact) return crew ? `${doer} วาดด้วยโค้ด — สิ่งที่พิมพ์เป็นกราฟ/แผนภาพ/ตาราง ตัวเลขและข้อความไทยจะถูกต้อง` : `AI ของไอเดียวาดด้วยโค้ด — สิ่งที่พิมพ์เป็นกราฟ/แผนภาพ/ตาราง ตัวเลขและข้อความไทยจะถูกต้อง`;
    const tool = value.via === "auto" ? value.first : short(list.find((c) => c.id === value.via)?.label);
    if (crew) {
      const d = crew.drawers ?? [];
      if (value.via !== "auto") return `${doer}ทำ — ทุกคนใช้ ${tool} วาด`;
      if (!d.length) return `${doer}ทำ — ใช้ ${tool || "เครื่องมือในตั้งค่า"} วาด กราฟและข้อความไทยวาดด้วยโค้ด`;
      return `${doer}ทำ — ${d.map((x) => `${x.role} (${x.name})`).join(", ")} วาดด้วยบัญชีตัวเอง` + (d.length >= 2 ? " คนละแบบ แล้วหัวหน้าเลือกแบบที่ดีที่สุด" : "");
    }
    if (!tool) return "ยังไม่มีเครื่องมือสร้างภาพที่พร้อม — AI ของไอเดียจะวาดด้วยโค้ดแทน";
    return `${tool} วาดภาพให้ทันที ไม่ใช้รอบ AI — อยากปรับค่อยสั่งในหน้าไอเดีย`;
  });
</script>

{#if row}
  {#if value}
    <div class="via small">
      <span class="vl" title={plan}><Icon name={value.kind === "video" ? "film" : "image"} /> เครื่องมือ</span>
      <StylePick value={value.via} {groups} {groupLabel} about={ABOUT} kind={value.kind} onpick={pick} />
    </div>
    <span class="plan faint small">→ {plan}</span>
  {/if}
{:else}
  <div class="mm">
    <button type="button" class="tog" class:on={value?.kind === "image"} aria-pressed={value?.kind === "image"} onclick={() => press("image")}
      title="โหมดสร้างภาพ — ไอเดียนี้คือภาพที่อยากได้ (กดอีกครั้งเพื่อปิด)"><Icon name="image" /> ภาพ</button>
    <button type="button" class="tog" class:on={value?.kind === "video"} aria-pressed={value?.kind === "video"} onclick={() => press("video")}
      title="โหมดสร้างวิดีโอ — ไอเดียนี้คือวิดีโอสั้นที่อยากได้ (กดอีกครั้งเพื่อปิด)"><Icon name="film" /> วิดีโอ</button>
  </div>
{/if}

<style>
  .mm { display: flex; gap: 4px; margin-top: 5px; }
  .tog { display: inline-flex; align-items: center; gap: 4px; padding: 4px 9px; border-radius: 999px; font-size: 13px; background: transparent;
    border: 1px solid var(--line); color: var(--text-3); cursor: pointer; transition: background .15s, color .15s, border-color .15s; }
  .tog:hover { color: var(--teal); border-color: var(--teal); }
  .tog.on { background: var(--teal); border-color: var(--teal); color: #fff; }
  .via { display: inline-flex; align-items: center; gap: 6px; color: var(--teal); white-space: nowrap; min-width: 0; max-width: 100%; }

  .plan { flex-basis: 100%; }
</style>
