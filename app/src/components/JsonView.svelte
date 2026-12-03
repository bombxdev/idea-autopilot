<script>
  // A JSON value as a small tree (ISSUE-227): objects and arrays fold and unfold, keys / text / numbers have their own
  // quiet colours, and a folded branch says what is inside ("shots [10]", "cast {5}") so the structure reads first.
  import JsonView from "./JsonView.svelte";

  /** value: any JSON value · name: its key (or index) · depth: how deep · open: start unfolded */
  let { value, name = null, depth = 0, open = depth < 1 } = $props();

  const kind = $derived(Array.isArray(value) ? "array" : value === null ? "null" : typeof value);
  const entries = $derived(kind === "array" ? value.map((v, i) => [i, v]) : kind === "object" ? Object.entries(value) : []);
  let shown = $state(open);

  // a hint of what is inside a folded branch: the first short text found (a title, a caption, a name)
  function hint(v) {
    if (Array.isArray(v)) return "";
    for (const k of ["title", "caption", "name", "text", "say", "narrate", "message"]) {
      const x = v?.[k];
      if (typeof x === "string" && x.trim()) return x.length > 48 ? x.slice(0, 48) + "…" : x;
      if (x && typeof x === "object" && typeof x.text === "string") return x.text.length > 48 ? x.text.slice(0, 48) + "…" : x.text;
    }
    return "";
  }
</script>

<div class="row-j" style="--d:{depth}">
  {#if kind === "object" || kind === "array"}
    <button type="button" class="fold" onclick={() => (shown = !shown)} aria-expanded={shown}>
      <span class="tw">{shown ? "▾" : "▸"}</span>
      {#if name !== null}<span class={typeof name === "number" ? "idx" : "key"}>{name}</span>{/if}
      <span class="br">{kind === "array" ? `[${entries.length}]` : `{${entries.length}}`}</span>
      {#if !shown && hint(value)}<span class="hint">{hint(value)}</span>{/if}
    </button>
    {#if shown}
      {#each entries as [k, v] (k)}
        <JsonView value={v} name={k} depth={depth + 1} />
      {/each}
    {/if}
  {:else}
    <span class="leaf">
      {#if name !== null}<span class={typeof name === "number" ? "idx" : "key"}>{name}</span><span class="colon">:</span>{/if}
      <span class={kind}>{kind === "string" ? value : String(value)}</span>
    </span>
  {/if}
</div>

<style>
  .row-j { padding-left: calc(var(--d) * 14px); line-height: 1.55; font-size: 12px; }
  .row-j:first-child { padding-left: 0; }
  .fold { all: unset; cursor: pointer; display: inline-flex; gap: 6px; align-items: baseline; max-width: 100%; }
  .fold:hover .key { text-decoration: underline; }
  .fold:focus-visible { outline: 1px solid var(--teal, #2dd4bf); border-radius: 3px; }
  .tw { width: 10px; color: var(--text-3, #888); }
  .key { color: var(--teal, #2dd4bf); }
  .idx { color: var(--text-3, #888); font-variant-numeric: tabular-nums; }
  .colon { color: var(--text-3, #888); margin-right: 6px; }
  .br { color: var(--text-3, #888); font-family: ui-monospace, Consolas, monospace; }
  .hint { color: var(--text-2, #aaa); opacity: 0.75; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .leaf { overflow-wrap: anywhere; }
  .string { color: var(--text, #ddd); }
  .number { color: #e9b45a; font-variant-numeric: tabular-nums; }
  .boolean, .null { color: #c792ea; }
</style>
