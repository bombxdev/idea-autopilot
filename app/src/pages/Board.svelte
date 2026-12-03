<script>
  import Icon from "../components/Icon.svelte";
  import { store, column, questionsFor, refresh, progress, chatOpen, fixing, toast } from "../lib/store.svelte.js";
  import { api } from "../lib/api.js";
  import Intents from "../components/Intents.svelte";
  import { slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";

  const COLS = [
    { key: "inbox", label: "Inbox", hint: "รอตีความ" },
    { key: "thinking", label: "กำลังคิด", hint: "ค้นคว้า / ตัดสิน" },
    { key: "building", label: "กำลังสร้าง", hint: "วางแผน / สร้าง / แก้ไข / ตรวจ" },
    { key: "ready", label: "พร้อมใช้", hint: "กด “ลองเล่น” ได้" },
    { key: "done", label: "จบแล้ว", hint: "เสร็จ / หยุด / ติดปัญหา" },
  ];
  // cards shown per column before "show more" (finished work matters least)
  const LIMIT = { done: 4 };
  const limitOf = (k) => LIMIT[k] ?? 6;

  // per-viewer conveniences, kept between visits
  const saved = (k, d) => { try { return JSON.parse(localStorage.getItem(k)) ?? d; } catch { return d; } };
  const keep = (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} };

  let showArchived = $state(false);
  // sub-category: general ideas, or the picture / video jobs (kept apart so they do not mix, ISSUE-213)
  let kind = $state(saved("board.kind", "ideas"));
  $effect(() => keep("board.kind", kind));
  let compact = $state(saved("board.compact", false));
  let query = $state("");
  let open = $state({});
  let dragId = $state(null);
  let overId = $state(null);
  $effect(() => keep("board.compact", compact));

  // search: the name contains the text (any case), or "#12" / "12" for the idea number
  const q = $derived(query.trim().toLowerCase());
  const matches = (i) => {
    if (!q) return true;
    const n = q.replace(/^#/, "");
    return i.title.toLowerCase().includes(q) || (/^\d+$/.test(n) && String(i.id) === n);
  };
  // picture / video jobs have their own sub-category (and the gallery holds their files), ISSUE-194 / ISSUE-213
  const kindOf = (i) => (i.media_kind === "image" ? "images" : i.media_kind === "video" ? "videos" : "ideas");
  const live = (i) => i.status !== "deleted" && (showArchived || i.status !== "archived");
  const counts = $derived(Object.fromEntries(["ideas", "images", "videos"].map((k) => [k, store.ideas.filter((i) => live(i) && kindOf(i) === k).length])));
  const ideas = $derived(store.ideas.filter((i) => kindOf(i) === kind && live(i) && matches(i)));
  const mediaBusy = $derived(kind === "ideas" ? store.ideas.filter((i) => i.media_kind && ["inbox", "active"].includes(i.status)).length : 0);
  const KINDS = [
    { key: "ideas", icon: "bulb", label: "ไอเดียทั่วไป" },
    { key: "images", icon: "image", label: "สร้างภาพ" },
    { key: "videos", icon: "film", label: "สร้างวิดีโอ" },
  ];
  function toGallery(e, idea) {
    e?.stopPropagation();
    store.galleryIdea = idea?.id ?? 0;
    store.page = "gallery";
  }
  // pinned first; finished work newest first; everything else in the bot's order
  const byCol = $derived(
    Object.fromEntries(
      COLS.map((c) => {
        const list = ideas.filter((i) => column(i) === c.key);
        const rest = list.filter((i) => !i.pinned);
        if (c.key === "done") rest.sort((a, b) => b.updated - a.updated);
        return [c.key, [...list.filter((i) => i.pinned), ...rest]];
      }),
    ),
  );
  const shown = (k) => (q || open[k] ? byCol[k] : byCol[k].slice(0, Math.max(limitOf(k), byCol[k].filter((i) => i.pinned).length)));
  const pinnedCount = $derived(store.ideas.filter((i) => kindOf(i) === kind && i.pinned && i.status !== "deleted" && i.status !== "archived").length);

  const byId = (id) => store.ideas.find((i) => i.id === id);
  // after: put the card below the target (the pointer was on the target's lower half)
  async function drop(targetId, after = false) {
    if (dragId == null || dragId === targetId) return;
    // a pinned card swaps places only with pinned ones, any other card only with the unpinned ones (ISSUE-251)
    const a = byId(dragId), b = byId(targetId);
    if (a && b && !!a.pinned !== !!b.pinned) {
      dragId = overId = null;
      toast(a.pinned ? "การ์ดที่ปักหมุดสลับได้กับการ์ดที่ปักหมุดด้วยกันเท่านั้น" : "การ์ดที่ไม่ได้ปักหมุดขึ้นไปเหนือการ์ดที่ปักหมุดไม่ได้ — ปักหมุดก่อนถ้าอยากให้อยู่บนสุด", "err");
      return;
    }
    const order = store.ideas.map((i) => i.id).filter((id) => id !== dragId);
    const at = order.indexOf(targetId);
    order.splice(at < 0 ? order.length : at + (after ? 1 : 0), 0, dragId);
    dragId = overId = null;
    await api.reorder(order);
    refresh();
  }
  // Dragging follows the pointer itself (ISSUE-253): in the app window the browser's own drag-and-drop never starts —
  // the window takes drags for dropping files in (attachments) — so the cards could only move with small buttons.
  // Press a card and move 6px: it follows the pointer, a line shows where it lands, let go to drop. A plain click
  // still opens the card.
  let drag = $state(null); // { id, x, y, dx, dy, moved, after }
  let justDragged = false;
  function down(e, idea) {
    if (e.button !== 0 || q || e.target.closest("button, a, input")) return;
    drag = { id: idea.id, x: e.clientX, y: e.clientY, dx: 0, dy: 0, moved: false, after: false };
  }
  function pmove(e) {
    if (!drag) return;
    const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 6) return;
    if (!drag.moved) {
      drag.moved = true;
      dragId = drag.id;
    }
    drag.dx = dx;
    drag.dy = dy;
    // the dragged card does not take the pointer (pointer-events: none), so this finds the card under it
    const el = document.elementFromPoint(e.clientX, e.clientY)?.closest(".mini[data-id]");
    const id = el ? Number(el.dataset.id) : null;
    overId = id !== drag.id ? id : null;
    if (el && overId) {
      const r = el.getBoundingClientRect();
      drag.after = e.clientY > r.top + r.height / 2;
    }
  }
  async function up() {
    if (!drag) return;
    const d = drag;
    drag = null;
    if (!d.moved) return;
    justDragged = true;
    setTimeout(() => (justDragged = false), 0);
    if (overId) await drop(overId, d.after);
    else dragId = overId = null;
  }
  function openCard(id) {
    if (!justDragged) store.openIdea = id;
  }

  // favourites (ISSUE-252): one section above the board, every kind and column together, folds away
  let favOpen = $state(saved("board.favOpen", true));
  $effect(() => keep("board.favOpen", favOpen));
  const favs = $derived(store.ideas.filter((i) => i.favorite && i.status !== "deleted"));
  const COL_LABEL = Object.fromEntries(COLS.map((c) => [c.key, c.label]));

  async function act(e, id, a) {
    e.stopPropagation();
    await api.action(id, a);
    refresh();
  }
