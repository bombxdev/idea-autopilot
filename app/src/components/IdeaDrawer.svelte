<script>
  import TeamPick from "./TeamPick.svelte";
  import TeamCard from "./TeamCard.svelte";
  import Icon from "./Icon.svelte";
  import { store, stageLabel, refresh, toast, progress, stepGroups, fixing } from "../lib/store.svelte.js";
  import { api, ago, clock, hm, picTokens, dayBreak, STATUS } from "../lib/api.js";
  import Markdown from "./Markdown.svelte";
  import Intents from "./Intents.svelte";
  import Question from "./Question.svelte";
  import Actions from "./Actions.svelte";
  import AskAI from "./AskAI.svelte";
  import AttachList from "./AttachList.svelte";
  import IdeaAi from "./IdeaAi.svelte";
  import Scope from "./Scope.svelte";
  import LiveLog from "./LiveLog.svelte";
  import Languages from "./Languages.svelte";
  import MediaViewer from "./MediaViewer.svelte";
  import StoryFlow from "./StoryFlow.svelte";
  import StepBar from "./StepBar.svelte";
  import { lift } from "../lib/lift.js";
  import { wsOpen } from "../lib/workspace.svelte.js";
  import { ask } from "../lib/dialog.svelte.js";
  import Rounds from "./Rounds.svelte";
  import { needsReview, markReviewed } from "../lib/review.svelte.js";

  // embedded: a window on the Workspace page (ISSUE-087) instead of the side drawer — full size, two columns when
  // wide, with minimize and "take off the Workspace" in place of close
  let { id, embedded = false, onmin = null, onclose = null } = $props();
  function toWorkspace() {
    wsOpen(id);
    store.page = "workspace";
    store.openIdea = null;
  }
  let data = $state(null);
  let rounds = $state([]); // chat rounds: prompt + whole answer (ISSUE-159)
  let media = $state([]); // pictures and videos in the idea's media/ folder (ISSUE-183)
  let made = $state([]); // what was made for it, by which tool (ISSUE-190)
  const imgsrc = (p) => api.ideaImage(id, p);
  let tab = $state("report");
  let mediaView = $state(-1); // the picture / video open in the popup (ISSUE-194)
  // the documents panel (report, how to use, plan…) folds down so the overview and chat get the height; remembered
  // on this machine, and a click on a tab opens it again (ISSUE-089)
  let docsOpen = $state((() => { try { return localStorage.getItem("ideaDocsOpen") !== "0"; } catch { return true; } })());
  function setDocs(v) {
    docsOpen = v;
    try { localStorage.setItem("ideaDocsOpen", v ? "1" : "0"); } catch {}
  }
  let editing = $state(false);
  let draft = $state("");
  // the AI chosen for this idea (account, model, effort); saved as soon as it is changed
  let aiVal = $state({ account: "", model: "", effort: "", backups: [] });
  $effect(() => {
    const v = store.state?.idea_ai?.[id];
    aiVal = { account: v?.account ?? "", model: v?.model ?? "", effort: v?.effort ?? "", backups: v?.backups ?? [] };
  });
  async function saveAi(v) {
    try {
      await api.ideaAiSet(id, v.account, v.model, v.effort, v.backups ?? []);
      toast("บันทึกการเลือก AI ของไอเดียนี้แล้ว", "ok", 1800);
      refresh();
    } catch (e) {
      toast(String(e), "err");
    }
  }
  // team mode (teams.rs + team.rs): a named team led by this idea's AI — any AI that takes tools
  const team = $derived(typeof store.state?.idea_ai?.[id]?.team === "string" ? store.state.idea_ai[id].team : "");
  async function saveTeam(slug) {
    try {
      await api.ideaTeamSet(id, slug);
      toast(slug ? "ให้ทีมนี้ทำไอเดียนี้แล้ว — หัวหน้าทีมคือ AI ของไอเดีย" : "ให้ AI ตัวเดียวทำ", "ok", 2200);
      refresh();
    } catch (e) {
      toast(String(e), "err");
    }
  }
  async function saveScope(v) {
    try {
      await api.ideaScopeSet(id, v);
      toast(v === "work" ? "ย้ายไปชุดงานแล้ว — export ครั้งถัดไปจะเก็บแยกจากเรื่องส่วนตัว" : "ย้ายไปชุดส่วนตัวแล้ว", "ok", 2500);
      refresh();
    } catch (e) {
      toast(String(e), "err");
    }
  }
  async function saveEdit() {
    try {
      await api.editIdea(id, draft);
      editing = false;
      toast("แก้ข้อความแล้ว — AI จะอ่านข้อความใหม่ (ถ้ายังไม่เริ่มลงลึก จะตีความและตั้งชื่อโฟลเดอร์ใหม่ให้ตรง)", "ok", 5000);
      refresh();
      load();
    } catch (e) {
      toast(String(e), "err");
    }
  }
  function startEdit() {
    draft = idea?.body || idea?.title || "";
    editing = true;
  }

  async function load() {
    try {
      data = await api.idea(id);
      rounds = await api.ideaRounds(id).catch(() => []);
      media = await api.mediaList(id).catch(() => []);
      made = await api.mediaHistory(id).catch(() => []);
    } catch (e) {
      toast(String(e), "err");
    }
  }
  $effect(() => {
    id;
    store.ideas; // reload when the list refreshes
    load();
  });

  const idea = $derived(data?.idea);
  // opening a finished idea is looking at it: it leaves "รอคุณ" by itself (no “ตรวจแล้ว” button, ISSUE-177)
  $effect(() => {
    const i = store.ideas.find((x) => x.id === id);
    if (i && needsReview(i)) markReviewed(i);
  });
  const f = $derived(data?.files ?? {});
  const tabs = $derived(
    [
      { key: "report", label: "รายงาน", text: f.report },
      { key: "rounds", icon: "chat", label: `รอบคุย (${rounds.length})`, text: rounds.length ? " " : "" },
      { key: "media", icon: "image", label: `สื่อ (${media.length})`, text: media.length ? " " : "" },
      { key: "knowledge", label: "ความรู้", text: f.knowledge },
      { key: "run", label: "วิธีใช้", text: f.how_to_run },
      { key: "plan", label: "แผน", text: f.plan },
      { key: "progress", label: "ความคืบหน้า", text: f.progress },
      { key: "idea", label: "ไอเดียเดิม", text: f.idea },
      { key: "issues", icon: "warning", label: "ปัญหา/วิธีแก้", text: f.issues },
    ].filter((t) => t.text),
  );
  $effect(() => {
    if (tabs.length && !tabs.find((t) => t.key === tab) && tab !== "history") tab = tabs[0].key;
  });
  const running = $derived(store.state?.current?.idea_id === id);
  // when nothing runs: how the last run ended and what the bot is waiting for, so a short run never leaves a blank
  const lastRun = $derived((data?.runs ?? []).reduce((a, r) => (!a || r.started > a.started ? r : a), null));
  const pinnedAcct = $derived(store.state?.idea_ai?.[id]?.account || "");
  // an open chat (or "I'm talking about this idea") keeps the bot off this idea: say so, and offer to hand it back
  // (ISSUE-128 — the progress stopped at 88% while the chat had the idea, with nothing on screen saying why)
  const chat = $derived((store.state?.sessions ?? []).find((x) => x.idea_id === id));
  // the same rule as the bot (remote.rs chat_has): a chat holds the idea while its AI works or until it is quiet 10 min
  const chatHolds = $derived(!!chat && (chat.status === "working" || chat.status === "starting" || (chat.quiet ?? 0) < 600));
  const held = $derived(chatHolds || (store.state?.holds ?? []).includes(id));
  const waitText = $derived.by(() => {
    const st = store.state;
    if (!st) return "";
    if (st.force === id) return "อยู่ในคิว “ทำเลย” — เริ่มเมื่องานที่รันอยู่จบ";
    if (st.paused) return "บอทถูก Pause อยู่";
    if (chat?.status === "working") return "AI ในแชตของไอเดียนี้กำลังทำงานให้คุณ — บอทพักขั้นที่เหลือไว้ (แถบ % จะเดินต่อเมื่อบอททำขั้นถัดไป)";
    if (chatHolds) return `แชตของไอเดียนี้เพิ่งคุยกันอยู่ — บอทรอให้คุณคุยจบก่อน ถ้าแชตเงียบอีก ${Math.max(1, Math.ceil((600 - (chat.quiet ?? 0)) / 60))} นาที บอททำขั้นที่เหลือต่อเอง`;
    if (held) return "คุณกด “กำลังคุยไอเดียนี้” ไว้ — บอทเว้นไอเดียนี้ไว้ 3 ชั่วโมง";
    const lim = pinnedAcct && st.account_limits?.[pinnedAcct];
    if (lim) return `บัญชี ${pinnedAcct} ติดลิมิต — รอถึง ${clock(lim.until)} (${lim.why})`;
    const d = (pinnedAcct && st.accounts?.find((a) => a.id === pinnedAcct)?.decision) || st.decision;
    if (!d) return "";
    // the idea is tied to one account and that account may not work now, while others may: say so and how to move it
    if (pinnedAcct && !d.allow && st.decision?.allow)
      return `ไอเดียนี้ผูกกับบัญชี ${pinnedAcct} ซึ่งตอนนี้บอทใช้ไม่ได้ (${d.reason}) — บัญชีอื่นยังว่าง ถ้าอยากให้ทำต่อเลย เปลี่ยน “AI สำหรับไอเดียนี้” เป็นบัญชีอื่นหรืออัตโนมัติ`;
    // the bot does one idea at a time: say which one holds it, so a bar that does not move is not read as stuck
    const cur = st.current;
    if (d.allow && cur && cur.idea_id !== id) {
      const left = cur.deadline ? Math.max(1, Math.ceil((cur.deadline - Date.now() / 1000) / 60)) : 0;
      return left ? `บอทกำลังทำ #${cur.idea_id} อยู่ (ทำได้ทีละไอเดีย) — ไอเดียนี้รอคิว ขั้นนั้นจบภายใน ${left} นาที` : `บอทกำลังทำ #${cur.idea_id} อยู่ (ทำได้ทีละไอเดีย) — ไอเดียนี้รอคิว`;
    }
    return d.allow ? "บอทจะหยิบงานขั้นถัดไปของไอเดียนี้ตามลำดับคิว" : `บอทรอ: ${d.reason}`;
  });
  const RESULT = { ok: "สำเร็จ", error: "ไม่สำเร็จ", timeout: "หมดเวลา", cancelled: "ถูกยกเลิก", rate_limited: "ติดลิมิต" };
  // jump the queue: this idea goes next, the running step is not cut off
  async function nextUp() {
    try {
      await api.action(id, "run_now");
      toast("ไอเดียนี้จะเริ่มต่อจากงานที่รันอยู่", "ok", 4000);
      refresh();
    } catch (e) {
      toast(String(e), "err");
    }
  }
  async function resumeBot() {
    if (chat?.status === "working" && !(await ask("AI ในแชตยังทำงานอยู่ — ปิดแชตแล้วให้บอททำขั้นที่เหลือต่อเลยไหม? (บทสนทนายังเก็บไว้ เปิดคุยต่อได้ทีหลัง)", { ok: "ให้บอททำต่อ" }))) return;
    try {
      if (chat) await api.sessionClose(id, false);
      await api.hold(id, false);
      await api.action(id, "run_now");
      toast("ให้บอททำขั้นที่เหลือต่อแล้ว — เริ่มเมื่องานที่รันอยู่จบ", "ok", 4000);
      refresh();
    } catch (e) {
      toast(String(e), "err");
    }
  }
  const powerOn = $derived(store.state?.power?.mode === "all" || (store.state?.power?.ideas ?? []).includes(id));
  async function togglePower() {
    await api.powerSetIdea(id, !powerOn);
    toast(!powerOn ? "ไอเดียนี้ใช้โหมดเต็มที่แล้ว" : "ปิดโหมดเต็มที่ของไอเดียนี้");
    refresh();
  }
  const openQs = $derived((data?.questions ?? []).filter((q) => !q.answer));
  const answered = $derived((data?.questions ?? []).filter((q) => q.answer));

  // delete: a box where the idea's folder name (slug) is typed to confirm (ISSUE-086)
  let delOpen = $state(false);
  let delText = $state("");
  let delInput = $state();
  function askDelete() {
    delText = "";
    delOpen = true;
    requestAnimationFrame(() => delInput?.focus());
  }
  async function confirmDelete() {
    if (delText.trim() !== idea.slug) return;
    delOpen = false;
    await act("delete");
  }
  // a job jotted without the picture button: its pictures are here but not in the gallery (#39, ISSUE-216)
  const mediaKind = $derived(store.ideas.find((x) => x.id === id)?.media_kind ?? null);
  // a story video (ISSUE-262): its steps and the storyboard view
  const isFilm = $derived(!!store.ideas.find((x) => x.id === id)?.film);
  let flow = $state(null);
  let boardOpen = $state(false);
  $effect(() => {
    store.ideas;
    if (isFilm) api.filmFlow(id).then((r) => (flow = r.stage)).catch(() => (flow = null));
    else flow = null;
  });
  const madeKind = $derived(media.some((m) => m.kind !== "video") ? "image" : "video");
  async function adopt(kind) {
    try { toast(await api.mediaAdopt(id, kind), "ok", 4500); refresh(); load(); } catch (e) { toast(String(e), "err", 6000); }
  }

  async function act(a) {
    await api.action(id, a);
    toast({ archive: "เก็บแล้ว", restore: "กู้คืนแล้ว", delete: "ลบแล้ว", urgent: "เปลี่ยนความด่วนแล้ว", pin: "ปักหมุดไว้บนสุดของคอลัมน์แล้ว", unpin: "เลิกปักหมุดแล้ว",
      fixing: "ย้ายไปช่องกำลังสร้าง — กด “ใช้ได้แล้ว” เมื่อแก้เสร็จ", works: "ย้ายกลับไปพร้อมใช้แล้ว" }[a] ?? "ok");
    if (a === "delete") store.openIdea = null;
    refresh();
  }
  const tokens = (r) => r.input_tokens + r.output_tokens + r.cache_write;
  // Codex counts cached reads inside input_tokens, Claude apart: what was really new is the input beyond the cache
  // (#39 showed 1060k though 97% was cache, ISSUE-191)
  const fresh = (r) => (r.input_tokens > r.cache_read ? r.input_tokens - r.cache_read : r.input_tokens) + r.output_tokens + r.cache_write;
  const kTok = (n) => `${(n / 1000).toFixed(0)}k`;
