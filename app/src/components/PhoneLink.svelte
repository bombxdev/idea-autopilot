<script>
  // Settings → มือถือ: pair the phone app with one QR scan; it then talks to this PC directly on the same Wi-Fi
  // and through GitHub elsewhere (a VPN such as Tailscale also works but is never asked for: work PCs often forbid it), choosing by itself (lan.rs, ISSUE-266)
  import { onMount } from "svelte";
  import { api } from "../lib/api.js";
  import { toast } from "../lib/store.svelte.js";
  import { ask } from "../lib/dialog.svelte.js";
  import Icon from "./Icon.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";

  let info = $state(null);
  let show = $state(false);

  async function load() {
    try { info = await api.phoneLink(); } catch (e) { toast(String(e), "err"); }
  }
  onMount(() => {
    load();
    const t = setInterval(load, 15000);
    return () => clearInterval(t);
  });

  async function set(key, value) {
    try { await api.setSetting(key, value); toast("บันทึกแล้ว"); load(); } catch (e) { toast(String(e), "err"); }
  }
  async function reset() {
    if (!(await ask("มือถือทุกเครื่องที่จับคู่ไว้จะต่อไม่ได้ จนกว่าจะสแกน QR ใหม่", { title: "เปลี่ยนรหัสจับคู่?", ok: "เปลี่ยนรหัส" }))) return;
    try { info = await api.phoneLinkReset(); show = true; toast("เปลี่ยนรหัสแล้ว — สแกน QR ใหม่ในมือถือ"); } catch (e) { toast(String(e), "err"); }
  }
  async function copy() {
    try { await navigator.clipboard.writeText(info.code); toast("คัดลอกรหัสแล้ว — ไปวางในแอปมือถือ"); } catch (e) { toast(String(e), "err"); }
  }
  function ago(ts) {
    if (!ts) return "";
    const s = Math.max(0, Math.floor(Date.now() / 1000 - ts));
    return s < 60 ? "เมื่อกี้" : s < 3600 ? `${Math.floor(s / 60)} นาทีที่แล้ว` : `${Math.floor(s / 3600)} ชม.ที่แล้ว`;
  }
  // the phone's own GitHub key: a ready-filled "new token" page on github.com, the owner only picks the repo and copies
  // (GitHub's template URLs for fine-grained tokens); a work PC that forbids VPNs needs nothing else for away from home
  function newToken() {
    const owner = (info?.repo || "").split("/")[0];
    const q = new URLSearchParams({ name: "Idea Autopilot phone", description: "Idea Autopilot phone app: read the bot's progress and send ideas", contents: "write" });
    if (owner) q.set("target_name", owner);
    try { openUrl(`https://github.com/settings/personal-access-tokens/new?${q}`); } catch (e) { toast(String(e), "err"); }
  }
  async function saveToken(v) {
    v = v.trim();
    if (v && !/^(github_pat_|ghp_)/.test(v)) { toast("ไม่ใช่ token ของ GitHub — ต้องขึ้นต้นด้วย github_pat_", "err"); return; }
    await set("phone_gh_token", v);
    if (v) { show = true; toast("บันทึกแล้ว — สแกน QR ใหม่ในมือถืออีกครั้ง มือถือจะใช้ได้ทั้งในบ้านและนอกบ้าน"); }
  }
</script>