</script>

<div class="head row">
  <div class="grow">
    <h1>บอร์ด</h1>
    <p class="muted small">ลากการ์ดขึ้นลงเพื่อจัดลำดับ — AI ทำจากบนลงล่าง (การ์ด “ด่วน” มาก่อนเสมอ) · 📌 ปักหมุดไอเดียที่โฟกัสให้อยู่บนสุดของคอลัมน์ (สลับลำดับได้แค่ในกลุ่มเดียวกัน) · ไอเดียที่คุณเพิ่งสั่งงานจะขึ้นไปบนสุด · ⭐ รายการโปรดรวมไว้ด้านล่างนี้</p>
  </div>
  <div class="tools row wrap">
    <div class="search">
      <span class="faint">🔍</span>
      <input type="search" placeholder="ค้นหาชื่อไอเดีย หรือ #เลข" bind:value={query} onkeydown={(e) => e.key === "Escape" && (query = "")} />
    </div>
    <label class="row small muted"><input type="checkbox" bind:checked={compact} /> แบบย่อ</label>
    <label class="row small muted"><input type="checkbox" bind:checked={showArchived} /> แสดงที่เก็บแล้ว</label>
  </div>
</div>
{#if favs.length}
  <section class="favs">
    <!-- the arrow is a button of its own with a big hit area, the whole row also folds; the list slides (ISSUE-254) -->
    <div class="favhead" role="button" tabindex="0" aria-expanded={favOpen} onclick={() => (favOpen = !favOpen)}
      onkeydown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), (favOpen = !favOpen))}>
      <button type="button" class="fold" class:open={favOpen} title={favOpen ? "ยุบรายการโปรด" : "ขยายรายการโปรด"} aria-label={favOpen ? "ยุบรายการโปรด" : "ขยายรายการโปรด"}
        onclick={(e) => { e.stopPropagation(); favOpen = !favOpen; }}><Icon name="chevronRight" /></button>
      <b>⭐ รายการโปรด</b> <span class="faint small">{favs.length}</span>
      <span class="faint small">· ทุกหมวด</span>
    </div>
    {#if favOpen}
      <div class="favlist" transition:slide={{ duration: 180, easing: cubicOut }}>
        {#each favs as idea (idea.id)}
          <div class="favcard" role="button" tabindex="0" onclick={() => (store.openIdea = idea.id)} onkeydown={(e) => e.key === "Enter" && (store.openIdea = idea.id)}>
            <div class="t">
              <button class="star on" title="เอาออกจากรายการโปรด" onclick={(e) => act(e, idea.id, "unfav")}>⭐</button>
              <span class="idn">#{idea.id}</span>{#if idea.media_kind}<Icon name={idea.media_kind === "video" ? "film" : "image"} /> {/if}{idea.title}
            </div>
            <div class="row small faint">
              <span>{COL_LABEL[column(idea)] ?? idea.status}</span>
              {#if idea.pinned}<span>· 📌</span>{/if}
              {#if store.state?.current?.idea_id === idea.id}<span class="chip run">ทำอยู่</span>{/if}
              {#if chatOpen(idea)}<span class="chip run">💬</span>{/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>
{/if}
<div class="kinds">
  {#each KINDS as k}
    <button class="f" class:on={kind === k.key} onclick={() => (kind = k.key)}><Icon name={k.icon} /> {k.label} ({counts[k.key]})</button>
  {/each}
  {#if kind !== "ideas"}<button class="ghost small" onclick={(e) => toGallery(e)}><Icon name="image" /> เปิดแกลเลอรี</button>{/if}
</div>
{#if mediaBusy}
  <p class="small found"><button class="ghost small" onclick={() => (kind = "images")}><Icon name="image" /> กำลังสร้างภาพ/วิดีโอ {mediaBusy} งาน → ดูในหมวดสร้างภาพ/วิดีโอ</button></p>
{/if}
{#if q}
  <p class="small muted found">พบ {ideas.length} ไอเดียที่ชื่อมี “{query.trim()}”{#if !ideas.length} — ลองคำที่สั้นลง หรือติ๊ก “แสดงที่เก็บแล้ว”{/if}</p>
{:else if pinnedCount}
  <p class="small faint found">📌 ปักหมุดไว้ {pinnedCount} ไอเดีย</p>
{/if}

<svelte:window onpointermove={pmove} onpointerup={up} onpointercancel={() => { drag = null; dragId = overId = null; }} />
<div class="board" class:compact class:dragging={drag?.moved}>
  {#each COLS as c}
    <div class="col">
      <div class="colhead"><b>{c.label}</b><span class="faint small">{byCol[c.key].length}</span></div>
      <div class="faint small hint">{c.hint}</div>
      {#each shown(c.key) as idea (idea.id)}
        {@const qn = questionsFor(idea.id).length}
        {@const running = store.state?.current?.idea_id === idea.id}
        {@const fix = fixing(idea)}
        {@const chat = chatOpen(idea)}
        <div
          class="mini"
          data-id={idea.id}
          class:over={overId === idea.id}
          class:below={overId === idea.id && drag?.after}
          class:lifted={drag?.moved && drag.id === idea.id}
          style={drag?.moved && drag.id === idea.id ? `transform: translate(${drag.dx}px, ${drag.dy}px) rotate(1.5deg)` : undefined}
          class:running
          class:ask={qn > 0}
          class:pinned={idea.pinned}
          class:fix
          class:arch={idea.status === "archived"}
          role="listitem"
          onpointerdown={(e) => down(e, idea)}
          onclick={() => openCard(idea.id)}
          onkeydown={(e) => e.key === "Enter" && (store.openIdea = idea.id)}
          tabindex="0"
        >
          <div class="t">
            <span class="cardtools">
              <button class="star" class:on={idea.favorite} title={idea.favorite ? "เอาออกจากรายการโปรด" : "เพิ่มในรายการโปรด (รวมไว้ด้านบนของบอร์ด)"}
                onclick={(e) => act(e, idea.id, idea.favorite ? "unfav" : "fav")}>⭐</button>
              <button class="pin" class:on={idea.pinned} title={idea.pinned ? "เลิกปักหมุด" : "ปักหมุดไว้บนสุด (ไอเดียที่โฟกัสอยู่)"}
                onclick={(e) => act(e, idea.id, idea.pinned ? "unpin" : "pin")}>📌</button>
            </span>
            <span class="idn">#{idea.id}</span>{#if idea.priority > 0}<span class="urgent">ด่วน</span>{/if}{idea.title}
          </div>
          {#if idea.summary && !compact}<div class="s small muted">{idea.summary}</div>{/if}
          {#if !compact && !fix}<div class="pb"><i style="width:{progress(idea)}%"></i></div>{/if}
          <div class="row wrap small">
            {#if !compact}<Intents intents={idea.intents} />{/if}
            {#if qn}<span class="chip q"><Icon name="user" /> {qn}</span>{/if}
            {#if running}<span class="chip run"><Icon name="dot" size="0.8em" /> ทำอยู่</span>{/if}
            {#if chat}<span class="chip run" title="มีแชตเปิดอยู่กับไอเดียนี้">💬 แชตอยู่</span>{/if}
            {#if idea.media_kind}<button class="chip gal" title="ดูไฟล์ของงานนี้ในแกลเลอรี" onclick={(e) => toGallery(e, idea)}><Icon name={idea.media_kind === "video" ? "film" : "image"} /> แกลเลอรี</button>{/if}
            {#if fix}
              <span class="chip fixc" title="สั่งแก้หลังจากพร้อมใช้แล้ว — จะกลับไปช่องพร้อมใช้เมื่อกด “ใช้ได้แล้ว”">🔧 กำลังแก้</span>
              {#if idea.fixing}<button class="works small" title="ลองแล้วใช้งานได้ — ย้ายกลับไปพร้อมใช้/จบแล้ว" onclick={(e) => act(e, idea.id, "works")}>✓ ใช้ได้แล้ว</button>{/if}
            {:else if idea.verdict && !compact}<span class="chip">{idea.verdict}</span>{/if}
          </div>
        </div>
      {:else}
        <div class="emptycol faint small">—</div>
      {/each}
      {#if !q && byCol[c.key].length > shown(c.key).length}
        <button class="more small" onclick={() => (open[c.key] = true)}>แสดงอีก {byCol[c.key].length - shown(c.key).length} ไอเดีย</button>
      {:else if !q && open[c.key] && byCol[c.key].length > limitOf(c.key)}
        <button class="more small" onclick={() => (open[c.key] = false)}>ย่อ</button>
      {/if}
    </div>
  {/each}
</div>

<style>
  .head { margin-bottom: 12px; align-items: flex-end; gap: 12px; flex-wrap: wrap; }
  .head p { margin: 4px 0 0; }
  .tools { gap: 12px; }
  .search { display: flex; align-items: center; gap: 6px; border: 1px solid var(--line); border-radius: 8px; padding: 0 8px; background: var(--card); }
  .search input { border: 0; background: transparent; outline: none; padding: 6px 0; width: 220px; color: inherit; }
  .found { margin: 0 0 10px; }
  .kinds { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; margin: 0 0 10px; }
  .kinds .f { border-radius: 999px; padding: 4px 12px; font-size: 13px; }
  .kinds .f.on { background: var(--teal-bg); border-color: var(--teal); color: var(--text); }
  .gal { border: 0; cursor: pointer; background: var(--teal-bg); color: var(--teal); }
  .board { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 12px; align-items: start; }
  /* narrow window: the columns keep a readable width and the board scrolls sideways, like any kanban */
  @media (max-width: 1100px) {
    .board { grid-template-columns: repeat(5, minmax(240px, 1fr)); overflow-x: auto; padding-bottom: 8px; scroll-snap-type: x proximity; }
    .board > :global(*) { scroll-snap-align: start; }
    .search input { width: 140px; }
  }
  .col { background: var(--bg-2); border: 1px solid var(--line); border-radius: 14px; padding: 12px; display: flex; flex-direction: column; gap: 8px; min-height: 200px; }
  .colhead { display: flex; justify-content: space-between; }
  .hint { margin-top: -6px; }
  .mini { background: var(--card); border: 1px solid var(--line); border-radius: 10px; padding: 10px 12px; cursor: grab; display: flex; flex-direction: column; gap: 6px; transition: border-color .15s, transform .1s; }
  .compact .mini { padding: 7px 10px; gap: 4px; }
  .mini:hover { border-color: var(--line-2); transform: translateY(-1px); }
  .mini.over { border-color: var(--teal); border-style: dashed; }
  .mini.pinned { border-left: 3px solid var(--amber); }
  .mini.fix { border-color: var(--amber); }
  .mini.running { border-color: var(--teal); }
  .mini.ask { border-color: var(--amber); }
  .mini.arch { opacity: .55; }
  /* a title that is one long word (a pasted path or URL) breaks instead of spilling out of the card (ISSUE-246) */
  .t, .s { overflow-wrap: anywhere; }
  .mini, .col { min-width: 0; }
  .t { font-weight: 500; line-height: 1.4; }
  .cardtools { float: right; display: inline-flex; align-items: center; gap: 2px; margin-left: 6px; }
  .pin, .star { border: 0; background: none; padding: 0 2px; cursor: pointer; font-size: 13px; opacity: 0; filter: grayscale(1); }
  .mini:hover :is(.pin, .star), .mini:focus-within :is(.pin, .star) { opacity: .5; }
  :is(.pin, .star):hover { opacity: 1 !important; filter: none; }
  /* dragging (ISSUE-253): the lifted card follows the pointer; a line above / below the card it will land by */
  .mini { touch-action: none; user-select: none; }
  .mini.lifted { position: relative; z-index: 50; pointer-events: none; opacity: .9; box-shadow: 0 12px 28px rgba(0, 0, 0, .45); border-color: var(--teal); transition: none; }
  .dragging, .dragging .mini { cursor: grabbing; }
  .mini.over { border-style: solid; box-shadow: 0 -3px 0 0 var(--teal); }
  .mini.over.below { box-shadow: 0 3px 0 0 var(--teal); }
  .pin.on, .star.on { opacity: 1; filter: none; }
  .favs { border: 1px solid var(--line); border-radius: 12px; background: var(--bg-2); padding: 6px 10px; margin: 0 0 10px; }
  .favhead { display: flex; align-items: center; gap: 6px; width: 100%; padding: 2px 0; cursor: pointer; color: var(--text); user-select: none; }
  .fold { display: inline-flex; align-items: center; justify-content: center; width: 30px; height: 30px; margin: -2px 0 -2px -6px; border: 0; border-radius: 8px;
    background: none; color: var(--text-2, inherit); cursor: pointer; padding: 0; }
  .fold:hover { background: var(--card); color: var(--teal); }
  .fold :global(.ico) { transition: transform .18s ease; }
  .fold.open :global(.ico) { transform: rotate(90deg); }
  .favlist { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 8px; padding: 4px 0 6px; }
  .favcard { background: var(--card); border: 1px solid var(--line); border-left: 3px solid var(--amber); border-radius: 10px; padding: 8px 10px; cursor: pointer; display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .favcard:hover { border-color: var(--line-2); }
  .favcard .star { opacity: 1; filter: none; float: right; }
  .favcard .row { gap: 6px; align-items: center; flex-wrap: wrap; }
  .s { display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .urgent { font-size: 11px; background: var(--red-bg); color: var(--red); border-radius: 6px; padding: 1px 6px; margin-right: 6px; }
  .q { background: var(--amber-bg); color: var(--amber); }
  .fixc { background: var(--amber-bg); color: var(--amber); }
  .run { background: var(--teal-bg); color: var(--teal); }
  .works { padding: 1px 8px; border-radius: 6px; font-size: 12px; }
  .pb { height: 4px; background: var(--bg-2); border-radius: 4px; overflow: hidden; }
  .pb i { display: block; height: 100%; background: var(--teal); }
  .emptycol { text-align: center; padding: 12px; }
  .more { background: none; border: 1px dashed var(--line-2); border-radius: 8px; padding: 6px; color: var(--muted, inherit); cursor: pointer; }
</style>
