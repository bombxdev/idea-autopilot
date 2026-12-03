<script>
  // Newer versions of the AIs' programs (Gemini CLI, Codex, Claude Code…): one bar, one button. The update runs in the
  // background; when it cannot, the cause and the steps to do it by hand stay here (ISSUE-209).
  import { onMount } from "svelte";
    import { api, listen } from "../lib/api.js";
  import { toast } from "../lib/store.svelte.js";
  import Icon from "./Icon.svelte";

  let u = $state({ items: [] });
  let job = $state({ state: "idle", mode: "" });
  let later = $state(new Set());
  let hideErr = $state(false);

  const LATER_KEY = "cli-update-later";
  try { later = new Set(JSON.parse(localStorage.getItem(LATER_KEY) || "[]")); } catch {}

  async function load() {
    try { u = await api.cliUpdates(); } catch {}
    try {
      const j = await api.cliInstallStatus();
      if (j.mode === "update") job = j;
    } catch {}
  }
  onMount(() => {
    load();
    const un = [listen("cli-updates", load), listen("cli-install", async () => {
      const was = job.state;
      await load();
      if (was === "running" && job.state === "ok") toast(job.message, "ok", 6000);
    })];
    return () => un.forEach((p) => p.then((f) => f()));
  });

  const due = $derived((u.items ?? []).filter((i) => i.newer && !i.cannot && !later.has(`${i.kind}@${i.latest}`)));
  const running = $derived(job.state === "running" && job.mode === "update");
  const failed = $derived(job.state === "error" && job.mode === "update" && !hideErr);
  const label = (k) => (u.items ?? []).find((i) => i.kind === k)?.label ?? k;

  async function update(kinds, registry = null) {
    hideErr = false;
    try {
      job = { state: "running", mode: "update", kind: kinds[0], lines: [] };
      await api.cliUpdateStart(kinds, registry);
      poll();
    } catch (e) {
      job = { state: "idle", mode: "" };
      toast(String(e), "err", 6000);
    }
  }
  async function poll() {
    try { job = await api.cliInstallStatus(); } catch {}
    if (job.state === "running") setTimeout(poll, 1500);
    else { await load(); if (job.state === "ok") toast(job.message, "ok", 6000); }
  }
  function skip(i) {
    later = new Set([...later, `${i.kind}@${i.latest}`]);
    try { localStorage.setItem(LATER_KEY, JSON.stringify([...later])); } catch {}
  }
  async function copy(cmd) {
    try { await navigator.clipboard.writeText(cmd); toast("คัดลอกคำสั่งแล้ว"); } catch { toast(cmd, "ok", 9000); }
  }
</script>

{#if running}
  <div class="clibar">
    <Icon name="hourglass" /> <b>กำลังอัปเดต {label(job.kind)}…</b>
    <span class="faint small">ทำอยู่เบื้องหลัง ใช้แอปต่อได้ตามปกติ — เสร็จแล้วจะแจ้งเตือน</span>
  </div>
{:else if failed}
  <div class="clibar err">
    <div class="row wrap">
      <Icon name="warning" /> <b>{job.message}</b>
      <button class="small primary" onclick={() => update([job.kind])}><Icon name="refresh" /> ลองอีกครั้ง</button>
      {#if job.net}<button class="small" onclick={() => update([job.kind], "https://registry.npmmirror.com")}>ลองผ่าน npmmirror</button>{/if}
      <span class="grow"></span>
      <button class="small ghost" onclick={() => (hideErr = true)} aria-label="ซ่อน"><Icon name="close" /></button>
    </div>
    {#if job.cause}<div class="small"><b>สาเหตุ:</b> {job.cause}</div>{/if}
    {#if job.steps?.length}
      <div class="small"><b>วิธีแก้:</b></div>
      <ol class="small steps">
        {#each job.steps as s}<li><span>{s.text}</span>{#if s.cmd}<span class="cmd"><code>{s.cmd}</code><button class="ghost tiny" title="คัดลอกคำสั่ง" onclick={() => copy(s.cmd)}><Icon name="copy" /></button></span>{/if}</li>{/each}
      </ol>
    {/if}
    {#if job.lines?.length}<details class="small"><summary class="faint">ข้อความจากคำสั่ง</summary><pre class="log">{job.lines.slice(-12).join("\n")}</pre></details>{/if}
  </div>
{:else if due.length}
  <div class="clibar">
    <Icon name="download" />
    <b>มีเวอร์ชันใหม่ของโปรแกรม AI:</b>
    {#each due as i (i.kind)}
      <span class="item" title={`คำสั่งที่จะรัน: ${i.command}`}>{i.label} <span class="faint">{i.current} → </span><b>{i.latest}</b>
        <button class="small primary" onclick={() => update([i.kind])}>อัปเดต</button>
        <button class="small ghost" title="ไม่ต้องเตือนรุ่นนี้อีก" onclick={() => skip(i)}>ไว้ทีหลัง</button>
      </span>
    {/each}
    {#if due.length > 1}<button class="small primary" onclick={() => update(due.map((i) => i.kind))}>อัปเดตทั้งหมด</button>{/if}
  </div>
{/if}

<style>
  .clibar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 12px; margin: 0 0 10px; border-radius: 10px; background: var(--card-2); border: 1px solid var(--teal); font-size: 13px; }
  .clibar.err { border-color: var(--red); flex-direction: column; align-items: stretch; gap: 6px; }
  .item { display: inline-flex; align-items: center; gap: 6px; padding: 2px 4px 2px 10px; border: 1px solid var(--line); border-radius: 8px; }
  .steps { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 4px; }
  .steps li { display: flex; flex-direction: column; gap: 2px; }
  .cmd { display: inline-flex; align-items: center; gap: 4px; }
  .cmd code { user-select: all; word-break: break-all; }
  .log { max-height: 160px; overflow: auto; white-space: pre-wrap; font-size: 11px; margin: 4px 0 0; }
  .grow { flex: 1; }
</style>
