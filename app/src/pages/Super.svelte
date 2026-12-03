<script>
  // Super Autopilot (super_auto.rs, ISSUE-186): the bot keeps making things better on its own with leftover quota.
  // Think → prove → the owner decides. Every card has one line of why and at most two buttons ("Don't make me think").
  import { onMount, onDestroy } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { ask } from "../lib/dialog.svelte.js";
  import Icon from "../components/Icon.svelte";
  import { api } from "../lib/api.js";
  import { toast, refresh, store } from "../lib/store.svelte.js";

  let st = $state(null);
  let busy = $state(0);
  let open = $state({});
  let timer;

  async function load() {
    try { st = await api.superStatus(); } catch (e) { toast(String(e), "err"); }
  }
  onMount(() => { load(); timer = setInterval(load, 15000); });
  onDestroy(() => clearInterval(timer));

  async function set(key, value) {
    await api.setSetting(key, String(value));
    await load();
    refresh();
  }
  function scopeSet(which, v) {
    const ideas = which === "ideas" ? v : st.scope_ideas;
    const neu = which === "new" ? v : st.scope_new;
    set("super_scope", [ideas && "ideas", neu && "new"].filter(Boolean).join(",") || "none");
  }

  // the ideas the owner picked, in priority order (ISSUE-200): only these are scouted
  const pickIds = () => (st?.picks ?? []).map((x) => x.id);
  const savePicks = (ids) => set("super_picks", ids.join(","));
  function addPick(e) {
    const id = +e.currentTarget.value;
    e.currentTarget.value = "";
    if (id) savePicks([...pickIds(), id]);
  }
  function movePick(i, d) {
    const ids = pickIds();
    const j = i + d;
    if (j < 0 || j >= ids.length) return;
    [ids[i], ids[j]] = [ids[j], ids[i]];
    savePicks(ids);
  }
  const dropPick = (id) => savePicks(pickIds().filter((x) => x !== id));

  async function act(p, action) {
    // merging for good removes the card and can no longer be undone from here: say so once (ISSUE-214)
    if (action === "settle" && !(await ask(`รวม “${p.title}” เข้าไอเดียแบบถาวร? โมดูลจะอยู่ในไอเดียตลอดไป การ์ดนี้จะถูกลบออกจากหน้านี้ และจะกดถอดออกจากที่นี่ไม่ได้อีก`, { title: "รวมถาวร", ok: "รวมถาวร" }))) return;
    busy = p.id;
    try { toast(await api.superAct(p.id, action), "ok", 4000); } catch (e) { toast(String(e), "err", 6000); }
    busy = 0;
    await load();
    refresh();
  }

  const list = $derived(st?.proposals ?? []);
  const COLS = [
    { key: "ideas", label: "ข้อเสนอ", hint: "บอทคิดมาแล้ว รอคุณเลือก", states: ["proposed"] },
    { key: "trying", label: "กำลังทดลอง", hint: "ทำเป็นโมดูลแยก ของจริงยังไม่เปลี่ยน", states: ["approved", "running", "stopped"] },
    { key: "results", label: "ผลลัพธ์", hint: "ประกอบเข้า = รวมเข้าไอเดียเดิมแบบลองใช้ ถอดออกได้จนกว่าจะกดรวมถาวร", states: ["measured", "kept", "unplugged"] },
  ];
  // own class names: "ok" is also the inline-flex "ประกอบแล้ว" badge and squeezed the result into a column (ISSUE-189)
  const RESULT = { works: ["ได้ผล", "r-ok"], partly: ["ได้ผลบางส่วน", "r-warn"], no: ["ไม่ได้ผล", "r-bad"] };
  const SIZE = { S: "งานเล็ก", M: "งานกลาง", L: "งานใหญ่ (ทยอยทำ)" };
  const pct = (v) => `${(+v || 0).toFixed(1)}%`;
</script>

