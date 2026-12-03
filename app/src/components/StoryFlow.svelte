<script>
  // The storyboard view of a story video (ISSUE-262): the concept, one card per shot, the whole script in order with
  // who speaks in which voice, and the result with its check sheet — then "approve" or "change this" in one line.
  import Icon from "./Icon.svelte";
  import Markdown from "./Markdown.svelte";
  import StepBar from "./StepBar.svelte";
  import { api, fileSrc } from "../lib/api.js";
  import { store, toast, refresh } from "../lib/store.svelte.js";

  let { id, onclose = () => {} } = $props();
  let v = $state(null);
  let err = $state("");
  let fix = $state("");
  let busy = $state(false);
  let showRaw = $state(false);
  let big = $state(null);

  async function load() {
    try {
      v = await api.filmFlow(id);
      err = "";
    } catch (e) {
      err = String(e);
    }
  }
  // the job moves on (the bot finished a step, the render ended): read it again
  $effect(() => {
    store.ideas;
    id;
    load();
  });

  // ISSUE-279: the shot stills are drawn in the background — look again until every shot has its picture
  $effect(() => {
    if (!v?.has_scene || !(v.shots ?? []).some((s) => !s.pic)) return;
    const t = setTimeout(load, 4000);
    return () => clearTimeout(t);
  });

  const step = $derived(v?.stage?.step ?? 0);
  const waiting = $derived(!!v?.stage?.waiting);
  const script = $derived((v?.shots ?? []).filter((s) => s.line));
  const sec = (t) => `${Math.floor(t / 60)}:${String(Math.round(t % 60)).padStart(2, "0")}`;

  async function approve() {
    busy = true;
    try {
      toast(await api.filmApprove(id), "ok", 5000);
      refresh();
      load();
    } catch (e) {
      toast(String(e), "err", 6000);
    } finally {
      busy = false;
    }
  }
  async function change() {
    if (!fix.trim()) return;
    busy = true;
    try {
      toast(await api.filmChange(id, fix.trim()), "ok", 5000);
      fix = "";
      refresh();
      load();
    } catch (e) {
      toast(String(e), "err", 6000);
    } finally {
      busy = false;
    }
  }
  async function setAuto(e) {
    const on = e.currentTarget.checked;
    try {
      await api.filmAuto(on);
      toast(on ? "เปิดอนุมัติอัตโนมัติแล้ว — งานถัดไปบอททำต่อจนเสร็จโดยไม่รอ" : "ปิดอนุมัติอัตโนมัติแล้ว — บอทจะรอให้ดูทุกขั้น", "ok", 4000);
      load();
    } catch (er) {
      toast(String(er), "err");
    }
  }
  function onkey(e) {
    if (e.key === "Escape") {
      if (big) big = null;
      else onclose();
    }
  }
</script>

<svelte:window onkeydown={onkey} />

