<script>
  import { marked } from "marked";
  import DOMPurify from "dompurify";
  import { openUrl } from "@tauri-apps/plugin-opener";

  // onlink(href): a link to a file (relative like `experiment/x.json`, or an absolute path) — the drawer opens the
  // real file from the idea's folder. Without it such links do nothing rather than send the app's own window to
  // http://tauri.localhost/… (ISSUE-148).
  // imgsrc(path): a picture the report links relatively (`media/cover.png`) as a data URL (ISSUE-183)
  // breaks: a single line break stays a line break (what the owner typed, not a document)
  let { text = "", onlink = null, imgsrc = null, breaks = false } = $props();
  // reports contain web content written by the bot: always sanitize before rendering
  const html = $derived(DOMPurify.sanitize(marked.parse(text ?? "", { gfm: true, breaks }), { FORBID_TAGS: ["style", "form", "iframe"] }));
  let box;

  // relative pictures live in the idea folder, not on the app's web server: ask for them instead
  $effect(() => {
    html;
    if (!imgsrc || !box) return;
    for (const img of box.querySelectorAll("img")) {
      const raw = (img.getAttribute("src") ?? "").trim();
      if (!raw || /^(https?:|data:|blob:)/i.test(raw)) continue;
      img.removeAttribute("src");
      img.alt = img.alt || raw;
      imgsrc(decodeURIComponent(raw)).then((u) => { if (u) img.src = u; }).catch(() => {});
    }
  });

  function click(e) {
    const a = e.target.closest("a");
    if (!a) return;
    const raw = (a.getAttribute("href") ?? "").trim();
    if (!raw) return;
    e.preventDefault();
    if (raw.startsWith("#")) {
      const id = decodeURIComponent(raw.slice(1));
      box?.querySelector(`[id="${CSS.escape(id)}"]`)?.scrollIntoView({ behavior: "smooth", block: "start" });
      return;
    }
    if (/^(https?:|mailto:)/i.test(raw) && !/^https?:\/\/tauri\.localhost/i.test(raw)) {
      openUrl(raw);
      return;
    }
    onlink?.(raw);
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="md" bind:this={box} onclick={click}>{@html html}</div>
