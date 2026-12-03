<script>
  // The five steps of a story video (ISSUE-262): where the job is, and whether it waits for the owner.
  /** flow: { step: 1..5, waiting: bool } */
  let { flow = null, compact = false } = $props();
  const STEPS = ["เรื่องย่อ", "สตอรี่บอร์ด + บทพูด", "อนุมัติ", "ทำวิดีโอ", "ผลงาน"];
  const step = $derived(flow?.step ?? 0);
</script>

{#if step}
  <ol class="steps" class:compact aria-label="ขั้นของงานวิดีโอ">
    {#each STEPS as s, i}
      {@const n = i + 1}
      <li class:done={n < step || (n === 5 && step === 5)} class:now={n === step && step < 5} class:wait={n === step && flow?.waiting}>
        <span class="dot">{n < step || (n === 5 && step === 5) ? "✓" : n}</span>
        {#if !compact || n === step}<span class="lbl">{s}{#if n === step && step < 5}{flow?.waiting ? " · รอคุณ" : " · บอทกำลังทำ"}{/if}</span>{/if}
      </li>
    {/each}
  </ol>
{/if}

<style>
  .steps { list-style: none; display: flex; flex-wrap: wrap; gap: 4px; margin: 0; padding: 0; font-size: 12px; }
  .steps li { display: flex; align-items: center; gap: 5px; padding: 3px 9px 3px 4px; border-radius: 999px; border: 1px solid var(--line); color: var(--muted, #888); }
  .dot { width: 18px; height: 18px; border-radius: 50%; display: inline-flex; align-items: center; justify-content: center; background: var(--bg); font-weight: 600; font-size: 11px; }
  .steps li.done { color: var(--text); }
  .steps li.done .dot { background: var(--teal, #2dd4bf); color: #fff; }
  .steps li.now { border-color: var(--teal, #2dd4bf); color: var(--text); }
  .steps li.now .dot { background: var(--teal, #2dd4bf); color: #fff; }
  .steps li.wait { border-color: var(--amber, #f59e0b); background: color-mix(in srgb, var(--amber, #f59e0b) 12%, transparent); }
  .steps li.wait .dot { background: var(--amber, #f59e0b); }
  .compact li:not(.now):not(.wait) { padding: 3px 4px; }
</style>
