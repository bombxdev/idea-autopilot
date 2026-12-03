<script>
  // An idea's chat rounds (ISSUE-159): what the owner asked, the AI's whole answer, what happened along the way
  // (counted, not listed line by line), problems in plain words, and the prompts the AI suggests next as buttons.
  import Markdown from "./Markdown.svelte";
  import { fmtDate, fmtTime, fmtDateTime } from "../lib/datefmt.svelte.js";
  import Icon from "./Icon.svelte";
  import { api, dayBreak } from "../lib/api.js";
  import { store, toast } from "../lib/store.svelte.js";

  let { id, rounds = [] } = $props();
  let open = $state({}); // round id -> shown whole (the newest is open by default)
  let along = $state({}); // round id -> "along the way" notes shown
  let whole = $state({}); // round id -> the long prompt shown in full (folded to a few lines otherwise, ISSUE-236)
  const long = (p) => (p ?? "").length > 280 || (p ?? "").split(/\n/).length > 5;
  // what the owner typed is not a document: "``` OCR ไทย…" on one line is text in a code box, not a language name
  // (Markdown hid the whole message as the fence's info string), "…text```" closes a box, and a box left open (a cut
  // message) is closed at the end (ISSUE-237)
  function typed(p) {
    const out = [];
    for (const line of String(p ?? "").split(/\r?\n/)) {
      const open = line.match(/^(\s*)(`{3,}|~{3,})\s*(.*)$/);
      if (open && open[3] && /[\s\u0E00-\u0E7F]|[^\w+#.-]/.test(open[3].trim())) {
        out.push(open[1] + open[2], open[3]);
        continue;
      }
      const close = line.match(/^(.*\S)\s*(`{3,})\s*$/);
      if (close && !/`{3,}/.test(close[1])) {
        out.push(close[1], close[2]);
        continue;
      }
      out.push(line);
    }
    const fences = out.filter((l) => /^\s*(`{3,}|~{3,})/.test(l)).length;
    if (fences % 2) out.push("```");
    return out.join("\n");
  }
  // the header opens / closes the round, but not when the click was on a link, inside code or selecting text
  function headClick(e, r, i) {
    if (e.target.closest("a, pre, button") || String(window.getSelection?.() ?? "").length) return;
    open[r.id] = !isOpen(r, i);
  }

  const hm = (ts) => fmtTime(ts);
  // the ➡️ lines become buttons, so they are left out of the answer itself
  const body = (a) => a.split("\n").filter((l) => !/^\s*[-*]?\s*➡️/.test(l)).join("\n").trim();
  const preview = (r) => (r.note || body(r.answer)).replace(/[#*\x60|>]/g, " ").replace(/\s+/g, " ").trim().slice(0, 220);
  const isOpen = (r, i) => open[r.id] ?? i === 0;
  const link = (h) => api.openReportLink(id, h).catch((e) => toast(String(e), "err"));
  function use(t) {
    store.chatDraft = { id, text: t };
    toast("ใส่ในช่องสั่ง AI แล้ว — แก้ได้ก่อนส่ง");
  }
</script>

{#if !rounds.length}
  <div class="faint pad">ยังไม่มีรอบคุย — เมื่อสั่ง AI ในแชตของไอเดียนี้ คำสั่งและคำตอบแต่ละรอบจะเก็บไว้ที่นี่</div>
{:else}
  <p class="faint small lead">คำสั่งแต่ละรอบกับคำตอบของ AI แบบเต็ม (ล่าสุดอยู่บน) — ขั้นตอนระหว่างทางนับไว้ ปัญหาแปลเป็นภาษาคน</p>
  {#each rounds as r, i (r.id)}
    {@const day = dayBreak(rounds, i, (x) => x.started)}
    {#if day}<div class="day"><span>{day}</span></div>{/if}
    <section class="round" class:last={i === 0}>
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="head" onclick={(e) => headClick(e, r, i)}>
        <span class="t">{hm(r.started)}</span>
        <div class="q">
          {#if r.prompt}
            <span class="me">🙋</span>
            <div class="pt" class:fold={long(r.prompt) && !whole[r.id]}><Markdown text={typed(r.prompt)} breaks onlink={link} /></div>
          {:else}<span class="faint">AI ทำต่อ (ไม่มีคำสั่งใหม่)</span>{/if}
        </div>
        <button type="button" class="tog" title={isOpen(r, i) ? "ซ่อนคำตอบรอบนี้" : "ดูคำตอบรอบนี้"} aria-expanded={isOpen(r, i)}
          onclick={() => (open[r.id] = !isOpen(r, i))}><Icon name={isOpen(r, i) ? "arrowUp" : "arrowDown"} /></button>
      </div>
      {#if long(r.prompt)}
        <button type="button" class="ghost small whole" onclick={() => (whole[r.id] = !whole[r.id])}>
          <Icon name={whole[r.id] ? "chevronUp" : "chevronDown"} /> {whole[r.id] ? "ย่อคำสั่ง" : "ดูคำสั่งทั้งหมด"}</button>
      {/if}
      {#if isOpen(r, i)}
        {#if r.answer}
          <div class="ans"><Markdown text={body(r.answer)} onlink={link} imgsrc={(p) => api.ideaImage(id, p)} /></div>
        {:else if r.note}
          <div class="ans"><Markdown text={r.note} onlink={link} /></div>
        {:else}
          <div class="faint small">{r.done ? "รอบนี้ไม่มีคำตอบเป็นข้อความ" : "AI ยังทำรอบนี้อยู่…"}</div>
        {/if}
        {#if r.cut}
          <!-- the app closed while the AI worked on this round (ISSUE-250) -->
          <div class="cut">
            <b class="small"><Icon name="warning" /> รอบนี้หยุดกลางทาง — แอปปิดไประหว่างที่ AI ทำงาน</b>
            <div class="small">งานที่ทำเสร็จแล้วยังอยู่ในโฟลเดอร์ กดปุ่มนี้เพื่อใส่คำสั่งให้ AI ทำต่อจากเดิม (แก้ได้ก่อนส่ง)</div>
            <button type="button" class="chip" onclick={() => use(`ทำต่อจากรอบก่อนที่หยุดกลางทางเพราะแอปปิด — ดูก่อนว่าทำอะไรเสร็จไปแล้ว (ไฟล์, PROGRESS.md) แล้วทำต่อจนเสร็จ ไม่ต้องเริ่มใหม่${r.prompt ? `\n\nคำสั่งเดิม: ${r.prompt}` : ""}`)}>▶ ใส่คำสั่งให้ทำต่อ</button>
          </div>
        {/if}
        {#if r.problems.length}
          <div class="probs">
            <b class="small"><Icon name="warning" /> เจอปัญหาระหว่างทาง</b>
            <ul>{#each r.problems as p}<li title={p.raw}>{p.text}</li>{/each}</ul>
          </div>
        {/if}
        <div class="meta small faint">
          {#if r.ai}<span title="AI ที่ตอบรอบนี้ (บัญชี · โมเดล)">🤖 {r.ai}{r.tokens > 0 ? ` · ${Math.round(r.tokens / 1000)}k token` : ""}</span>{/if}
          {#if r.steps}<span>ระหว่างทาง {r.steps} ขั้น</span>{/if}
          {#if r.files.length}<span>แก้ไฟล์: {r.files.slice(0, 6).join(", ")}{r.files.length > 6 ? ` +${r.files.length - 6}` : ""}</span>{/if}
          {#if r.says.length}<button type="button" class="ghost small" onclick={() => (along[r.id] = !along[r.id])}>{along[r.id] ? "ซ่อนที่ AI เล่าระหว่างทาง" : `ดูที่ AI เล่าระหว่างทาง (${r.says.length})`}</button>{/if}
          {#if r.imported}<span title="บันทึกก่อนมีหน้านี้: แต่ละข้อความถูกตัดเหลือบรรทัดเดียว ไม่เกิน 600 ตัวอักษร">จากบันทึกเก่า (อาจถูกตัด)</span>{/if}
        </div>
        {#if along[r.id]}
          <ol class="says small">{#each r.says as s}<li>{s}</li>{/each}</ol>
        {/if}
        {#if r.next.length}
          <div class="next">
            <span class="small faint">สั่งต่อ:</span>
            {#each r.next as n}<button type="button" class="chip" onclick={() => use(n)} title="ใส่ในช่องสั่ง AI (แก้ได้ก่อนส่ง)">➡️ {n}</button>{/each}
          </div>
        {/if}
      {:else}
        <div class="pv small faint">{preview(r) || (r.problems.length ? `⚠️ ${r.problems[0].text}` : "")}</div>
      {/if}
    </section>
  {/each}
{/if}

<style>
  .lead { margin: 0 0 10px; }
  .pad { padding: 16px 4px; }
  .day { text-align: center; margin: 14px 0 6px; font-size: 12px; color: var(--text-3); }
  .day span { background: var(--card-2); padding: 2px 10px; border-radius: 999px; }
  .round { border: 1px solid var(--line); border-radius: 10px; padding: 8px 12px; margin: 0 0 10px; background: var(--card); }
  .round.last { border-color: var(--teal); }
  .head { display: flex; align-items: flex-start; gap: 10px; width: 100%; background: none; border: none; padding: 2px 0; text-align: left; color: var(--text); cursor: pointer; font: inherit; }
  .head .t { color: var(--text-3); font-size: 12px; padding-top: 2px; flex: none; }
  .head .q { flex: 1; min-width: 0; display: flex; gap: 6px; font-weight: 600; overflow-wrap: anywhere; }
  .q .me { flex: none; }
  .q .pt { flex: 1; min-width: 0; }
  .q .pt :global(.md > :first-child) { margin-top: 0; }
  .q .pt :global(.md > :last-child) { margin-bottom: 0; }
  .q .pt :global(pre) { font-weight: 400; white-space: pre-wrap; margin: 6px 0; padding: 8px 10px; line-height: 1.45; font-size: 13px; }
  .q .pt.fold { max-height: 7.2em; overflow: hidden; -webkit-mask-image: linear-gradient(to bottom, #000 60%, transparent); mask-image: linear-gradient(to bottom, #000 60%, transparent); }
  .tog { flex: none; background: none; border: 0; padding: 2px 4px; color: var(--text-3); cursor: pointer; }
  .tog:hover { color: var(--teal); }
  .whole { margin: 2px 0 4px 46px; padding: 0 6px; color: var(--teal); }
  .ans { margin: 6px 0 4px; }
  .pv { margin: 2px 0 2px 46px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .probs { background: color-mix(in srgb, var(--amber, #f2b04a) 12%, transparent); border-radius: 8px; padding: 6px 10px; margin: 6px 0; }
  .probs ul { margin: 4px 0 0; padding-left: 18px; }
  .meta { display: flex; flex-wrap: wrap; gap: 4px 14px; align-items: center; margin: 6px 0 2px; }
  .meta .ghost { padding: 0 6px; }
  .says { margin: 4px 0; padding-left: 20px; color: var(--text-2); }
  .says li { margin: 2px 0; white-space: pre-wrap; }
  .next { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin: 8px 0 2px; }
  .chip { border: 1px solid var(--teal); color: var(--teal); background: transparent; border-radius: 999px; padding: 3px 12px; font-size: 13px; cursor: pointer; text-align: left; }
  .chip:hover { background: color-mix(in srgb, var(--teal) 12%, transparent); }
  .cut { border: 1px solid var(--amber); background: var(--amber-bg); border-radius: 8px; padding: 8px 10px; margin: 6px 0; display: flex; flex-direction: column; gap: 6px; align-items: flex-start; }
</style>