</script>

{#if !embedded}<div class="scrim" onclick={() => (store.openIdea = null)} role="presentation"></div>{/if}
<aside class="drawer" class:embedded class:folded={!docsOpen}>
  {#if idea}
    <div class="top">
      <div class="row">
        <span class="idn big" title="เลขไอเดีย ใช้อ้างอิงเวลาสั่งงาน เช่น ia ask {id} …">Idea #{id}</span>
        <span class="chip">{STATUS[idea.status]?.label ?? idea.status}</span>
        {#if running}<span class="chip run"><Icon name="dot" size="0.8em" /> กำลังทำ</span>
        {:else if store.state?.force === id}<span class="chip run"><Icon name="bolt" /> คิวถัดไป — รองานที่รันอยู่จบ</span>{/if}
        <span class="grow"></span>
        <button class="ghost small" onclick={startEdit} title="แก้ข้อความไอเดีย (เช่น กด Enter เร็วไป)"><Icon name="pencil" /> แก้ข้อความ</button>
        <button class="ghost small" onclick={() => api.openFolder(id)} title="เปิดโฟลเดอร์งาน"><Icon name="folder" /></button>
        <button class="ghost small" class:on-power={powerOn} disabled={store.state?.power?.mode === "all"} onclick={togglePower}
          title="โหมดเต็มที่: ใช้โมเดลแรงสุด + effort สูงสุด และทำได้แม้ในเวลางาน (ใช้โควต้าที่กันไว้ให้งานคุณด้วย)"><Icon name="rocket" /> {store.state?.power?.mode === "all" ? "เต็มที่ (ทั้งหมด)" : powerOn ? "เต็มที่: เปิด" : "เต็มที่"}</button>
        <button class="ghost small" class:on-pin={idea.pinned} onclick={() => act(idea.pinned ? "unpin" : "pin")} title="ปักหมุด = ไอเดียที่โฟกัสอยู่ ขึ้นบนสุดของคอลัมน์ในบอร์ด">📌 {idea.pinned ? "เลิกปักหมุด" : "ปักหมุด"}</button>
        {#if idea.status === "ready" || idea.status === "done"}
          {#if idea.fixing}
            <button class="ghost small" onclick={() => act("works")} title="ลองแล้วใช้งานได้ — ย้ายกลับไปช่องพร้อมใช้/จบแล้ว">✓ ใช้ได้แล้ว</button>
          {:else}
            <button class="ghost small" onclick={() => act("fixing")} title="ยังใช้งานไม่ได้จริง — ย้ายไปช่องกำลังสร้างจนกว่าจะกด “ใช้ได้แล้ว”">🔧 ยังต้องแก้</button>
          {/if}
        {/if}
        <button class="ghost small" onclick={() => act("urgent")} title="ด่วน = ขึ้นหัวคิว (ยังรอโควต้า/เวลาว่างตามปกติ) ถ้าอยากเริ่มทันทีให้กด “ทำเลยตอนนี้” ใต้การ์ด"><Icon name={idea.priority > 0 ? "arrowDown" : "bolt"} /> {idea.priority > 0 ? "ไม่ด่วน" : "ด่วน"}</button>
        {#if idea.status === "archived"}
          <button class="ghost small" onclick={() => act("restore")}>กู้คืน</button>
        {:else}
          <button class="ghost small" onclick={() => act("archive")}>เก็บ</button>
        {/if}
        <button class="ghost small" onclick={askDelete} title="ลบไอเดียนี้ (เช่น เผลอกดส่งไป) — บอทจะหยุดทำทันที">ลบ</button>
        {#if embedded}
          <button class="ghost small" onclick={() => onmin?.()} title="ย่อหน้าต่าง (ยังอยู่บนแถบ Workspace)"><Icon name="minimize" /></button>
          <button class="ghost small" onclick={() => onclose?.()} title="เอาออกจาก Workspace (ไม่ได้ลบไอเดีย)"><Icon name="close" /></button>
        {:else}
          <button class="ghost small" onclick={toWorkspace} title="เปิดเป็นหน้าต่างใน Workspace — เต็มจอ สลับกับไอเดียอื่นได้"><Icon name="windows" /></button>
          <button class="ghost small" onclick={() => (store.openIdea = null)}><Icon name="close" /></button>
        {/if}
      </div>
      {#if editing}
        <div class="editbox">
          <div class="small faint">แก้ข้อความไอเดียที่จดไว้ตอนแรก (สิ่งที่อยากได้) — ไม่ใช่การสั่งงาน AI · จะสั่งให้แก้งาน ใช้กล่องแชตด้านล่าง</div>
          <textarea class="edit" rows="6" bind:value={draft} onkeydown={(e) => e.key === "Escape" && (editing = false)}></textarea>
          <div class="row small">
            <button class="primary" onclick={saveEdit} disabled={!draft.trim()}>บันทึกข้อความใหม่</button>
            <button onclick={() => (editing = false)}>ยกเลิก</button>
          </div>
          <div class="small faint">ขึ้นต้น ! = ด่วน · ? = ขอแค่ research · ถ้า AI ยังไม่เริ่มลงลึก จะตีความใหม่และตั้งชื่อโฟลเดอร์ใหม่ตามข้อความนี้</div>
        </div>
      {:else}
        <h1>{idea.title}</h1>
      {/if}
      <div class="row wrap">
        <Intents intents={idea.intents} />
        {#if idea.verdict}<span class="chip v">{idea.verdict}</span>{/if}
      </div>
      {#if idea.summary}<p class="summary">{idea.summary}</p>{/if}
      {#if isFilm}
        <div class="film row wrap">
          <StepBar {flow} />
          <button class={flow?.waiting ? "small primary" : "small"} onclick={() => (boardOpen = true)}><Icon name="film" /> {flow?.waiting ? "ดูและอนุมัติ" : "ดูสตอรี่บอร์ด"}</button>
        </div>
        {#if boardOpen}<StoryFlow {id} onclose={() => (boardOpen = false)} />{/if}
      {/if}
      {#if !mediaKind && media.length}
        <div class="adopt small"><Icon name="image" /> {madeKind === "video" ? `ไอเดียนี้มีวิดีโอ ${media.length} ไฟล์ แต่ยังไม่อยู่ในแกลเลอรี` : `ไอเดียนี้มีภาพ ${media.length} ไฟล์ แต่ยังไม่อยู่ในแกลเลอรี`}
          <button class="small primary" onclick={() => adopt(madeKind)} title="ย้ายโฟลเดอร์ไปไว้กับงานภาพ/วิดีโอ และให้ขึ้นในแกลเลอรี — ไม่ได้สร้างใหม่ ไม่ใช้ token">ย้ายไปแกลเลอรี</button></div>
      {/if}
      <div class="row small"><div class="pb grow"><i style="width:{progress(idea)}%"></i></div><b>{progress(idea)}%</b></div>
      <Languages {id} stamp={idea.updated} />
      {#if fixing(idea)}<div class="small faint">🔧 กำลังแก้ตามที่สั่ง — % นี้นับเฉพาะขั้นที่บอทเดินมาแล้ว งานที่สั่งในแชตดูความคืบหน้าในกล่องแชตด้านล่าง</div>{/if}
      {#if idea.recipe.length}
        <div class="stepper">
          {#each stepGroups(idea.recipe, idea.stage_idx, idea.status === "active") as g, gi}
            <div class="st" class:done={g.done} class:now={g.now}>
              <span class="n">{#if g.done}<Icon name="check" />{:else}{gi + 1}{/if}</span>{stageLabel(g.key)}{#if g.count > 1} ×{g.count}{/if}
            </div>
          {/each}
        </div>
      {/if}
      <div class="row small"><span class="faint">เก็บในชุด</span><Scope value={idea.scope ?? "personal"} onchange={saveScope} /></div>
      <div class="airow">
        <IdeaAi bind:value={aiVal} onchange={saveAi} />
        <span class="small teamrow" title="ให้ทีมแบ่งงานที่แยกกันได้ทำพร้อมกัน — เสร็จเร็วขึ้นกับงานใหญ่ แต่ใช้โควต้าเร็วขึ้น งานเล็กหัวหน้าทำเอง · หัวหน้าเป็น AI ตัวไหนก็ได้ที่รับเครื่องมือ (MCP)">
          <TeamPick value={team} text={idea.title + " " + (idea.body ?? "")} onchange={saveTeam} />
        </span>
      </div>
      {#if team}<TeamCard {id} {team} />{/if}
      <Actions {idea} />
      <!-- the bot's run of this idea, live (the same panel as on the morning page), for every AI -->
      {#if running}<LiveLog />
      {:else if idea.status === "active" || idea.status === "inbox"}
        <div class="botstate small">
          {#if lastRun}
            <div><span class="faint">รอบล่าสุด:</span> {stageLabel(lastRun.stage)} · <b class="st-{lastRun.status}">{RESULT[lastRun.status] ?? lastRun.status}</b>
              {#if lastRun.ended} · จบ {clock(lastRun.ended)} ({Math.max(1, Math.round((lastRun.ended - lastRun.started) / 60))} นาที){/if}
              {#if lastRun.model_label || lastRun.model}· {lastRun.model_label || lastRun.model}{/if}</div>
            {#if lastRun.error && lastRun.status !== "ok"}<div class="faint err">{lastRun.error.slice(0, 260)}</div>
            {:else if lastRun.status === "cancelled"}<div class="faint">หยุดกลางทาง — มักเพราะเปิดแชตของไอเดียนี้ (บอทหลบให้คุณคุย) หรือกดหยุด/พัก · บอทจะทำขั้นนี้ใหม่เมื่อว่าง</div>{/if}
          {/if}
          {#if waitText}<div><span class="faint">ตอนนี้:</span> {waitText}</div>{/if}
          {#if held && !store.state?.paused}<div><button class="small primary" onclick={resumeBot}><Icon name="play" /> ให้บอททำขั้นที่เหลือต่อตอนนี้</button></div>{/if}
          {#if !held && !chatHolds && store.state?.current && store.state.current.idea_id !== id && store.state.force !== id && !store.state.paused && idea.status !== "done"}<div><button class="small" onclick={nextUp}><Icon name="play" /> ทำไอเดียนี้ต่อจากงานที่รันอยู่</button></div>{/if}
        </div>
      {/if}
      <AttachList {id} />
      <AskAI {id} />
      {#if openQs.length}<div class="qs">{#each openQs as q (q.id)}<Question {q} />{/each}</div>{/if}
      {#if idea.needs.length}
        <div class="needs small"><b>ต้องการจากคุณ</b><ul>{#each idea.needs as n}<li>{n}</li>{/each}</ul></div>
      {/if}
    </div>

    <div class="tabs">
      {#each tabs as t}<button class="tab" class:on={docsOpen && tab === t.key} onclick={() => { tab = t.key; setDocs(true); }}>{#if t.icon}<Icon name={t.icon} /> {/if}{t.label}</button>{/each}
      <button class="tab" class:on={docsOpen && tab === "history"} onclick={() => { tab = "history"; setDocs(true); }}>ประวัติ</button>
      <span class="grow"></span>
      <button class="tab fold" onclick={() => setDocs(!docsOpen)} title={docsOpen ? "พับรายงานลง — ให้ภาพรวมและแชตสั่ง AI ได้พื้นที่เต็ม" : "เปิดรายงานขึ้นมา"}>
        <Icon name={docsOpen ? "arrowDown" : "arrowUp"} /> {docsOpen ? "พับลง" : "เปิดรายงาน"}</button>
    </div>

    <div class="body">
      {#if tab === "rounds"}
        <Rounds {id} {rounds} />
      {:else if tab === "media"}
        <p class="small row">
          {#if mediaKind}
            <button class="ghost small" onclick={() => { store.galleryIdea = id; store.page = "gallery"; store.openIdea = null; }}><Icon name="image" /> ดูในแกลเลอรี</button>
            <button class="ghost small" onclick={() => adopt("none")} title="เอาออกจากแกลเลอรี กลับไปอยู่บนบอร์ดเป็นไอเดียปกติ (ไฟล์อยู่ครบ)">ย้ายกลับเป็นไอเดียปกติ</button>
          {:else}
            <button class="small primary" onclick={() => adopt(madeKind)}><Icon name="image" /> ย้ายไปแกลเลอรี</button>
          {/if}
        </p>
        <div class="media">
          {#each media as m, mi (m.name)}
            <button class="mitem" onclick={() => (mediaView = mi)} title={m.prompt ?? m.name}>
              {#if m.preview}<span class="mpic"><img src={m.preview} alt={m.name} />{#if m.kind === "video"}<span class="mplay"><Icon name="play" /></span>{/if}</span>{:else}<span class="mvid"><Icon name={m.kind === "video" ? "film" : "image"} size="2.4em" /></span>{/if}
              <span class="small mname">{m.name}</span>
              <span class="faint small">{ago(m.made)}{m.provider_label || m.provider ? ` · ${m.provider_label || m.provider}` : ""}</span>
            </button>
          {/each}
        </div>
        {#if mediaView >= 0 && media[mediaView]}
          <MediaViewer items={media.map((m) => ({ ...m, job: { id, title: idea?.title } }))} bind:index={mediaView} onclose={() => (mediaView = -1)}
            ondeleted={() => { mediaView = -1; api.mediaList(id).then((r) => (media = r)).catch(() => {}); }} />
        {/if}
      {:else if tab === "history"}
        <h3>รอบการทำงานของบอท</h3>
        <p class="faint small hnote">งานที่บอททำเองตามคิว (ไม่รวมที่สั่งในแชต — ดู “รอบคุยในแชต” ด้านล่าง)</p>
        <table class="runs">
          <thead><tr><th>เวลา</th><th>ขั้น</th><th>บัญชี · โมเดล</th><th>ผล</th><th title="token ที่ใช้จริง · ส่วนที่อ่านซ้ำจากแคชแสดงแยก">tokens</th><th>%สัปดาห์</th></tr></thead>
          <tbody>
            {#each data.runs as r, i}
              {@const day = dayBreak(data.runs, i, (x) => x.started)}
              {#if day}<tr class="dayrow"><td colspan="6"><span>{day}</span></td></tr>{/if}
              <tr title={r.error ?? ""}>
                <td>{hm(r.started)}</td><td>{stageLabel(r.stage)}</td>
                <td title={r.reason ?? ""}>{#if r.power}<Icon name="rocket" /> {/if}{#if r.account_label}<span class="acct">{r.account_label} ·</span> {/if}{r.model_label || r.model}{r.effort ? ` · ${r.effort}` : ""}</td>
                <td class="st-{r.status}">{r.status}</td>
                <td title={`รวม ${kTok(tokens(r))} · อ่านจากแคช ${kTok(r.cache_read ?? 0)} (ถูกกว่ามาก)`}>{kTok(fresh(r))}{#if (r.cache_read ?? 0) > 0}<span class="faint small"> · แคช {kTok(r.cache_read)}</span>{/if}</td>
                <td>{r.week_after != null && r.week_before != null ? `+${(r.week_after - r.week_before).toFixed(1)}` : "—"}</td>
              </tr>
            {:else}<tr><td colspan="6" class="faint">ยังไม่เคยรัน</td></tr>{/each}
          </tbody>
        </table>
        {#if rounds.length}
          <!-- chat rounds go to whichever AI the chat box uses — not the bot's runs above (ISSUE-247) -->
          <h3>รอบคุยในแชต</h3>
          <table class="runs">
            <thead><tr><th>เวลา</th><th>คำสั่ง</th><th title="AI ที่ตอบรอบนั้น — บัญชี · โมเดลที่ใช้จริง (อ่านจาก log ของ AI เมื่อรอบจบ)">บัญชี · โมเดล</th><th title="token ทั้งรอบ รวมที่อ่านจากแคช">tokens</th></tr></thead>
            <tbody>
              {#each rounds.slice(0, 40) as c (c.id)}
                <tr title={c.prompt}>
                  <td>{hm(c.started)}</td>
                  <td class="cp">{(c.prompt || "AI ทำต่อ").replace(/\s+/g, " ").slice(0, 60)}</td>
                  <td>{#if c.ai}{@const [who, ...rest] = c.ai.split(" · ")}{#if rest.length}<span class="acct">{who} ·</span> {rest.join(" · ")}{:else}{who}{/if}{:else}<span class="faint">—</span>{/if}</td>
                  <td class:faint={!(c.tokens > 0)}>{c.tokens > 0 ? kTok(c.tokens) : c.tokens === -3 ? "AI ไม่รายงาน" : "—"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
        {#if made.length}
          <h3>งานสร้างภาพ</h3>
          <table class="runs">
            <thead><tr><th>เวลา</th><th>ทำด้วย</th><th>ไฟล์</th><th>โมเดล</th><th title="token ที่ใช้ — ภาพที่ AI วาดด้วยโค้ดนับทั้งรอบที่ทำภาพนั้น (ใส่ไว้ที่ภาพสุดท้ายของรอบ)">token</th><th>ผล</th></tr></thead>
            <tbody>
              {#each made as m}
                <tr title={m.error || m.prompt}><td>{hm(m.ts)}</td><td>{m.provider_label || "—"}</td><td>{m.file || "—"}</td><td>{m.model || "—"}</td><td class:faint={!(Number(m.tokens) > 0)}>{picTokens(m) || "—"}{#if Number(m.tokens) > 0 && m.tokens_note} <span class="faint small">{m.tokens_note}</span>{/if}</td><td class="st-{m.status}">{m.status}</td></tr>
              {/each}
            </tbody>
          </table>
        {/if}
        {#if data.directives.length}
          <h3>ประวัติคำสั่ง</h3>
          <ul>{#each data.directives as [ts, t]}<li><span class="faint small">{ago(ts)}</span> {t}</li>{/each}</ul>
        {/if}
        {#if answered.length}
          <h3>คำถามที่ตอบแล้ว</h3>
          <ul>{#each answered as q}<li>{q.question} → <b>{q.answer}</b></li>{/each}</ul>
        {/if}
      {:else}
        {@const t = tabs.find((x) => x.key === tab)}
        {#if t}<Markdown text={t.text} {imgsrc} onlink={(h) => api.openReportLink(id, h).catch((e) => toast(String(e), "err"))} />{:else}
          <div class="faint pad">ยังไม่มีเอกสาร — AI จะเขียนรายงานลงที่นี่เมื่อเริ่มทำงาน</div>
        {/if}
      {/if}
    </div>
  {:else}
    <div class="pad faint">กำลังโหลด…</div>
  {/if}
</aside>
{#if delOpen && idea}
  <div class="delwrap" use:lift={true} role="presentation" onclick={(e) => e.target === e.currentTarget && (delOpen = false)}>
    <div class="delbox" role="dialog" aria-modal="true" aria-label="ลบไอเดีย">
      <b class="deltitle"><Icon name="trash" /> ลบไอเดีย #{idea.id}</b>
      <p class="small">“{idea.title}” จะหายจากรายการ บอทหยุดทำทันที และโฟลเดอร์ไอเดียจะถูกย้ายไปที่ <code>workspace/.deleted/</code> (เก็บไว้ 30 วันเผื่อกู้คืน แล้วลบทิ้งเอง)</p>
      <p class="small">พิมพ์ <code class="slug">{idea.slug}</code> เพื่อยืนยัน</p>
      <input bind:this={delInput} bind:value={delText} placeholder={idea.slug} spellcheck="false" autocomplete="off"
        onkeydown={(e) => { if (e.key === "Enter") confirmDelete(); if (e.key === "Escape") delOpen = false; }} />
      <div class="delbar">
        <button type="button" onclick={() => (delOpen = false)}>ยกเลิก</button>
        <button type="button" class="danger-fill" disabled={delText.trim() !== idea.slug} onclick={confirmDelete}>ลบไอเดียนี้</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .adopt { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 6px 10px; margin: 6px 0; border: 1px solid var(--teal); border-radius: 8px; }
  .film { gap: 8px; align-items: center; margin: 4px 0; }
  .media { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: 12px; padding: 4px 0; }
  .mitem { display: flex; flex-direction: column; gap: 4px; align-items: stretch; text-align: left; padding: 6px; border-radius: 10px; background: none; border: 1px solid var(--line, rgba(127,127,127,.2)); cursor: pointer; }
  .mitem img { width: 100%; aspect-ratio: 1; object-fit: cover; border-radius: 6px; }
  .mpic { position: relative; display: block; }
  .mplay { position: absolute; inset: 0; display: grid; place-items: center; color: #fff; font-size: 1.6em; filter: drop-shadow(0 1px 4px rgba(0,0,0,.6)); pointer-events: none; }
  .mvid { display: grid; place-items: center; aspect-ratio: 1; opacity: .6; }
  .mname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .on-power { border-color: var(--amber); color: var(--amber); }
  /* the top part is a height-limited column: its children must not shrink, or the edit box was squeezed to a sliver
     with its text cut in half (ISSUE-166) */
  .top > * { flex-shrink: 0; }
  .editbox { display: flex; flex-direction: column; gap: 8px; }
  .edit { width: 100%; box-sizing: border-box; font: inherit; line-height: 1.5; padding: 8px 10px; border-radius: 8px; min-height: 8em; resize: vertical; }
  .airow { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 20px; }
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, .35); z-index: 20; animation: rise .15s; }
  .drawer { position: fixed; top: 0; right: 0; bottom: 0; width: min(860px, 92vw); background: var(--bg); border-left: 1px solid var(--line); z-index: 21; display: flex; flex-direction: column; animation: slide .2s ease-out; }
  @keyframes slide { from { transform: translateX(30px); opacity: 0 } to { transform: none; opacity: 1 } }
  .top { padding: 18px 26px 14px; display: flex; flex-direction: column; gap: 10px; border-bottom: 1px solid var(--line); max-height: 55vh; overflow: auto; }
  .top h1 { font-size: 22px; }
  .summary { margin: 0; color: var(--text-2); }
  .run { background: var(--teal-bg); color: var(--teal); }
  .v { background: var(--card-2); color: var(--text); font-weight: 600; }
  .pb { height: 8px; background: var(--bg-2); border-radius: 6px; overflow: hidden; }
  .pb i { display: block; height: 100%; background: var(--teal); }
  .stepper { display: flex; flex-wrap: wrap; gap: 6px; }
  .st { display: flex; align-items: center; gap: 6px; font-size: 13px; color: var(--text-3); padding: 3px 10px 3px 4px; border-radius: 999px; background: var(--bg-2); }
  .st .n { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; background: var(--card-2); font-size: 11px; }
  .st.done { color: var(--teal); }
  .st.done .n { background: var(--teal-bg); }
  .st.now { color: var(--text); outline: 1px solid var(--teal); }
  .st.now .n { background: var(--teal); color: #08251c; }
  .qs { display: flex; flex-direction: column; gap: 8px; }
  .needs { background: var(--blue-bg); padding: 8px 12px; border-radius: 8px; }
  .needs ul { margin: 4px 0 0; padding-left: 18px; }
  .tabs { display: flex; gap: 2px; padding: 0 22px; border-bottom: 1px solid var(--line); }
  .tab { border: none; border-bottom: 2px solid transparent; border-radius: 0; padding: 10px 12px; color: var(--text-2); }
  .tab.on { color: var(--text); border-bottom-color: var(--teal); }
  .tab:hover { background: none; color: var(--text); }
  .body { flex: 1; overflow: auto; padding: 8px 26px 40px; }
  .body h3 { margin: 18px 0 8px; }
  .pad { padding: 24px; }
  .runs { width: 100%; border-collapse: collapse; font-size: 13px; }
  .runs th, .runs td { text-align: left; padding: 6px 8px; border-bottom: 1px solid var(--line); }
  /* where the day changes: the date on a quiet row of its own (ISSUE-075) */
  .runs tr.dayrow td { padding: 10px 8px 4px; border-bottom: none; font-size: 11px; color: var(--text-3); font-weight: 600; letter-spacing: 0.02em; }
  .runs th { color: var(--text-3); font-weight: 500; }
  .botstate { display: flex; flex-direction: column; gap: 3px; padding: 8px 12px; background: var(--bg-2); border-radius: 8px; border-left: 3px solid var(--line); }
  .botstate .err { color: var(--red); opacity: 0.85; }
  .st-ok { color: var(--teal); }
  .st-error, .st-interrupted { color: var(--red); }
  .st-timeout, .st-rate_limited, .st-cancelled { color: var(--amber); }
  .on-pin { color: var(--amber); border-color: var(--amber); }
  /* a Workspace window: fills its place; wide enough → overview + chat on the left, documents on the right */
  .drawer.embedded { position: relative; top: auto; right: auto; bottom: auto; width: 100%; height: 100%; z-index: auto; border-left: none; animation: none; }
  .drawer.embedded .top { max-height: 48%; }
  @container ideawin (min-width: 1000px) {
    .drawer.embedded { display: grid; grid-template-columns: minmax(440px, 1fr) minmax(440px, 1.05fr); grid-template-rows: auto minmax(0, 1fr); }
    .drawer.embedded .top { grid-column: 1; grid-row: 1 / span 2; max-height: none; border-bottom: none; border-right: 1px solid var(--line); }
    .drawer.embedded .tabs { grid-column: 2; grid-row: 1; }
    .drawer.embedded .body { grid-column: 2; grid-row: 2; }
    .drawer.embedded.folded { display: flex; }
    .drawer.embedded.folded .top { border-right: none; }
  }
  /* the documents panel folded down: only its tab bar stays, at the bottom */
  .drawer.folded .body { display: none; }
  .drawer.folded .top { max-height: none; flex: 1; border-bottom: 1px solid var(--line); }
  .drawer.folded .tabs { border-bottom: none; }
  .tabs .fold { color: var(--text-3); display: flex; align-items: center; gap: 4px; white-space: nowrap; }
  .tabs .fold:hover { color: var(--teal); }
  .delwrap { position: fixed; inset: 0; z-index: 400; background: rgba(0, 0, 0, 0.55); display: grid; place-items: center; padding: 16px; }
  .delbox { width: min(460px, 100%); background: var(--bg-2); border: 1px solid var(--line); border-radius: 14px; padding: 18px; display: flex; flex-direction: column; gap: 10px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.5); }
  .delbox p { margin: 0; color: var(--text-2); }
  .deltitle { display: flex; align-items: center; gap: 8px; font-size: 16px; color: var(--red); }
  .delbox .slug { user-select: all; color: var(--text); }
  .delbar { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .danger-fill { background: var(--red); border-color: var(--red); color: #fff; }
  .danger-fill:disabled { opacity: 0.4; cursor: not-allowed; }
  @media (max-width: 760px) {
    .drawer:not(.embedded) { width: 100vw; border-left: none; }
  }
  .teamrow { gap: 8px; align-items: center; }
  .runs .acct { color: var(--text-3); }
  .runs .cp { max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hnote { margin: -4px 0 6px; }
</style>
