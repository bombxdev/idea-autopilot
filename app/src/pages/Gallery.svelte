<script>
  // The gallery (ISSUE-194): every picture and video the picture / video jobs made, apart from the idea board —
  // a grid per kind, a popup to look (pictures) or play (videos), and the jobs still being made.
  import { onMount, onDestroy } from "svelte";
  import { fmtDate, fmtTime, fmtDateTime } from "../lib/datefmt.svelte.js";
  import Icon from "../components/Icon.svelte";
  import MediaViewer from "../components/MediaViewer.svelte";
  import StoryFlow from "../components/StoryFlow.svelte";
  import StepBar from "../components/StepBar.svelte";
  import { api, fileSrc } from "../lib/api.js";
  import { store, toast } from "../lib/store.svelte.js";

  let data = $state({ images: [], videos: [], running: [] });
  let loaded = $state(false);
  let tab = $state((() => { try { return localStorage.getItem("galleryTab") || "images"; } catch { return "images"; } })());
  let q = $state("");
  let scope = $state("all");
  let viewing = $state(-1);
  let board = $state(0); // the story video whose storyboard is open (ISSUE-262)

  async function load() {
    try {
      data = await api.mediaGallery();
    } catch (e) {
      toast(String(e), "err");
    } finally {
      loaded = true;
    }
  }
  onMount(load);
  onDestroy(() => (store.galleryIdea = 0));
  // a job finishing or a new one jotted: the idea list changes, so read the gallery again
  $effect(() => {
    store.ideas;
    load();
  });
  function setTab(t) {
    tab = t;
    viewing = -1;
    try { localStorage.setItem("galleryTab", t); } catch {}
  }

  // opened from an idea ("ดูในแกลเลอรี"): only that idea's files until the chip is cleared (ISSUE-213)
  const jobOf = (x) => x.job?.id ?? x.id;
  const fits = (x) => (!store.galleryIdea || jobOf(x) === store.galleryIdea) && (scope === "all" || (x.job?.scope ?? x.scope ?? "personal") === scope)
    && (!q.trim() || `${x.prompt ?? ""} ${x.job?.title ?? x.title ?? ""} ${x.name ?? ""}`.toLowerCase().includes(q.trim().toLowerCase()));
  const onlyTitle = $derived(store.galleryIdea ? store.ideas.find((i) => i.id === store.galleryIdea)?.title ?? "" : "");
  const list = $derived((tab === "videos" ? data.videos : tab === "running" ? data.running : data.images).filter(fits));
  // date and time (ISSUE-248): several rounds of one idea on one day need the time to tell them apart
  const day = (t) => (t ? fmtDateTime(t) : "");
  const STATUS = { inbox: "รอเริ่ม", active: "กำลังสร้าง" };
  async function stopJob(j) {
    try {
      await api.action(j.id, "stop", null);
      toast(`หยุดงาน #${j.id} แล้ว`);
      load();
    } catch (e) {
      toast(String(e), "err");
    }
  }
</script>

<div class="head row">
  <div class="grow">
    <h1>แกลเลอรี</h1>
    <p class="muted small">ภาพและวิดีโอที่สั่ง AI สร้าง (ปุ่ม “ภาพ” / “วิดีโอ” ตอนจด) แยกจากบอร์ดไอเดีย · ไฟล์อยู่ที่ <code>workspace/images</code> และ <code>workspace/videos</code> งานละโฟลเดอร์ · กดที่ภาพเพื่อดูเต็ม หรือที่วิดีโอเพื่อเล่น</p>
  </div>
  <div class="tools row wrap">
    <div class="search"><span class="faint">🔍</span><input type="search" placeholder="ค้นจากคำสั่ง หรือชื่องาน" bind:value={q} onkeydown={(e) => e.key === "Escape" && (q = "")} /></div>
    <select bind:value={scope} aria-label="ชุด">
      <option value="all">ทุกชุด</option>
      <option value="personal">ส่วนตัว</option>
      <option value="work">งาน</option>
    </select>
  </div>
</div>

