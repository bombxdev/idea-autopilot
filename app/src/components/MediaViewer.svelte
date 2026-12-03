<script>
  // The popup of the gallery (ISSUE-194): a picture full size (← → to step, click to zoom) or a video with
  // play / pause / stop, a seek bar, sound and full screen. Files are streamed by the asset protocol, so a long video
  // plays and seeks without loading it whole.
  import Icon from "./Icon.svelte";
  import { fmtDate, fmtTime, fmtDateTime } from "../lib/datefmt.svelte.js";
  import JsonView from "./JsonView.svelte";
  import { api, fileSrc, picTokens } from "../lib/api.js";
  import { store, toast } from "../lib/store.svelte.js";
  import { ask } from "../lib/dialog.svelte.js";

  /** items: [{ name, kind, path, prompt, provider_label, size, bytes, made, job: { id, title } }] */
  let { items = [], index = $bindable(0), onclose = () => {}, ondeleted = () => {} } = $props();

  const it = $derived(items[index]);
  // a scene written as JSON shows as a folding, coloured tree instead of one long line (ISSUE-227)
  const promptJson = $derived.by(() => {
    const p = (it?.prompt ?? "").trim();
    if (!/^[\[{]/.test(p)) return null;
    try { return JSON.parse(p); } catch { return null; }
  });
  let zoom = $state(false);
  let video = $state();
  let playing = $state(false);
  let time = $state(0);
  let dur = $state(0);
  let muted = $state(false);
  // the player's own loudness, kept for every video (apart from the computer's volume) (ISSUE-223)
  const VOL_KEY = "ia.videoVolume";
  let volume = $state(readVolume());
  function readVolume() {
    try {
      const v = parseFloat(localStorage.getItem(VOL_KEY) ?? "");
      return isFinite(v) ? Math.min(1, Math.max(0, v)) : 1;
    } catch { return 1; }
  }
  function setVolume(e) {
    volume = Number(e.currentTarget.value);
    muted = volume === 0;
    try { localStorage.setItem(VOL_KEY, String(volume)); } catch {}
  }
  let failed = $state(false);
  // how far along, 0–100 %: empty before it starts, full when it ends
  const pct = $derived(dur && isFinite(dur) ? Math.min(100, Math.max(0, (time / dur) * 100)) : 0);

  function go(d) {
    if (!items.length) return;
    index = (index + d + items.length) % items.length;
    zoom = false;
  }
  function toggle() {
    if (!video) return;
    if (video.paused) video.play().catch(() => {});
    else video.pause();
  }
  function stop() {
    if (!video) return;
    video.pause();
    video.currentTime = 0;
  }
  function seek(e) {
    if (video && dur) video.currentTime = Number(e.currentTarget.value);
  }
  function full() {
    (video ?? document.querySelector(".mv .stage"))?.requestFullscreen?.().catch(() => {});
  }
  const mmss = (s) => {
    s = Math.max(0, Math.floor(s || 0));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  };
  const sizeOf = (b) => (b > 1e6 ? `${(b / 1e6).toFixed(1)} MB` : `${Math.round((b || 0) / 1e3)} KB`);
  const when = (t) => (t ? fmtDateTime(t) : "");
  // the real pixel size, read from the file as it loads (the sidecar only says what was asked for: "1024,1024" for
  // a picture that came out 1024 × 1536) (ISSUE-198)
  let dims = $state(null);
  const gcd = (a, b) => (b ? gcd(b, a % b) : a);
  function ratio(w, h) {
    const g = gcd(w, h);
    const [a, b] = [w / g, h / g];
    return a <= 32 && b <= 32 ? `${a}:${b}` : "";
  }
  // one short line of what matters about the file, the name last and quieter
  const facts = $derived.by(() => {
    if (!it) return [];
    const ext = (it.name.split(".").pop() || "").toUpperCase();
    const f = [ext];
    if (dims?.w) {
      const r = ratio(dims.w, dims.h);
      f.push(`${dims.w} × ${dims.h}${r ? ` (${r})` : ""}`);
    }
    if (it.kind === "video" && dur && isFinite(dur)) f.push(mmss(dur));
    f.push(sizeOf(it.bytes));
    if (it.provider_label || it.provider) f.push(it.provider_label || it.provider);
    // which model made it and what it cost in tokens (ISSUE-211)
    if (it.model) f.push(`โมเดล ${it.model}`);
    if (Number(it.tokens) > 0) f.push(`${picTokens(it)} token${it.tokens_note ? ` (${it.tokens_note})` : ""}`);
    else if (it.tokens_note) f.push(`token: ${it.tokens_note}`);
    if (Number(it.cost_usd) > 0) f.push(`$${Number(it.cost_usd).toFixed(3)}`);
    if (it.made) f.push(when(it.made));
    return f.filter(Boolean);
  });

  function key(e) {
    if (e.key === "Escape") onclose();
    else if (e.key === "ArrowRight") go(1);
    else if (e.key === "ArrowLeft") go(-1);
    else if (e.key === " " && it?.kind === "video") {
      e.preventDefault();
      toggle();
    }
  }
  // a swipe on a touch screen steps like the arrows
  let x0 = null;
  function start(e) { x0 = e.touches?.[0]?.clientX ?? null; }
  function end(e) {
    const x1 = e.changedTouches?.[0]?.clientX;
    if (x0 != null && x1 != null && Math.abs(x1 - x0) > 50) go(x1 < x0 ? 1 : -1);
    x0 = null;
  }

  function fix() {
    store.openIdea = it.job.id;
    onclose();
  }
  async function del() {
    if (!(await ask(`ลบไฟล์ “${it.name}”? (ย้ายไปถังขยะของแอป เก็บไว้ 30 วัน)`, { ok: "ลบ", danger: true }))) return;
    try {
      await api.mediaDelete(it.job.id, it.name);
      toast("ลบแล้ว — กู้คืนได้จาก workspace/.deleted ภายใน 30 วัน");
      ondeleted(it);
    } catch (e) {
      toast(String(e), "err");
    }
  }
  // a new item: start from the top, not playing. Keyed on the path itself: the gallery refreshes its list every few
  // seconds with new objects for the same files, which used to reset a playing video (ISSUE-223)
  const path = $derived(it?.path ?? "");
  $effect(() => {
    path;
    playing = false;
    time = 0;
    dur = 0;
    dims = null;
    failed = false;
  });
</script>

<svelte:window onkeydown={key} />

{#if it}
  <div class="mv" role="dialog" aria-modal="true" aria-label={it.name}>
    <button class="shade" aria-label="ปิด" onclick={onclose}></button>
    <div class="box">
      <div class="stage" ontouchstart={start} ontouchend={end}>
        {#if it.kind === "video"}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video bind:this={video} src={fileSrc(it.path)} poster={it.poster ? fileSrc(it.poster) : undefined} bind:currentTime={time} bind:duration={dur} bind:muted bind:volume
            onloadedmetadata={(e) => (dims = { w: e.currentTarget.videoWidth, h: e.currentTarget.videoHeight })}
            onerror={() => (failed = true)}
            onplay={() => (playing = true)} onpause={() => (playing = false)} onended={() => { playing = false; time = dur; }} onclick={toggle} preload="metadata"></video>
          {#if failed}<div class="vmsg">เปิดวิดีโอนี้ไม่ได้ — ลอง “เปิดโฟลเดอร์” แล้วเปิดด้วยโปรแกรมอื่น</div>{/if}
        {:else}
          <button type="button" class="imgbtn" class:zoom onclick={() => (zoom = !zoom)} title={zoom ? "ย่อให้พอดีจอ" : "ขยายเต็มขนาด"}>
            <img src={fileSrc(it.path)} alt={it.prompt || it.name} onload={(e) => (dims = { w: e.currentTarget.naturalWidth, h: e.currentTarget.naturalHeight })} />
          </button>
        {/if}
        {#if items.length > 1}
          <button class="nav prev" onclick={() => go(-1)} aria-label="ก่อนหน้า">‹</button>
          <button class="nav next" onclick={() => go(1)} aria-label="ถัดไป">›</button>
        {/if}
      </div>

      {#if it.kind === "video"}
        <div class="controls">
          <button class="small playbtn" class:primary={!playing} onclick={toggle} title="เล่น / หยุดชั่วคราว (Space)"><Icon name={playing ? "pause" : "play"} /> {playing ? "หยุดชั่วคราว" : time > 0 && time < dur ? "เล่นต่อ" : "เล่น"}</button>
          <button class="small" onclick={stop} title="หยุดและกลับไปต้นคลิป"><Icon name="stop" /> หยุด</button>
          <span class="t">{mmss(time)}</span>
          <input class="seek" type="range" min="0" max={dur && isFinite(dur) ? dur : 1} step="0.01" value={dur ? time : 0} disabled={!dur} oninput={seek} style="--p: {pct}" aria-label="ตำแหน่งในวิดีโอ" />
          <span class="t">{mmss(dur)}</span>
          <button class="small ghost" onclick={() => (muted = !muted)} title={muted ? "เปิดเสียง" : "ปิดเสียง"}>{muted || volume === 0 ? "🔇" : volume < 0.5 ? "🔉" : "🔊"}</button>
          <input class="vol" type="range" min="0" max="1" step="0.05" value={muted ? 0 : volume} oninput={setVolume} style="--p: {(muted ? 0 : volume) * 100}" title="ความดังของวิดีโอ (จำไว้ใช้กับทุกคลิป) {Math.round((muted ? 0 : volume) * 100)}%" aria-label="ความดังของวิดีโอ" />
          <button class="small ghost" onclick={full} title="เต็มจอ"><Icon name="expand" /></button>
        </div>
      {/if}

      <div class="info">
        <div class="row wrap">
          <b class="grow">{it.job?.title || it.name}</b>
          <span class="faint small">{index + 1} / {items.length}</span>
        </div>
        {#if promptJson}<div class="small prompt json"><JsonView value={promptJson} /></div>{:else if it.prompt}<div class="small prompt">{it.prompt}</div>{/if}
        <div class="small faint">
          <span class="facts">{facts.join(" · ")}</span><span class="fname" title={it.name}>{it.name}</span>
        </div>
        <div class="row wrap acts">
          <button class="small" onclick={() => api.openFolder(it.job.id)}><Icon name="folder" /> เปิดโฟลเดอร์</button>
          <button class="small" onclick={fix} title="เปิดงานนี้แล้วสั่ง AI แก้ในช่องแชต"><Icon name="wrench" /> สั่งแก้งานนี้</button>
          <span class="grow"></span>
          <button class="small ghost danger" onclick={del}><Icon name="trash" /> ลบไฟล์</button>
          <button class="small" onclick={onclose}>ปิด (Esc)</button>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .mv { position: fixed; inset: 0; z-index: 400; display: flex; align-items: center; justify-content: center; }
  .shade { position: absolute; inset: 0; background: rgba(0, 0, 0, 0.78); border: none; border-radius: 0; padding: 0; cursor: default; }
  .box { position: relative; width: min(1100px, 94vw); max-height: 94vh; display: flex; flex-direction: column; gap: 8px; overflow: auto; background: var(--bg-2); border: 1px solid var(--line); border-radius: 14px; padding: 12px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.55); }
  .stage { position: relative; flex: 1; min-height: 0; display: flex; align-items: center; justify-content: center; background: #000; border-radius: 10px; overflow: hidden; }
  /* the picture / video gives way to the controls and the info below it, on any window size */
  .stage video { width: 100%; max-height: min(68vh, calc(94vh - 230px)); object-fit: contain; display: block; background: #000; }
  .imgbtn { border: none; padding: 0; background: transparent; cursor: zoom-in; max-height: min(68vh, calc(94vh - 200px)); overflow: auto; display: flex; justify-content: center; }
  .imgbtn img { max-width: 100%; max-height: min(68vh, calc(94vh - 200px)); object-fit: contain; display: block; }
  .imgbtn.zoom { cursor: zoom-out; }
  .imgbtn.zoom img { max-width: none; max-height: none; }
  .nav { position: absolute; top: 50%; transform: translateY(-50%); width: 40px; height: 56px; font-size: 28px; line-height: 1; border-radius: 10px; background: rgba(0, 0, 0, 0.45); color: #fff; border: none; }
  .nav.prev { left: 8px; }
  .nav.next { right: 8px; }
  .controls { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .controls .seek { flex: 1; min-width: 160px; }
  .controls .vol { width: 90px; }
  /* the bar fills as the video plays: empty before, full at the end */
  /* padding 0: the app's input padding kept the thumb 12px short of both ends (ISSUE-229); the fill follows the
     thumb's centre, which travels from 7px to (width - 7px) */
  .controls input[type="range"] { -webkit-appearance: none; appearance: none; height: 6px; padding: 0; border: 0; border-radius: 3px; --at: calc(7px + (100% - 14px) * var(--p) / 100); background: linear-gradient(to right, var(--teal, #2dd4bf) 0 var(--at), rgba(127, 127, 127, 0.35) var(--at) 100%); cursor: pointer; }
  .controls input[type="range"]::-webkit-slider-thumb { -webkit-appearance: none; width: 14px; height: 14px; border-radius: 50%; background: #fff; border: 2px solid var(--teal, #2dd4bf); }
  .controls input[type="range"]:disabled { opacity: 0.5; cursor: default; }
  .vmsg { position: absolute; inset: auto 0 16px 0; text-align: center; color: #fff; font-size: 13px; }
  .controls .t { font-variant-numeric: tabular-nums; font-size: 12px; color: var(--text-2); min-width: 3.2em; text-align: center; }
  .info { display: flex; flex-direction: column; gap: 4px; }
  .prompt { color: var(--text-2); max-height: 4.5em; overflow: auto; overflow-wrap: anywhere; }
  .prompt.json { max-height: 11em; padding: 6px 8px; border-radius: 8px; background: rgba(127, 127, 127, 0.08); }
  .acts { gap: 6px; margin-top: 4px; }
  .danger { color: var(--red); }
  .facts { color: var(--text-2); font-variant-numeric: tabular-nums; }
  .fname { margin-inline-start: 10px; opacity: 0.7; font-family: ui-monospace, Consolas, monospace; font-size: 11px; overflow-wrap: anywhere; }
</style>
