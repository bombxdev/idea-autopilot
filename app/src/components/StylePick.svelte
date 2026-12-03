<script>
  // The "เครื่องมือ" picker of the jot box as a list with a small sample of each style (ISSUE-231): a plain <select>
  // cannot show pictures, and a name like "Rubber hose 1930s" says little until you see one. The samples are real
  // frames the app's own engine made from short sample lines (src/assets/style-previews), so they show what you get.
  import Icon from "./Icon.svelte";

  let { value, groups, groupLabel, about = {}, kind = "image", onpick } = $props();

  const files = import.meta.glob("../assets/style-previews/*.jpg", { eager: true, query: "?url", import: "default" });
  const SAMPLE = Object.fromEntries(Object.entries(files).map(([p, u]) => [p.split("/").pop().replace(/\.jpg$/, ""), u]));
  const ICON = { auto: "sparkle", code: "code", html: "sparkle", slides: "layers", manim: "chart", motion: "palette" };

  let open = $state(false);
  let at = $state(-1);
  let box;
  let list = $state();

  const flat = $derived(groups.flatMap((g) => g.items));
  const current = $derived(flat.find((c) => c.id === value));

  function choose(c) {
    if (!c?.ready) return;
    onpick(c.id);
    open = false;
  }
  function toggle() {
    open = !open;
    if (open) {
      at = flat.findIndex((c) => c.id === value);
      queueMicrotask(() => list?.querySelector(".on")?.scrollIntoView({ block: "nearest" }));
    }
  }
  function key(e) {
    if (!open) {
      if (["ArrowDown", "Enter", " "].includes(e.key)) { e.preventDefault(); toggle(); }
      return;
    }
    if (e.key === "Escape") { e.preventDefault(); open = false; return; }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      let i = at;
      for (let n = 0; n < flat.length; n++) {
        i = (i + step + flat.length) % flat.length;
        if (flat[i].ready) break;
      }
      at = i;
      queueMicrotask(() => list?.querySelectorAll(".opt")[at]?.scrollIntoView({ block: "nearest" }));
    }
    if (e.key === "Enter") { e.preventDefault(); choose(flat[at]); }
  }
  function outside(e) {
    if (open && box && !box.contains(e.target)) open = false;
  }
</script>

<svelte:window onpointerdown={outside} />

<div class="sp" bind:this={box}>
  <button type="button" class="trig" onclick={toggle} onkeydown={key} aria-haspopup="listbox" aria-expanded={open}>
    {#if SAMPLE[value]}<img class="mini" src={SAMPLE[value]} alt="" />{:else}<Icon name={ICON[value] ?? (kind === "video" ? "film" : "image")} />{/if}
    <span class="cur">{current?.label ?? value}</span>
    <Icon name="chevronDown" size="0.9em" />
  </button>
  {#if open}
    <div class="pop" role="listbox" bind:this={list} tabindex="-1" onkeydown={key}>
      {#each groups as g (g.id)}
        {#if g.id}<div class="gh">{groupLabel(g.id)}</div>{/if}
        {#each g.items as c (c.id)}
          {@const i = flat.indexOf(c)}
          <button type="button" class="opt" class:on={c.id === value} class:hi={i === at} class:tall={kind === "video" && SAMPLE[c.id]}
            role="option" aria-selected={c.id === value} disabled={!c.ready} onclick={() => choose(c)} onpointerenter={() => (at = i)}>
            <span class="th">
              {#if SAMPLE[c.id]}<img src={SAMPLE[c.id]} alt="" loading="lazy" />{:else}<Icon name={ICON[c.id] ?? (kind === "video" ? "film" : "image")} size="1.4em" />{/if}
            </span>
            <span class="tx">
              <b>{c.label}</b>
              {#if !c.ready}<span class="why">{c.why}</span>{:else if about[c.id]}<span class="ab">{about[c.id]}</span>{/if}
            </span>
          </button>
        {/each}
      {/each}
    </div>
  {/if}
</div>

<style>
  .sp { position: relative; min-width: 0; flex: 1; max-width: 340px; }
  .trig { display: flex; align-items: center; gap: 6px; width: 100%; padding: 4px 8px; border: 1px solid var(--line); border-radius: 8px;
    background: var(--bg-2); color: var(--text); cursor: pointer; font: inherit; text-align: start; }
  .trig:hover, .trig[aria-expanded="true"] { border-color: var(--teal); }
  .cur { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mini { width: 22px; height: 22px; border-radius: 4px; object-fit: cover; flex: none; }
  .pop { position: absolute; z-index: 60; top: calc(100% + 4px); left: 0; width: min(460px, 90vw); max-height: min(70vh, 560px); overflow-y: auto;
    background: var(--card); border: 1px solid var(--line-2); border-radius: 12px; padding: 6px; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35); white-space: normal; }
  .gh { font-size: 12px; font-weight: 600; color: var(--text-3); padding: 8px 8px 4px; }
  .opt { display: flex; align-items: center; gap: 10px; width: 100%; padding: 5px 8px; border: 0; border-radius: 8px; background: none;
    color: var(--text); cursor: pointer; text-align: start; font: inherit; }
  .opt.hi { background: var(--bg-2); }
  .opt.on { background: var(--teal-bg); }
  .opt:disabled { opacity: 0.45; cursor: default; }
  .th { flex: none; width: 56px; height: 56px; border-radius: 6px; overflow: hidden; background: var(--bg); display: flex; align-items: center;
    justify-content: center; color: var(--text-3); border: 1px solid var(--line); }
  .tall .th { width: 40px; height: 70px; }
  .th img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .tx { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .tx b { font-weight: 500; font-size: 13px; }
  .ab, .why { font-size: 12px; color: var(--text-3); line-height: 1.35; }
  .why { color: var(--amber); }
</style>