{#if store.galleryIdea}
  <p class="small only row wrap">
    <span>เฉพาะไฟล์ของ <b>#{store.galleryIdea}</b> {onlyTitle}</span>
    <button class="ghost small" onclick={() => (store.openIdea = store.galleryIdea)}><Icon name="arrowRight" /> เปิดไอเดีย</button>
    <button class="ghost small" onclick={() => (store.galleryIdea = 0)}><Icon name="close" /> ดูทั้งหมด</button>
  </p>
{/if}
<div class="tabs">
  <button class="f" class:on={tab === "images"} onclick={() => setTab("images")}><Icon name="image" /> ภาพ ({data.images.length})</button>
  <button class="f" class:on={tab === "videos"} onclick={() => setTab("videos")}><Icon name="film" /> วิดีโอ ({data.videos.length})</button>
  <button class="f" class:on={tab === "running"} onclick={() => setTab("running")}><Icon name="refresh" /> กำลังสร้าง ({data.running.length})</button>
</div>

{#if !loaded}
  <p class="muted">กำลังโหลด…</p>
{:else if !list.length}
  <div class="empty muted">
    {#if q.trim() || scope !== "all"}ไม่พบรายการที่ตรงกับตัวกรอง
    {:else if tab === "running"}ไม่มีงานที่กำลังสร้าง
    {:else}ยังไม่มี{tab === "videos" ? "วิดีโอ" : "ภาพ"} — จดงานโดยกดปุ่ม “{tab === "videos" ? "วิดีโอ" : "ภาพ"}” ในช่องจดด้านบน{/if}
  </div>
{:else if tab === "running"}
  <div class="running">
    {#each list as j (j.id)}
      <div class="card job">
        <div class="row"><Icon name={j.kind === "video" ? "film" : "image"} /><b class="grow">#{j.id} {j.title}</b><span class="chip small">{j.flow?.waiting ? "รอคุณดู" : STATUS[j.status] ?? j.status}</span></div>
        {#if j.summary}<div class="small muted">{j.summary}</div>{/if}
        {#if j.flow}<StepBar flow={j.flow} compact />{/if}
        <div class="row wrap">
          {#if j.flow}<button class={j.flow.waiting ? "small primary" : "small"} onclick={() => (board = j.id)}><Icon name="film" /> {j.flow.waiting ? "ดูและอนุมัติ" : "ดูสตอรี่บอร์ด"}</button>{/if}
          <button class="small" onclick={() => (store.openIdea = j.id)}><Icon name="wrench" /> เปิดงาน</button>
          <button class="small ghost" onclick={() => stopJob(j)}><Icon name="stop" /> หยุด</button>
        </div>
      </div>
    {/each}
  </div>
{:else}
  <div class="grid" class:vids={tab === "videos"}>
    {#each list as x, i (x.path)}
      <button type="button" class="tile" onclick={() => (viewing = i)} title={x.prompt || x.name}>
        <div class="thumb">
          {#if x.kind === "video"}
            <!-- svelte-ignore a11y_media_has_caption -->
            {#if x.poster}<img src={fileSrc(x.poster)} alt={x.prompt || x.name} loading="lazy" />{:else}<video src={fileSrc(x.path) + "#t=0.5"} preload="metadata" muted></video>{/if}
            <span class="play"><Icon name="play" /></span>
          {:else}
            <img src={fileSrc(x.thumb || x.path)} alt={x.prompt || x.name} loading="lazy" />
          {/if}
        </div>
        <div class="cap">
          <span class="t">{x.job?.title || x.name}</span>
          <span class="faint">#{x.job?.id} · {day(x.made)}</span>
        </div>
      </button>
    {/each}
  </div>
{/if}

{#if tab === "videos" && list.some((x) => x.job?.flow)}
  <div class="boards small row wrap">
    <span class="faint">สตอรี่บอร์ด:</span>
    {#each [...new Map(list.filter((x) => x.job?.flow).map((x) => [x.job.id, x.job])).values()] as j (j.id)}
      <button class="small ghost" onclick={() => (board = j.id)}><Icon name="film" /> #{j.id} {j.title}</button>
    {/each}
  </div>
{/if}

{#if board}<StoryFlow id={board} onclose={() => { board = 0; load(); }} />{/if}

{#if viewing >= 0 && list[viewing]}
  <MediaViewer items={list} bind:index={viewing} onclose={() => (viewing = -1)} ondeleted={() => { viewing = -1; load(); }} />
{/if}

<style>
  .head { align-items: flex-start; gap: 12px; }
  .tools { gap: 8px; align-items: center; }
  .search { display: flex; align-items: center; gap: 6px; }
  .tabs { display: flex; gap: 6px; flex-wrap: wrap; margin: 6px 0 12px; }
  .only { gap: 8px; align-items: center; margin: 4px 0 0; }
  .empty { padding: 32px; text-align: center; border: 1px dashed var(--line); border-radius: 12px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: 10px; }
  .grid.vids { grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); }
  .tile { display: flex; flex-direction: column; gap: 6px; padding: 6px; border: 1px solid var(--line); border-radius: 12px; background: var(--card); text-align: start; cursor: pointer; }
  .tile:hover { border-color: var(--teal); }
  .thumb { position: relative; aspect-ratio: 1 / 1; border-radius: 8px; overflow: hidden; background: var(--bg); display: flex; align-items: center; justify-content: center; }
  .vids .thumb { aspect-ratio: 16 / 9; }
  .thumb img, .thumb video { width: 100%; height: 100%; object-fit: cover; display: block; }
  .play { position: absolute; width: 44px; height: 44px; border-radius: 50%; background: rgba(0, 0, 0, 0.55); color: #fff; display: flex; align-items: center; justify-content: center; }
  .cap { display: flex; flex-direction: column; font-size: 12px; min-width: 0; }
  .cap .t { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--text); }
  .running { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 10px; }
  .job { display: flex; flex-direction: column; gap: 6px; }
  .boards { gap: 6px; align-items: center; margin-top: 12px; }
</style>
