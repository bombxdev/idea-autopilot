<script>
  // Making pictures and video for ideas (media.rs, ISSUE-183): the app makes the picture for every AI with the
  // owner's providers in order (free first); keys stay in the app. Video is made with code (ffmpeg / Manim).
  import Icon from "./Icon.svelte";
  import { onMount } from "svelte";
  import { api } from "../lib/api.js";
  import { toast } from "../lib/store.svelte.js";

  let st = $state(null);
  let keys = $state({});
  let cf = $state("");
  let prompt = $state("a cozy coffee shop logo, flat vector, warm colours");
  let testing = $state(false);
  let result = $state(null);

  async function load() {
    try {
      st = await api.mediaStatus();
      cf = st.cf_account ?? "";
    } catch (e) { toast(String(e), "err"); }
  }
  onMount(load);

  async function setOn(v) {
    await api.setSetting("media_on", v ? "1" : "0");
    load();
  }

  async function setVoice(v) {
    await api.setSetting("media_voice", v);
    load();
  }

  async function saveOrder(list) {
    await api.setSetting("media_order", list.map((p) => p.id).join(","));
    await api.setSetting("media_off", list.filter((p) => !p.enabled).map((p) => p.id).join(","));
    load();
  }

  function move(i, d) {
    const list = [...st.providers];
    const j = i + d;
    if (j < 0 || j >= list.length) return;
    [list[i], list[j]] = [list[j], list[i]];
    saveOrder(list);
  }

  function toggle(i) {
    const list = st.providers.map((p, k) => (k === i ? { ...p, enabled: !p.enabled } : p));
    saveOrder(list);
  }

  async function saveKey(id) {
    try {
      if (id === "cloudflare") await api.setSetting("media_cf_account", cf.trim());
      await api.mediaKey(id, keys[id] ?? "");
      keys[id] = "";
      toast("บันทึกแล้ว");
      load();
    } catch (e) { toast(String(e), "err"); }
  }

  async function test() {
    testing = true;
    result = null;
    try { result = await api.mediaTest(prompt); } catch (e) { toast(String(e), "err"); }
    testing = false;
  }
</script>

<div class="card">
  <h2><Icon name="image" /> สร้างภาพและวิดีโอ</h2>
  <p class="muted small">
    ให้ AI ทุกตัว (Claude, Codex, Gemini, …) สร้างภาพจริงให้ไอเดียได้ — แอปเป็นคนสร้างให้ด้วยบริการที่คุณเลือก เรียงตามลำดับด้านล่าง
    (ตัวแรกใช้ไม่ได้ก็ลองตัวถัดไป) ภาพเก็บในโฟลเดอร์ <code>media/</code> ของไอเดีย · วิดีโอให้ AI ทำด้วยการเขียนโค้ด (ffmpeg / Manim) ฟรีทั้งหมด
    · บริการที่เสียเงิน (fal.ai, Veo, Kling, Seedance) จะตามมาทีหลัง
  </p>

  {#if !st}
    <p class="muted small">กำลังตรวจ…</p>
  {:else}
    <label class="row field">
      <input type="checkbox" checked={st.on} onchange={(e) => setOn(e.currentTarget.checked)} />
      <span class="grow">เปิดให้ AI สร้างภาพได้ <span class="muted small">(เพิ่มเครื่องมือ <code>generate_image</code> และคำสั่ง <code>ia gen-image</code> ให้ทุกรอบและทุกแชต)</span></span>
    </label>

    {#each st.providers as p, i (p.id)}
      <div class="prov" class:dim={!p.enabled}>
        <div class="row field">
          <input type="checkbox" checked={p.enabled} onchange={() => toggle(i)} title="ใช้ตัวนี้" />
          <span class="grow"><b>{i + 1}. {p.label}</b><br /><span class="muted small">{p.note}</span></span>
          {#if p.ready}<span class="ok"><Icon name="checkCircle" /> พร้อม</span>{:else}<span class="faint small">{p.why}</span>{/if}
          <button class="ghost small" disabled={i === 0} onclick={() => move(i, -1)} title="เลื่อนขึ้น"><Icon name="chevronUp" /></button>
          <button class="ghost small" disabled={i === st.providers.length - 1} onclick={() => move(i, 1)} title="เลื่อนลง"><Icon name="chevronDown" /></button>
        </div>
        {#if p.id === "cloudflare" || p.id === "pollinations"}
          <div class="row keys">
            {#if p.id === "cloudflare"}<input class="grow" placeholder="Account ID" bind:value={cf} />{/if}
            <input class="grow" type="password" autocomplete="off" placeholder={p.has_key ? "มี key แล้ว — ใส่ใหม่เพื่อเปลี่ยน (ว่าง = ลบ)" : p.id === "pollinations" ? "key (ไม่บังคับ)" : "API token"} bind:value={keys[p.id]} />
            <button class="small" onclick={() => saveKey(p.id)}>บันทึก</button>
          </div>
        {/if}
      </div>
    {/each}

    <div class="row keys">
      <input class="grow" bind:value={prompt} placeholder="อยากได้ภาพอะไร (ภาษาอังกฤษได้ผลดีกว่า)" />
      <button class="primary small" disabled={testing || !prompt.trim()} onclick={test}><Icon name="sparkle" /> {testing ? "กำลังสร้าง…" : "ลองสร้างภาพ"}</button>
    </div>
    {#if result}
      <div class="result small">
        {#if result.preview}<img src={result.preview} alt="ภาพทดสอบ" />{/if}
        <span class="muted">สร้างโดย {result.provider} · {Math.round(result.seconds ?? 0)} วินาที</span>
      </div>
    {/if}

    <label class="row field">
      <span>เสียงพากย์ไทยในวิดีโอการ์ตูน</span>
      <select value={st.voice || ""} onchange={(e) => setVoice(e.currentTarget.value)}>
        <option value="">เสียงผู้หญิง (Premwadee)</option>
        <option value="male">เสียงผู้ชาย (Niwat)</option>
        <option value="off">ไม่ใส่เสียงพากย์</option>
      </select>
    </label>
    <p class="faint small">
      {#if st.voice_status?.ready}<span class="ok">✓ พร้อม</span>{:else}{st.voice_status?.why ?? ""}{/if}
      · อ่านบทด้วยเสียงของ Microsoft ผ่าน edge-tts (ฟรี ต้องต่อเน็ต — ส่งเฉพาะบทพูดออกไป) · คนที่สองในเรื่องได้อีกเสียงอัตโนมัติ · ซับขึ้นตามคำที่พูด
    </p>

    <p class="faint small">
      วิดีโอ: {#if st.ffmpeg}มี ffmpeg แล้ว AI ใช้ทำคลิปสไลด์/ข้อความได้{:else}ติดตั้ง ffmpeg ในการ์ด “ให้ AI เข้าใจวิดีโอและเสียง” ด้านบนก่อน{/if}
      · key เก็บในเครื่องนี้ (<code>data/media/</code>) AI ไม่เห็น key
    </p>
  {/if}
</div>

<style>
  .ok { color: var(--teal); white-space: nowrap; font-size: 13px; }
  .field { gap: 10px; align-items: center; }
  .prov { border-top: 1px solid var(--line, rgba(127, 127, 127, 0.2)); padding: 8px 0; }
  .prov.dim { opacity: 0.55; }
  .keys { gap: 8px; margin: 6px 0 0 28px; flex-wrap: wrap; }
  .keys input { min-width: 160px; }
  .result { display: flex; flex-direction: column; gap: 6px; margin: 8px 0; }
  .result img { max-width: 320px; border-radius: 8px; }
</style>
