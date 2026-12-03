<script>
  // A date field that shows the date in the owner's chosen format (ISSUE-259). The browser's own date box always
  // shows the Windows locale (mm/dd/yyyy here), so it stays hidden and only its calendar is opened on click.
  import { fmtDate } from "../lib/datefmt.svelte.js";
  let { value = $bindable(""), id = undefined, max = undefined, min = undefined } = $props();
  let input;
  function open() {
    try { input.showPicker(); } catch { input.focus(); }
  }
</script>

<span class="df">
  <button type="button" class="ghost small" onclick={open} aria-label="เลือกวันที่">{fmtDate(value) || "—"}</button>
  <input bind:this={input} type="date" {id} {min} {max} bind:value tabindex="-1" aria-hidden="true" />
</span>

<style>
  .df { position: relative; display: inline-flex; }
  .df button { border: 1px solid var(--line, #8884); padding: 5px 10px; font-variant-numeric: tabular-nums; }
  /* kept in the layout (showPicker needs a rendered input) but invisible, under the button */
  .df input { position: absolute; inset: 0; opacity: 0; pointer-events: none; width: 100%; }
</style>
