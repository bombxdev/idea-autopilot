<script>
  // The week's quota of every account in four plain parts (ISSUE-193): one overall bar (window accounts only), one bar
  // per account, and pay-as-you-go / daily-limit accounts in words. Replaces the old four tiles of one unnamed account.
  import { onMount } from "svelte";
  import { store } from "../lib/store.svelte.js";
  import { clock } from "../lib/api.js";
  import { qv, loadQv, isShown } from "../lib/quotaview.svelte.js";
  import { PARTS, hasWeek, words, overall, todayLine } from "../lib/quota.js";

  let { compact = false } = $props();
  onMount(loadQv);

  const all = $derived((store.state?.quota ?? []).filter((a) => isShown(a.id)));
  const win = $derived(all.filter(hasWeek));
  const other = $derived(all.filter((a) => !hasWeek(a)));
  const total = $derived(overall(win));
  const lead = $derived(total?.parts ?? win[0]?.parts ?? null);
</script>

{#snippet bar(p, big)}
  <div class="bar" class:big role="img" aria-label={PARTS.map(([k, l]) => `${l} ${p[k]}%`).join(" · ")}>
    {#each PARTS as [k, l, hint] (k)}{#if p[k] > 0}<i class="p-{k}" style="width:{p[k]}%" title="{l} {p[k]}% — {hint}"></i>{/if}{/each}
  </div>
{/snippet}

<section class="qb" class:compact>
  {#if !all.length}
    <p class="faint small">ยังไม่มีบัญชี AI — เพิ่มได้ที่ ตั้งค่า → บัญชี AI</p>
  {:else}
    {#if lead}
      <div class="head">
        <div>
          <span class="lbl">{total ? `รวม ${total.count} บัญชี · บอทใช้ได้อีก` : `${win[0].label} · บอทใช้ได้อีก`}</span>
          <span class="num">{lead.left}%</span>
          <span class="faint small">{todayLine(lead)}</span>
        </div>
        {#if !compact}
          <div class="legend small">
            {#each PARTS as [k, l, hint] (k)}<span title={hint}><i class="dot p-{k}"></i>{l} {lead[k]}%</span>{/each}
          </div>
        {/if}
      </div>
      {@render bar(lead, true)}
    {/if}

    {#if !compact && (total || other.length)}
      <div class="rows">
        {#if total}
          {#each win as a (a.id)}
            <div class="row" title={PARTS.map(([k, l]) => `${l} ${a.parts[k]}%`).join(" · ")}>
              <span class="name">{#if a.active}<i class="live" title="บอทใช้บัญชีนี้อยู่"></i>{/if}{a.label}</span>
              {@render bar(a.parts, false)}
              <span class="small">บอทใช้ได้อีก <b>{a.parts.left}%</b></span>
              <span class="faint small">{a.reserve_pct != null ? `กันไว้ ${a.reserve_pct}%` : "กันไว้อัตโนมัติ"}{a.reset ? ` · รีเซ็ต ${clock(a.reset)}` : ""}</span>
            </div>
          {/each}
        {/if}
        {#each other as a (a.id)}
          <div class="row">
            <span class="name">{#if a.active}<i class="live" title="บอทใช้บัญชีนี้อยู่"></i>{/if}{a.label}</span>
            <span class="words faint small">{words(a)}</span>
          </div>
        {/each}
      </div>
      <p class="note faint small">
        {#if total}กราฟรวมนับเฉพาะบัญชีที่มีโควต้าราย 5 ชม./รายสัปดาห์{#if other.length}{" — บัญชีจ่ายตามใช้หรือลิมิตรายวันไม่นับรวม"}{/if} · {/if}
        บอทใช้ = ทุกอย่างที่สั่งผ่าน Idea Autopilot (รวมแชตจากแอป มือถือ Telegram) · ตั้ง “กันไว้ให้คุณ” แยกบัญชีได้ที่ ตั้งค่า → บัญชี AI
      </p>
    {/if}
  {/if}
</section>

<style>
  .qb { background: var(--card); border: 1px solid var(--line); border-radius: 14px; padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
  .qb.compact { padding: 10px 12px; gap: 6px; }
  .head { display: flex; justify-content: space-between; align-items: flex-end; gap: 12px; flex-wrap: wrap; }
  .head > div:first-child { display: flex; flex-direction: column; gap: 2px; }
  .lbl { color: var(--text-2); font-size: 13px; }
  .num { font-size: 30px; font-weight: 700; line-height: 1.1; color: var(--teal); }
  .compact .num { font-size: 22px; }
  .legend { display: flex; flex-wrap: wrap; gap: 4px 14px; color: var(--text-2); }
  .legend span { display: inline-flex; align-items: center; gap: 5px; }
  .dot { width: 10px; height: 10px; border-radius: 3px; display: inline-block; }
  .bar { display: flex; height: 8px; border-radius: 999px; overflow: hidden; background: var(--line); }
  .bar.big { height: 12px; }
  .bar i { display: block; height: 100%; }
  .p-you { background: #7b8aa6; }
  .p-bot { background: var(--teal); }
  .p-keep { background: var(--amber); }
  .p-left { background: color-mix(in srgb, var(--teal) 25%, transparent); }
  .rows { display: flex; flex-direction: column; gap: 8px; }
  .row { display: grid; grid-template-columns: minmax(120px, 200px) 1fr auto auto; gap: 10px; align-items: center; }
  .row .words { grid-column: 2 / -1; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; display: inline-flex; align-items: center; gap: 6px; }
  .live { width: 8px; height: 8px; border-radius: 50%; background: var(--teal); flex: none; }
  .note { margin: 0; }
  @media (max-width: 700px) { .row { grid-template-columns: 1fr; gap: 4px; } .row .words { grid-column: auto; } }
</style>