<div class="sf" role="dialog" aria-modal="true" aria-label="สตอรี่บอร์ด">
  <button class="shade" aria-label="ปิด" onclick={onclose}></button>
  <div class="box">
    <div class="top row">
      <div class="grow">
        <h2><Icon name="film" /> สตอรี่บอร์ด #{id} {v?.title ?? ""}</h2>
        {#if v?.label}<div class="small faint">แบบ {v.label}{v.seconds ? ` · ${v.shots.length} ช็อต ≈ ${Math.round(v.seconds)} วินาที` : ""}</div>{/if}
      </div>
      <button class="ghost" onclick={onclose} aria-label="ปิด"><Icon name="close" /></button>
    </div>
    {#if v}<StepBar flow={v.stage} />{/if}

    {#if err}
      <p class="err small">{err}</p>
    {:else if !v}
      <p class="muted">กำลังโหลด…</p>
    {:else}
      <div class="scroll">
        {#if step === 5 && v.video}
          <section>
            <h3><Icon name="play" /> ผลงาน</h3>
            <!-- svelte-ignore a11y_media_has_caption -->
            <video class="vid" src={fileSrc(v.video)} controls preload="metadata"></video>
            {#if v.check}
              <div class="small muted">ภาพตรวจ: ภาพท้ายของทุกช็อตแบบไม่มีตัวหนังสือ — ดูว่าภาพเล่าเรื่องเองได้ไหม</div>
              <img class="check" src={fileSrc(v.check)} alt="ภาพตรวจทุกช็อต" />
            {/if}
            {#if v.render_note}<div class="small note">ข้อสังเกต: {v.render_note}</div>{/if}
          </section>
        {/if}
        {#if v.stage?.error || v.error}<p class="err small">ทำวิดีโอไม่สำเร็จ: {v.stage?.error || v.error} — พิมพ์ด้านล่างให้บอทแก้</p>{/if}

        <section>
          <h3><Icon name="bulb" /> 1. เรื่องย่อ</h3>
          {#if v.message}<p class="msg">“{v.message}”</p>{/if}
          {#if v.concept}
            <div class="md"><Markdown text={v.concept} /></div>
          {:else}
            <p class="muted small">บอทยังไม่ได้เขียนเรื่องย่อ</p>
          {/if}
        </section>

        {#if v.has_scene}
          <section>
            <h3><Icon name="users" /> ตัวละครและเสียง</h3>
            <div class="cast">
              {#each v.cast as c (c.key)}
                <span class="chip">{c.name}{c.species ? ` (${c.species})` : ""}{c.voice ? ` · ${c.voice}` : ""}</span>
              {/each}
            </div>
          </section>

          <section>
            <h3><Icon name="layers" /> 2. สตอรี่บอร์ด — ทีละช็อต</h3>
            <div class="shots">
              {#each v.shots as s (s.n)}
                <div class="shot card">
                  {#if s.pic}
                    <button class="pic" title="ดูภาพใหญ่" onclick={() => (big = s.pic)}><img src={fileSrc(s.pic)} alt="ภาพช็อต {s.n}" loading="lazy" /></button>
                  {:else if v.has_scene}
                    <div class="pic wait small faint">กำลังวาดภาพช็อต…</div>
                  {/if}
                  <div class="row sh"><b>ช็อต {s.n}</b><span class="faint small">{sec(s.at)} · {s.dur} วิ{s.place ? ` · ${s.place}` : ""}{s.cam ? ` · กล้อง ${s.cam}` : ""}</span></div>
                  {#if s.see}<div><span class="k">เห็น</span> {s.see}</div>{/if}
                  {#each s.actors as a}
                    <div class="small"><span class="k">ตัวละคร</span> <b>{a.name}</b>{a.where ? ` อยู่${a.where}` : ""}{a.does ? ` · ${a.does}` : ""}{a.face ? ` · หน้า ${a.face}` : ""}</div>
                  {/each}
                  {#if s.props.length}<div class="small"><span class="k">ของ</span> {s.props.join(", ")}</div>{/if}
                  {#if s.caption || s.big}<div class="small"><span class="k">ตัวหนังสือ</span> {[s.caption, s.big].filter(Boolean).join(" · ")}</div>{/if}
                  {#if s.sounds.length}<div class="small"><span class="k">เสียง</span> {s.sounds.join(", ")}</div>{/if}
                  {#if s.line}<div class="line"><span class="who">{s.who}{s.voice ? ` (${s.voice})` : ""}:</span> {s.line}</div>{/if}
                  {#if s.result}<div class="small faint">ผล: {s.result}</div>{/if}
                </div>
              {/each}
            </div>
          </section>

          <section>
            <h3><Icon name="megaphone" /> บทพูดทั้งเรื่อง (ตามลำดับ)</h3>
            <ol class="script">
              {#each script as s (s.n)}
                <li><span class="faint small">ช็อต {s.n}</span> <span class="who">{s.who}{s.voice ? ` · ${s.voice}` : ""}</span> — {s.line}</li>
              {/each}
            </ol>
          </section>
        {:else if step >= 2}
          <p class="muted small">บอทกำลังเขียนสตอรี่บอร์ดและบทพูด — เสร็จแล้วจะขึ้นที่นี่</p>
        {/if}

        {#if v.storyboard}
          <button class="ghost small" onclick={() => (showRaw = !showRaw)}><Icon name={showRaw ? "chevronUp" : "chevronDown"} /> ตารางสตอรี่บอร์ดที่บอทเขียน</button>
          {#if showRaw}<div class="md"><Markdown text={v.storyboard} /></div>{/if}
        {/if}

        {#if v.notes?.length}
          <section>
            <h3><Icon name="pencil" /> ที่เคยขอแก้</h3>
            <ul class="small">{#each v.notes as n}<li>{n.text}</li>{/each}</ul>
          </section>
        {/if}
      </div>

      <div class="act">
        {#if waiting && step === 1}
          <div class="small">อ่านเรื่องย่อแล้ว ถ้าใช้ได้ กดอนุมัติ บอทจะเขียนสตอรี่บอร์ดและบทพูดต่อ</div>
        {:else if waiting && step === 3}
          <div class="small">อ่านสตอรี่บอร์ดและบทพูดแล้ว ถ้าใช้ได้ กดอนุมัติ แอปจะทำวิดีโอให้เลย (ไม่ใช้ AI)</div>
        {:else if step === 4}
          <div class="small muted">กำลังทำวิดีโอ…</div>
        {:else if !waiting && step < 5}
          <div class="small muted">บอทกำลังทำขั้นนี้ — เสร็จแล้วจะหยุดรอให้คุณดู</div>
        {/if}
        <div class="row wrap">
          {#if waiting && (step === 1 || step === 3)}
            <button class="primary" disabled={busy} onclick={approve}><Icon name="check" /> {step === 1 ? "อนุมัติเรื่องย่อ" : "อนุมัติ ทำวิดีโอเลย"}</button>
          {/if}
          <input class="grow" placeholder={step === 5 ? "อยากแก้อะไรในวิดีโอ เช่น ให้กระต่ายหลับนานขึ้น" : "ขอแก้อะไร พิมพ์สั้นๆ เช่น ตอนจบให้เต่ายิ้ม"} bind:value={fix}
            onkeydown={(e) => e.key === "Enter" && change()} disabled={busy} />
          <button disabled={busy || !fix.trim()} onclick={change}><Icon name="pencil" /> ขอแก้</button>
        </div>
        <label class="small faint auto"><input type="checkbox" checked={!!v.stage?.auto} onchange={setAuto} /> อนุมัติอัตโนมัติ (บอทไม่หยุดรอ ทำจนเสร็จเลย — ใช้กับทุกงานวิดีโอเล่าเรื่อง)</label>
      </div>
    {/if}
  </div>
  {#if big}
    <button class="bigpic" title="ปิดภาพ" onclick={() => (big = null)}><img src={fileSrc(big)} alt="ภาพช็อตขนาดใหญ่" /></button>
  {/if}
</div>

<style>
  .sf { position: fixed; inset: 0; z-index: 400; display: flex; align-items: center; justify-content: center; }
  .shade { position: absolute; inset: 0; background: rgba(0, 0, 0, 0.7); border: none; border-radius: 0; padding: 0; cursor: default; }
  .box { position: relative; width: min(980px, 94vw); max-height: 94vh; display: flex; flex-direction: column; gap: 10px; background: var(--bg-2); border: 1px solid var(--line); border-radius: 14px; padding: 14px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.55); }
  .top { align-items: flex-start; gap: 8px; }
  h2 { margin: 0; font-size: 18px; }
  h3 { margin: 0 0 6px; font-size: 14px; display: flex; align-items: center; gap: 6px; }
  .scroll { overflow: auto; min-height: 0; flex: 1; display: flex; flex-direction: column; gap: 14px; padding-right: 4px; }
  .msg { margin: 0 0 6px; font-weight: 600; }
  .md { border: 1px solid var(--line); border-radius: 10px; padding: 8px 12px; background: var(--card); }
  .cast { display: flex; flex-wrap: wrap; gap: 6px; }
  .shots { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 8px; }
  .shot { display: flex; flex-direction: column; gap: 4px; padding: 10px; }
  .sh { justify-content: space-between; gap: 6px; }
  .k { display: inline-block; min-width: 52px; color: var(--muted, #888); font-size: 12px; }
  .line { margin-top: 2px; padding: 6px 8px; border-radius: 8px; background: var(--bg); }
  .who { font-weight: 600; }
  .script { margin: 0; padding-left: 22px; display: flex; flex-direction: column; gap: 4px; }
  .vid { width: 100%; max-height: 60vh; background: #000; border-radius: 10px; }
  .pic { display: block; padding: 0; border: 1px solid var(--line); border-radius: 8px; overflow: hidden; background: #000; aspect-ratio: 9 / 16; max-height: 300px; width: auto; align-self: center; cursor: zoom-in; }
  .pic img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .pic.wait { display: grid; place-items: center; background: var(--bg); cursor: default; height: 160px; aspect-ratio: auto; width: 100%; }
  .bigpic { position: fixed; inset: 0; z-index: 50; background: rgba(0, 0, 0, .82); display: grid; place-items: center; border: 0; padding: 16px; cursor: zoom-out; }
  .bigpic img { max-height: 92vh; max-width: 100%; border-radius: 10px; }
  .check { width: 100%; border-radius: 10px; border: 1px solid var(--line); }
  .note { color: var(--amber, #f59e0b); }
  .err { color: var(--red, #ef4444); }
  .act { border-top: 1px solid var(--line); padding-top: 10px; display: flex; flex-direction: column; gap: 6px; }
  .act input:not([type="checkbox"]) { min-width: 200px; }
  .auto { display: flex; align-items: center; gap: 6px; }
</style>