<div class="page-head">
  <h1><Icon name="rocketup" /> Super Autopilot <span class="beta" title="ใช้งานได้แล้ว แต่ยังมีรายละเอียดที่กำลังปรับ">BETA</span>
    {#if st?.on}
      <!-- a short break, separate from turning the mode off: everything set stays as it is (ISSUE-202) -->
      <button class="pause small" class:primary={st.paused} onclick={() => set("super_paused", st.paused ? "0" : "1")}
        title={st.paused ? "ให้บอทกลับมาทำ Super Autopilot ต่อ" : "หยุดเริ่มงานใหม่ชั่วคราว รอบที่กำลังทำอยู่จะทำจนจบ การตั้งค่าและข้อเสนอยังอยู่ครบ"}>
        <Icon name={st.paused ? "play" : "pause"} /> {st.paused ? "ทำต่อ" : "พักชั่วคราว"}
      </button>
    {/if}
  </h1>
  {#if st?.on && st.paused}<p class="paused-note small">⏸ พักอยู่ — บอทจะไม่เริ่มสำรวจหรือทดลองใหม่จนกว่าจะกด “ทำต่อ” (ข้อเสนอที่รออยู่ยังกดได้ตามปกติ)</p>{/if}
  <p class="muted">เปิดคอมฯ ทิ้งไว้ บอทจะค่อยๆ ทำไอเดียที่คุณเลือกให้ดีขึ้นทีละนิด — สำรวจตลาดและของที่มีอยู่ เสนอสิ่งที่คุ้มค่า ทดลองเป็นชิ้นแยก วัดผล แล้วให้คุณเลือกประกอบเข้าหรือทิ้ง ใช้เฉพาะโควต้าที่เหลือจากงานของคุณ</p>
</div>

{#if !st}
  <p class="faint">กำลังโหลด…</p>
{:else}
  <div class="card setup">
    <label class="row big">
      <input type="checkbox" checked={st.on} onchange={(e) => set("super_on", e.currentTarget.checked ? "1" : "0")} />
      <span class="grow"><b>อนุญาตให้บอททำโหมดนี้</b><br /><span class="muted small">ทำงานเฉพาะตอนไม่มีไอเดียของคุณรอคิวและอยู่นอกเวลาที่คุณใช้งาน ไม่แย่งงานประจำวัน</span></span>
    </label>
    {#if st.on}
      <div class="opts small">
        <label><input type="checkbox" checked={st.scope_ideas} onchange={(e) => scopeSet("ideas", e.currentTarget.checked)} /> ปรับปรุงไอเดียที่คุณเลือก (เรียงตามลำดับความสำคัญ)</label>
        {#if st.scope_ideas}
          <div class="picks">
            {#each st.picks ?? [] as p, i (p.id)}
              <div class="pick">
                <span class="prio">{i + 1}</span>
                <span class="grow ptitle" title={p.title}>#{p.id} {p.title}</span>
                <button class="ghost tiny" disabled={i === 0} title="สำคัญขึ้น" onclick={() => movePick(i, -1)}><Icon name="chevronUp" /></button>
                <button class="ghost tiny" disabled={i === st.picks.length - 1} title="สำคัญลง" onclick={() => movePick(i, 1)}><Icon name="chevronDown" /></button>
                <button class="ghost tiny" title="เอาออก" onclick={() => dropPick(p.id)}><Icon name="close" /></button>
              </div>
            {:else}
              <p class="faint">ยังไม่ได้เลือก — บอทจะไม่สำรวจไอเดียเดิมจนกว่าคุณจะเลือก</p>
            {/each}
            {#if st.candidates?.length}
              <select class="add" onchange={addPick}>
                <option value="">+ เลือกไอเดียเพิ่ม…</option>
                {#each st.candidates as c (c.id)}<option value={c.id}>#{c.id} {c.title}</option>{/each}
              </select>
            {/if}
          </div>
        {/if}
        <label><input type="checkbox" checked={st.scope_new} onchange={(e) => scopeSet("new", e.currentTarget.checked)} /> หาไอเดียใหม่ให้ (คุณกดรับเองเท่านั้น)</label>
        <label><input type="checkbox" checked={st.auto_small} onchange={(e) => set("super_auto_small", e.currentTarget.checked ? "1" : "0")} />
          ลองงานเล็กเองได้ ไม่ต้องรอกด (ไม่เกิน <input class="num" type="number" min="0.2" max="10" step="0.1" value={st.auto_pct} onchange={(e) => set("super_auto_pct", e.currentTarget.value)} />% ต่อชิ้น)</label>
        <label>ใช้ได้วันละ <input class="num" type="number" min="5" max="100" step="5" value={st.daily_pct} onchange={(e) => set("super_daily_pct", e.currentTarget.value)} />% ของโควต้าที่บอทใช้ได้วันนี้
          <span class="faint">· วันนี้ใช้ไป {pct(st.spent_today)} เหลือ {pct(st.left_today)}</span></label>
      </div>
    {/if}
  </div>

  {#if st.on || list.length}
    <div class="cols">
      {#each COLS as col (col.key)}
        {@const cards = list.filter((p) => col.states.includes(p.state)).sort((a, b) => (col.key === "ideas" ? b.score - a.score : b.updated - a.updated))}
        <section class="col">
          <h3>{col.label} <span class="faint small">({cards.length})</span></h3>
          <p class="faint small hint">{col.hint}</p>
          {#each cards as p (p.id)}
            <article class="sc" class:kept={p.state === "kept"}>
              <div class="tags small">
                {#if p.kind === "new"}<span class="tag new">ไอเดียใหม่</span>{:else}<button class="tag link-tag" title={p.state === "kept" ? "เปิดไอเดีย — โมดูลนี้ประกอบอยู่แล้ว ลองเล่นได้เลย" : "เปิดไอเดีย (ฉบับที่ยังไม่มีโมดูลนี้ — กดประกอบเข้าก่อนถึงจะลองเล่นได้ ถอดออกได้)"} onclick={() => (store.openIdea = p.idea_id)}>#{p.idea_id} {p.idea_title ?? ""} <Icon name="arrowRight" /></button>{/if}
                <span class="tag faint">{SIZE[p.size] ?? p.size} · ~{pct(p.est_pct)}</span>
                {#if p.auto}<span class="tag faint" title="งานเล็กที่คุณอนุญาตให้ลองเองได้">ลองเอง</span>{/if}
              </div>
              <b class="title">{p.title}</b>
              <p class="why small">{p.why}</p>
              {#if p.state === "measured" || p.state === "kept" || p.state === "unplugged"}
                {#if p.result}<p class="small res {RESULT[p.result]?.[1]}" class:open={open[p.id]}><b>{RESULT[p.result]?.[0] ?? p.result}</b> — {p.result_note}</p>{/if}
              {/if}
              {#if p.state === "running"}<p class="small run"><Icon name="hourglass" /> ทดลองอยู่ รอบที่ {p.steps}{p.result_note ? ` — ${p.result_note}` : ""}</p>{/if}
              {#if p.state === "approved"}<p class="small faint">รอคิว — ทำเมื่อมีโควต้าเหลือ</p>{/if}
              {#if p.state === "stopped"}<p class="small res r-warn"><Icon name="warning" /> หยุดกลางทาง{p.result_note ? ` (${p.result_note})` : ""} — กด “ทำใหม่” แล้วบอทจะทำต่อจากที่ค้างไว้</p>{/if}
              <button class="ghost small more" onclick={() => (open[p.id] = !open[p.id])}><Icon name={open[p.id] ? "chevronUp" : "chevronDown"} /> {open[p.id] ? "ซ่อน" : "รายละเอียด"}</button>
              {#if open[p.id]}
                <dl class="small">
                  {#if p.market}<dt>ตลาด</dt><dd>{p.market}</dd>{/if}
                  {#if p.fit}<dt>ต่อยอดจาก</dt><dd>{p.fit}</dd>{/if}
                  {#if p.change}<dt>จะเปลี่ยน</dt><dd>{p.change}</dd>{/if}
                  {#if p.metric}<dt>วัดผล</dt><dd>{p.metric}{p.pass_rule ? ` · ผ่านเมื่อ ${p.pass_rule}` : ""}</dd>{/if}
                  {#if p.sources?.length}<dt>แหล่งที่มา</dt><dd>{#each p.sources as u}<button class="link" onclick={() => openUrl(u)}>{u}</button>{/each}</dd>{/if}
                  {#if p.branch}<dt>branch</dt><dd><code>{p.branch}</code></dd>{/if}
                </dl>
              {/if}
              <div class="acts">
                {#if p.state === "proposed" && p.kind === "new"}
                  <button class="primary small" disabled={busy === p.id} onclick={() => act(p, "accept_new")}><Icon name="plus" /> จดเป็นไอเดีย</button>
                  <button class="small" disabled={busy === p.id} onclick={() => act(p, "reject")}>ไม่เอา</button>
                {:else if p.state === "proposed"}
                  <button class="primary small" disabled={busy === p.id} onclick={() => act(p, "approve")}><Icon name="play" /> ลอง</button>
                  <button class="small" disabled={busy === p.id} onclick={() => act(p, "reject")}>ไม่เอา</button>
                {:else if p.state === "approved"}
                  <button class="small" disabled={busy === p.id} onclick={() => act(p, "reject")}>ยกเลิก</button>
                {:else if p.state === "running"}
                  <button class="small" disabled={busy === p.id || store.state?.current?.stage === "super-trial"} onclick={() => act(p, "drop")}>ทิ้ง</button>
                {:else if p.state === "stopped"}
                  <button class="primary small" disabled={busy === p.id} title="ให้บอททดลองข้อนี้อีกครั้ง ต่อจากงานที่ทำค้างไว้" onclick={() => act(p, "retry")}><Icon name="refresh" /> ทำใหม่</button>
                  <button class="small" disabled={busy === p.id} onclick={() => act(p, "drop")}>ทิ้ง</button>
                {:else if p.state === "measured"}
                  <button class="primary small" disabled={busy === p.id} title="รวมโมดูลเข้าไอเดียเดิมแบบลองใช้ — ถอดออกได้จนกว่าจะกดรวมถาวร" onclick={() => act(p, "keep")}><Icon name="check" /> ประกอบเข้า</button>
                  <button class="small" disabled={busy === p.id} onclick={() => act(p, "drop")}>ทิ้ง</button>
                {:else if p.state === "kept" && p.kind === "improve"}
                  <span class="ok small" title="อยู่ในไอเดียแล้ว ลองใช้ดูว่าติดปัญหาอะไรไหม"><Icon name="checkCircle" /> ประกอบแล้ว · ลองใช้อยู่</span>
                  <button class="primary small" onclick={() => (store.openIdea = p.idea_id)}><Icon name="play" /> เปิดลองเล่น</button>
                  <button class="small" disabled={busy === p.id} title="ใช้ดีแล้ว: รวมเข้าไอเดียตลอดไป ลบการ์ดและ branch ทดลอง (ถอดออกจากหน้านี้ไม่ได้อีก)" onclick={() => act(p, "settle")}>รวมถาวร</button>
                  <button class="small" disabled={busy === p.id} onclick={() => act(p, "unplug")}>ถอดออก</button>
                {:else if p.state === "unplugged"}
                  <span class="faint small">ถอดออกแล้ว</span>
                  <button class="small" disabled={busy === p.id} onclick={() => act(p, "replug")}>ใส่กลับ</button>
                  <button class="small ghost" disabled={busy === p.id} onclick={() => act(p, "drop")}>ทิ้ง</button>
                {/if}
              </div>
            </article>
          {:else}
            <p class="faint small empty">{col.key === "ideas" ? (st.on ? "ยังไม่มี — บอทจะสำรวจเมื่อมีโควต้าเหลือ" : "เปิดโหมดด้านบนเพื่อเริ่ม") : "—"}</p>
          {/each}
        </section>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .link-tag { cursor: pointer; display: inline-flex; align-items: center; gap: 4px; font: inherit; }
  .link-tag:hover { border-color: var(--accent); color: var(--accent); }
  .page-head h1 { display: flex; align-items: center; gap: 8px; margin-bottom: 4px; }
  .setup .big { gap: 10px; align-items: flex-start; }
  .setup .big input { margin-top: 4px; }
  .opts { display: flex; flex-direction: column; gap: 6px; margin: 10px 0 0 26px; }
  .opts label { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .num { width: 64px; padding: 2px 6px; }
  .cols { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 14px; margin-top: 14px; }
  @media (max-width: 900px) { .cols { grid-template-columns: 1fr; } }
  .col h3 { margin: 0; }
  .hint { margin: 2px 0 8px; }
  .sc { background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 10px 12px; margin-bottom: 10px; display: flex; flex-direction: column; gap: 6px; }
  .sc.kept { border-color: var(--teal); }
  .tags { display: flex; flex-wrap: wrap; gap: 4px; }
  .tag { border: 1px solid var(--line); border-radius: 999px; padding: 0 8px; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag.new { color: var(--teal); border-color: var(--teal); }
  .title { line-height: 1.35; }
  .why { margin: 0; color: var(--text-2); overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  /* the result: a coloured word, then the note as normal text (3 lines, the rest under รายละเอียด) */
  .res { margin: 0; color: var(--text-2); display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; }
  .res.open { display: block; }
  .res.r-ok b { color: var(--teal); }
  .res.r-warn b { color: var(--amber); }
  .res.r-bad b { color: var(--red); }
  .run { margin: 0; color: var(--teal); }
  .more { align-self: flex-start; padding: 2px 6px; }
  dl { margin: 0; display: grid; grid-template-columns: auto 1fr; gap: 4px 10px; }
  dt { color: var(--text-3); }
  dd { margin: 0; overflow-wrap: anywhere; }
  .link { background: none; border: none; padding: 0; color: var(--teal); text-align: left; cursor: pointer; display: block; overflow-wrap: anywhere; }
  .acts { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
  .ok { color: var(--teal); display: inline-flex; gap: 4px; align-items: center; }
  .empty { padding: 8px 0; }
  .pause { margin-left: auto; font-size: 13px; }
  .paused-note { margin: 0 0 6px; color: var(--amber); }
  .beta { font-size: 11px; font-weight: 700; letter-spacing: 0.06em; color: var(--amber); border: 1px solid var(--amber); border-radius: 999px; padding: 1px 7px; }
  .picks { display: flex; flex-direction: column; gap: 4px; margin: 2px 0 6px 22px; max-width: 560px; }
  .pick { display: flex; align-items: center; gap: 6px; background: var(--card); border: 1px solid var(--line); border-radius: 8px; padding: 3px 6px; }
  .prio { min-width: 20px; height: 20px; border-radius: 999px; background: var(--teal); color: var(--bg, #000); font-weight: 700; display: inline-flex; align-items: center; justify-content: center; font-size: 11px; }
  .ptitle { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tiny { padding: 1px 4px; }
  .add { align-self: flex-start; max-width: 100%; }
</style>