<div class="card">
  <h2>แอปมือถือ</h2>
  <p class="muted small">มือถือเลือกทางเอง ไม่ต้องตั้งอะไร: อยู่ WiFi เดียวกับคอม → ต่อตรง เห็นความคืบหน้าทันที ไม่มีข้อมูลไปพักที่ไหน · อยู่นอกบ้าน → ผ่านอินเทอร์เน็ต (GitHub) ถ้าตั้งไว้ด้านล่าง</p>
  <div class="row field"><span class="grow">ให้มือถือต่อตรงกับคอมเครื่องนี้<br /><span class="faint small">ทุกข้อความเข้ารหัสด้วยกุญแจใน QR — คนอื่นใน WiFi เดียวกันอ่านไม่ได้</span></span>
    <input type="checkbox" checked={info?.on !== false} onchange={(e) => set("phone_lan", e.target.checked ? "1" : "0")} /></div>

  {#if info?.on}
    <div class="row"><button class="primary" onclick={() => (show = !show)}><Icon name="phone" /> {show ? "ซ่อน QR" : "จับคู่มือถือ"}</button></div>
    {#if show}
      <div class="pair">
        <div class="qr">{@html info.qr}</div>
        <div class="how small">
          <p>สแกนด้วยกล้องมือถือ แล้วแตะเปิดในแอป Idea Autopilot</p>
          <p class="muted">หรือคัดลอกรหัสไปวางในแอป (หน้าเริ่มต้น หรือ อื่นๆ → จับคู่ใหม่)</p>
          <div class="row"><button onclick={copy}><Icon name="copy" /> คัดลอกรหัส</button><button onclick={reset}>เปลี่ยนรหัสจับคู่</button></div>
          <p class="warn">QR นี้เปิดข้อมูลของแอปได้ทั้งหมด — อย่าให้คนอื่นถ่ายไป</p>
        </div>
      </div>
    {/if}
    <div class="kv small">
      <span>ที่อยู่คอม</span><b>{(info.hosts || []).join(", ") || "ไม่พบ WiFi / LAN"} <span class="faint">· พอร์ต {info.port}</span></b>
      <span>มือถือต่อตรงล่าสุด</span><b>{#if info.last_seen}{ago(info.last_seen)} <span class="faint">({info.last_peer})</span>{:else}ยังไม่เคย{/if}</b>
      <span>นอกบ้าน</span><b>{#if info.repo && info.has_gh_token}<Icon name="check" /> พร้อม — ผ่าน GitHub · {info.repo}{:else if info.repo}ยังไม่พร้อม — ทำ 3 ขั้นด้านล่าง{:else}ยังไม่พร้อม — ต้องตั้งโฟลเดอร์ sync เป็น GitHub repo ก่อน (การ์ด หลายเครื่อง ด้านล่าง){/if}</b>
    </div>
    {#if info.repo}
      <div class="steps small">
        <b>ใช้มือถือนอกบ้านได้ด้วย (ทำครั้งเดียว)</b>
        <ol>
          <li><button onclick={newToken}><Icon name="key" /> เปิดหน้าสร้างกุญแจใน GitHub</button> <span class="faint">— กรอกไว้ให้เกือบหมดแล้ว</span></li>
          <li>ที่หัวข้อ Repository access เลือก <b>Only select repositories</b> แล้วเลือก <code>{info.repo}</code> จากนั้นกดปุ่มเขียว <b>Generate token</b> ล่างสุด</li>
          <li>กดคัดลอกกุญแจที่ขึ้นมา แล้ววางในช่องนี้
            <input type="password" style="width:260px" value="" placeholder={info.has_gh_token ? "ตั้งไว้แล้ว — วางใหม่เพื่อเปลี่ยน" : "github_pat_…"} onchange={(e) => saveToken(e.target.value)} /></li>
        </ol>
        <span class="faint">กุญแจนี้ใช้ได้เฉพาะ repo นี้ และอยู่แค่ในคอมกับมือถือของคุณ — มือถือได้ไปพร้อม QR ไม่ต้องพิมพ์ในมือถือ</span>
      </div>
    {/if}
    <p class="faint small">มือถือต่อตรงไม่ได้? ตอนเปิดแอปครั้งแรก Windows อาจถามเรื่อง firewall — กดอนุญาตเครือข่ายส่วนตัว และตั้ง WiFi บ้านเป็นเครือข่ายส่วนตัว (Private)</p>
  {/if}
</div>

<style>
  .pair { display: flex; gap: 18px; align-items: center; flex-wrap: wrap; margin: 10px 0; }
  .qr { background: #fff; padding: 8px; border-radius: 10px; line-height: 0; }
  .qr :global(svg) { width: 220px; height: 220px; }
  .how { flex: 1; min-width: 220px; }
  .how p { margin: 0 0 8px; }
  .steps { background: var(--bg-2, rgba(127, 127, 127, 0.08)); border-radius: 10px; padding: 10px 14px; margin: 10px 0; }
  .steps ol { margin: 6px 0; padding-left: 20px; }
  .steps li { margin: 6px 0; }
  .warn { color: var(--warn, #d97706); }
  .kv { display: grid; grid-template-columns: auto 1fr; gap: 3px 14px; margin-top: 8px; }
  .kv span { color: var(--text-2); }
</style>
