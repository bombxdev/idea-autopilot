// Idea Autopilot animation engine (ISSUE-220): one scene JSON (window.SCENE) → a 1080×1920 film, drawn on a canvas
// as a pure function of time (window.__frame(t)), so the app can take every frame in order over DevTools.
// Looks: "ink" (stickman story), "podcast", "chalk" (chalkboard lesson), "rubberhose" (1930s cartoon);
// 3D looks drawn by world3d.js under this canvas: "block" (Blockfilm), "toon" (Cartoon 3D + physics), "retro" (Retro FPS), "obby" (R6-style blocky avatars, ISSUE-261).
// The character rig, face presets, IK and the keyframe / grain helpers are adapted from claude-animation-skills
// by Artem Novitckii — MIT License, see LICENSE-claude-animation-skills.txt.
// The rules behind the numbers are in docs/MEDIA-THEORY.md.
(() => {
  const W = 1080, H = 1920, FPS = 30, TAU = Math.PI * 2;
  // ISSUE-260: the voice starts this long after a cut (a cut lands in the pause just before the first word)
  const LEAD = .12;
  const FONT = "'IBM Plex Sans Thai','Leelawadee UI',Tahoma,sans-serif";
  const S = window.SCENE || { shots: [] };
  const LOOK = ['ink', 'podcast', 'chalk', 'rubberhose', 'block', 'toon', 'retro', 'obby', 'top'].includes(S.look) ? S.look : 'ink';
  const THEMES = {
    ink: { paper: '#fbf8f1', ink: '#221c22', head: '#f6f2ea', headSh: '#dcd5ca', accent: '#e0392f', text: '#221c22' },
    podcast: { paper: '#161925', ink: '#221c22', head: '#f6f2ea', headSh: '#dcd5ca', accent: '#f2b52a', text: '#f3f3f3' },
    chalk: { paper: '#24402f', ink: '#f2efe4', head: null, headSh: null, accent: '#ffd84a', text: '#f2efe4' },
    rubberhose: { paper: '#efe9dc', ink: '#141414', head: '#f4efe4', headSh: '#d6cfc0', accent: '#141414', text: '#141414' },
    block: { paper: '#8ecbff', ink: '#221c22', head: '#f6f2ea', headSh: '#dcd5ca', accent: '#ffd23a', text: '#221c22' },
    obby: { paper: '#9fd3ff', ink: '#1d232b', head: '#f6f2ea', headSh: '#dcd5ca', accent: '#00a2ff', text: '#1d232b' },
    toon: { paper: '#ffd6e7', ink: '#2a1f3a', head: '#ffe0c7', headSh: '#f1c9ad', accent: '#ff5d8f', text: '#2a1f3a' },
    top: { paper: '#141821', ink: '#141414', head: '#f6f2ea', headSh: '#dcd5ca', accent: '#ffd23a', text: '#ffffff' },
    retro: { paper: '#0b0b0d', ink: '#141414', head: '#f6f2ea', headSh: '#dcd5ca', accent: '#e8402a', text: '#f3f3f3' },
  };
  const T = THEMES[LOOK];
  // ISSUE-260: the bodies drawn on twos (12 drawings a second, a hand-drawn feel) in the old-cartoon look or when the
  // scene asks (twos: true); motion blur of MB moments inside half a frame unless the scene turns it off (blur: false)
  const TWOS = S.twos === true || (LOOK === 'rubberhose' && S.twos !== false);
  const MB = S.blur === false ? 1 : 4, SHUTTER = .5;
  const INK = T.ink;

  // ---------- helpers ----------
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const inv = (a, b, v) => clamp((v - a) / (b - a));
  const ease = t => t < .5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  const easeOut = t => 1 - Math.pow(1 - t, 3);
  const easeIn = t => t * t * t;
  const backOut = t => { const c1 = 1.9, c3 = c1 + 1; return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2); };
  function rng(seed) { let s = (seed >>> 0) || 1; return () => { s ^= s << 13; s ^= s >>> 17; s ^= s << 5; return ((s >>> 0) % 100000) / 100000; }; }
  function hash(str) { let h = 2166136261; for (const c of String(str)) { h ^= c.codePointAt(0); h = Math.imul(h, 16777619); } return h >>> 0; }
  function shake(t, amp, seed = 0) {
    return [amp * (Math.sin(t * 13.1 + seed) * .6 + Math.sin(t * 7.3 + 1.3 + seed) * .4), amp * (Math.sin(t * 11.7 + 2.1 + seed) * .6 + Math.sin(t * 5.9 + .4 + seed) * .4)];
  }
  function circle(c, x, y, r) { c.beginPath(); c.arc(x, y, Math.max(.01, r), 0, TAU); }
  function ellipse(c, x, y, rx, ry, rot = 0) { c.beginPath(); c.ellipse(x, y, Math.max(.01, rx), Math.max(.01, ry), rot, 0, TAU); }
  function fs(c, fill, lw, stroke = INK) {
    if (fill) { c.fillStyle = fill; c.fill(); }
    if (lw > 0) { c.lineWidth = lw; c.strokeStyle = stroke; c.lineJoin = 'round'; c.lineCap = 'round'; c.stroke(); }
  }
  function line(c, x1, y1, x2, y2, lw, col = INK) { c.beginPath(); c.moveTo(x1, y1); c.lineTo(x2, y2); c.lineWidth = lw; c.strokeStyle = col; c.lineCap = 'round'; c.stroke(); }
  const segW = typeof Intl !== 'undefined' && Intl.Segmenter ? new Intl.Segmenter('th', { granularity: 'word' }) : null;
  const segG = typeof Intl !== 'undefined' && Intl.Segmenter ? new Intl.Segmenter('th', { granularity: 'grapheme' }) : null;
  const words = s => segW ? [...segW.segment(s)].map(x => x.segment) : String(s).split(/(\s+)/);
  const graphemes = s => segG ? [...segG.segment(s)].map(x => x.segment) : [...s];
  function wrap(c, str, maxW) {
    const lines = []; let cur = '';
    for (const w of words(str)) {
      if (w === '\n') { lines.push(cur); cur = ''; continue; }
      if (c.measureText(cur + w).width > maxW && cur.trim()) { lines.push(cur.trim()); cur = w.trimStart(); } else cur += w;
    }
    if (cur.trim()) lines.push(cur.trim());
    return lines;
  }
  function text(c, str, x, y, size, fill, stroke, sw = 0, weight = 700, align = 'center') {
    c.font = `${weight} ${size}px ${FONT}`; c.textAlign = align; c.textBaseline = 'middle';
    if (sw) { c.lineWidth = sw; c.strokeStyle = stroke; c.lineJoin = 'round'; c.strokeText(str, x, y); }
    c.fillStyle = fill; c.fillText(str, x, y);
  }

  // ---------- cast ----------
  const PAL = { red: '#e0392f', blue: '#2f63c9', yellow: '#f2b52a', green: '#3fa35b', navy: '#2a3f8f', purple: '#7a4bc4', orange: '#ef7d2d', pink: '#e86a9a', gray: '#7b8090', black: '#2a2a2a', white: '#f4f1ea' };
  const SPECIES = {
    // ISSUE-239: ht = the real shoulder height in metres (a cat is half a dog, a mouse is tiny next to a lion)
    wolf: { fur: '#8d929b', light: '#e4e6ea', dark: '#4f545e', ear: 'point', snout: 1.0, tail: 'bush', leg: 1.0, bulk: 1.0, saddle: true, ht: .8 },
    dog: { fur: '#c58b4e', light: '#f3e2c8', dark: '#8a5a2b', ear: 'flop', snout: .75, tail: 'thin', leg: .9, bulk: 1.0, tongue: true, ht: .55 },
    fox: { fur: '#e07a2e', light: '#fbf3e8', dark: '#3a2a22', ear: 'point', snout: .9, tail: 'bush', leg: .78, bulk: .85, tip: true, ht: .4 },
    cat: { fur: '#a3a3a8', light: '#ecebea', dark: '#5f5f66', ear: 'point', snout: .3, tail: 'up', leg: .75, bulk: .72, whisk: true, nose: '#e58a9a', ht: .25 },
    bear: { fur: '#6b4a33', light: '#a8825f', dark: '#3e2a1e', ear: 'round', snout: .55, tail: 'stub', leg: .85, bulk: 1.45, ht: 1.1 },
    // ISSUE-238: a rabbit is a hopper (big haunch, long hind foot, short front legs, very long ears), not a dog with long ears
    // a rabbit nobody gave a colour is white with pink ears and nose: the rabbit of picture books
    rabbit: { fur: '#f4f1ec', light: '#ffffff', dark: '#cfc7bb', ear: 'long', snout: .25, tail: 'puff', leg: .55, bulk: .8, hop: true, whisk: true, nose: '#e58a9a', teeth: true, ht: .25 },
    tiger: { fur: '#e8892c', light: '#fff4e6', dark: '#2a1d18', ear: 'round', snout: .55, tail: 'thin', leg: .95, bulk: 1.2, stripes: true, ht: 1.0 },
    // ISSUE-233: the animals fables use most — a turtle is a turtle with its shell, not a person
    turtle: { fur: '#8fae5a', light: '#e8dc9a', dark: '#4f6b2c', ear: 'none', snout: .12, tail: 'stub', leg: .4, bulk: 1.05, shell: '#6f8a3a', ht: .3 },
    lion: { fur: '#d9a55a', light: '#f6e4c2', dark: '#8a5a24', ear: 'round', snout: .5, tail: 'thin', leg: .95, bulk: 1.2, mane: '#9c5f26', ht: 1.1 },
    // an elephant walks on straight pillar legs
    elephant: { fur: '#9aa0a8', light: '#c4c8ce', dark: '#666b74', ear: 'big', snout: .15, tail: 'thin', leg: 1.0, bulk: 1.7, trunk: true, column: true, ht: 3.0 },
    mouse: { fur: '#9b9a9f', light: '#efe6e0', dark: '#5d5c62', ear: 'round', snout: .45, tail: 'thin', leg: .45, bulk: .55, bigEars: true, whisk: true, nose: '#e58a9a', ht: .06 },
    cow: { fur: '#f1ece4', light: '#ffffff', dark: '#3a3030', ear: 'flop', snout: .45, tail: 'thin', leg: 1.0, bulk: 1.45, horns: '#e8dcc0', spots: true, ht: 1.4 , graze: true },
    pig: { fur: '#f0a8b4', light: '#f8c8d0', dark: '#c97786', ear: 'flop', snout: .15, tail: 'thin', leg: .6, bulk: 1.2, pignose: true, ht: .8 , graze: true },
    deer: { fur: '#b07a44', light: '#f2e2cc', dark: '#6b4422', ear: 'point', snout: .6, tail: 'puff', leg: 1.2, bulk: .95, antlers: true, ht: 1.0 , graze: true },
    horse: { fur: '#8a5632', light: '#d9b48c', dark: '#3a2414', ear: 'point', snout: 1.15, tail: 'bush', leg: 1.3, bulk: 1.25, crest: '#2a1a10', ht: 1.6 , graze: true },
    goat: { fur: '#e6e0d4', light: '#ffffff', dark: '#8a8070', ear: 'flop', snout: .6, tail: 'stub', leg: .95, bulk: .9, horns: '#9b8a6a', ht: .7 , graze: true },
    // a monkey stands and walks upright on bent legs, long arms hanging; it does not stand on four legs like a dog
    monkey: { fur: '#8a5a34', light: '#ecc9a0', dark: '#4a2e1a', ear: 'side', snout: .2, tail: 'curl', leg: .9, bulk: .85, faceMask: true, upright: true, ht: .55 },
  };
  window.SPECIES = SPECIES;
  const SPECIES_WORDS = [['หมาป่า', 'wolf'], ['wolf', 'wolf'], ['จิ้งจอก', 'fox'], ['fox', 'fox'], ['สุนัข', 'dog'], ['หมา', 'dog'], ['dog', 'dog'], ['แมว', 'cat'], ['cat', 'cat'], ['หมี', 'bear'], ['bear', 'bear'], ['กระต่าย', 'rabbit'], ['rabbit', 'rabbit'], ['bunny', 'rabbit'], ['เสือ', 'tiger'], ['tiger', 'tiger'],
    ['เต่า', 'turtle'], ['turtle', 'turtle'], ['tortoise', 'turtle'], ['สิงโต', 'lion'], ['lion', 'lion'], ['ช้าง', 'elephant'], ['elephant', 'elephant'],
    ['หนูนา', 'mouse'], ['หนูตัว', 'mouse'], ['mouse', 'mouse'], ['rat', 'mouse'], ['วัว', 'cow'], ['ควาย', 'cow'], ['cow', 'cow'], ['buffalo', 'cow'],
    ['หมู', 'pig'], ['pig', 'pig'], ['กวาง', 'deer'], ['deer', 'deer'], ['ม้า', 'horse'], ['horse', 'horse'], ['แพะ', 'goat'], ['goat', 'goat'],
    ['ลิง', 'monkey'], ['monkey', 'monkey']];
  const cast = {};
  const castIds = Object.keys(S.cast || {});
  const defaultCols = ['red', 'blue', 'yellow', 'green', 'purple', 'orange'];
  castIds.forEach((id, i) => {
    const c = S.cast[id] || {};
    cast[id] = { id, name: c.name || id, col: PAL[c.color] || c.color || PAL[defaultCols[i % 6]], color: c.color, hat: c.hat || 'none', tie: !!c.tie, hair: c.hair || 'none', glasses: !!c.glasses, idx: i, species: speciesOf(c.species || c.animal || '', c.name || id), buffalo: /ควาย|buffalo/i.test(String(c.species || c.animal || '') + ' ' + (c.name || id)) };
  });
  // ---------- animals (ISSUE-224): a wolf is a wolf on four legs, not a person ----------
  // proportions from the real animals: leg length, muzzle length, ears, tail, fur with a lighter muzzle and belly
  function speciesOf(given, name) {
    const g = String(given || '').toLowerCase().trim();
    if (SPECIES[g]) return g;
    if (g === 'human' || g === 'person' || g === 'คน') return null;
    const hay = (g + ' ' + String(name || '')).toLowerCase();
    const hit = SPECIES_WORDS.find(([w]) => hay.includes(w));
    return hit ? hit[1] : null;
  }
  function who(id) {
    if (!cast[id]) { const i = Object.keys(cast).length; cast[id] = { id, name: id, col: PAL[defaultCols[i % 6]], hat: 'none', tie: false, hair: 'none', glasses: false, idx: i, species: speciesOf('', id) }; }
    return cast[id];
  }

  // ---------- words, room and framing (ISSUE-234) ----------
  // the time in a shot when the voice says `word` (the voice starts LEAD after the cut); without a voice, where the
  // word sits in the line, spread over the shot
  function wordTime(s, word) {
    word = String(word || '').trim(); if (!word) return null;
    const said = String(s.voice && s.voice.of === 'say' ? (s.say && s.say.text) || '' : s.voice && s.voice.of === 'narrate' ? s.narrate || '' : s.voice ? s.caption || '' : [s.say && s.say.text, s.narrate, s.caption].filter(Boolean).join(' '));
    const at = said.indexOf(word);
    if (s.voice && s.voice.marks && s.voice.marks.length) {
      if (at >= 0) { for (const m of s.voice.marks) if (m[1] > at) return LEAD + m[0]; }
      const w = (s.voice.words || []).find(w => String(w[2]).includes(word) || word.includes(String(w[2])));
      return w ? LEAD + +w[0] : null;
    }
    return at >= 0 && said.length ? LEAD + (s.dur - .6) * at / said.length : null;
  }
  // ISSUE-239: how big an animal is next to the rest of the cast: the biggest one in the film is drawn full size, the
  // others by their real shoulder height (square root, so a mouse next to a lion is small but still seen)
  const castHt = Math.max(Object.values(cast).some(ch => !ch.species) ? 1.0 : 0, ...Object.values(cast).map(ch => ch.species ? SPECIES[ch.species].ht || 1 : 0), .01);
  function natOf(ch) { return ch.species ? clamp(Math.sqrt((SPECIES[ch.species].ht || 1) / castHt), .3, 1) : 1; }
  // how wide a body is on screen, as a share of the frame: people are narrow, animals are long
  function bodyW(id, size) {
    const ch = who(id), k = ch.species ? SPECIES[ch.species].bulk : 0;
    // ISSUE-271: in the 3D looks a body is its 3D size on the 6-unit stage (an animal ~1.45 × bulk long side-on, a
    // person ~.9), not the big 2D drawing: the 2D widths set a turtle half a frame wide and threw the cast apart
    if (['block', 'toon', 'retro', 'obby'].includes(LOOK)) return (ch.species && !SPECIES[ch.species].upright ? 1.45 * k : .9) * (+size || 1) / 6;
    return (ch.species ? (SPECIES[ch.species].upright ? .5 : .56 * k + .51) : .46) * 560 * (+size || 1) * natOf(ch) / W;   // 560 = FIG, which is set further down
  }
  function spread(xs, ws) {
    const order = xs.map((_, i) => i).sort((p, q) => xs[p] - xs[q]);
    for (let pass = 0; pass < 4; pass++) {
      for (let j = 1; j < order.length; j++) {
        const p = order[j - 1], q = order[j], need = (ws[p] + ws[q]) / 2 + .025;
        if (xs[q] - xs[p] < need) { const d = (need - (xs[q] - xs[p])) / 2; xs[p] -= d; xs[q] += d; }
      }
      order.forEach(i => { xs[i] = clamp(xs[i], ws[i] / 2 + .015, 1 - ws[i] / 2 - .015); });
    }
    return xs;
  }
  // natural sizes of things on the ground (ISSUE-238), here so the layout can keep people beside them
  const PROP_NAT = { flag: [1.7, .9], start: [1.5, .88], house: [2.2, .7], tree: [4.2, 1], carrots: [1.3, .44], carrot: [.7, .85], jar: [1, .8], stone: [.38, .58], box: [1, .7], trophy: [1, .86], trash: [1, .8], car: [1.6, .6], gift: [.9, .7], food: [.8, .0], fire: [1, .7] };
  function roomFor(s) {
    const a = s.actors; if (!a.length) return;
    const ws = a.map(x => bodyW(x.id, x.size));
    const total = ws.reduce((p, q) => p + q, 0) + .025 * (a.length - 1);
    // too many bodies for the frame: everyone a little smaller, together
    s.fit = total > .97 ? .97 / total : 1;
    const fw = ws.map(w => w * s.fit);
    // ISSUE-238: only those standing still are pushed apart from each other; someone walking past them
    // is never allowed to shove them across the frame — the walker moves instead (behind them at the
    // start, beyond them at the end), and may pass in front of them on the way
    const walks = x => x.to != null && Math.abs(x.to - x.x) > .01;
    const still = a.map((x, k) => k).filter(k => !walks(a[k])), go = a.map((x, k) => k).filter(k => walks(a[k]));
    const xs = spread(still.map(k => a[k].x), still.map(k => fw[k]));
    still.forEach((k, j) => { a[k].x = xs[j]; });
    // ISSUE-244: someone standing still stands BESIDE a thing on the ground (a house, a jar, a carrot bed), not on top
    // of it: the turtle stood inside its house with the jar over its face. Under a tree is fine.
    const blocks = (Array.isArray(s.props) ? s.props : []).filter(p => PROP_NAT[p.icon] && !p.air && !p.hold && p.icon !== 'tree' && p.icon !== 'start' && p.icon !== 'flag' && p.x != null && p.state !== 'gone')
      .map(p => ({ x: +p.x, w: 2 * 95 * (+p.size || 1) * PROP_NAT[p.icon][0] * .42 / W }));
    for (const k of still) {
      for (const b of blocks) {
        const need = (fw[k] + b.w) / 2 + .01, d = a[k].x - b.x;
        if (Math.abs(d) >= need) continue;
        const side = d === 0 ? (b.x > .5 ? -1 : 1) : Math.sign(d), nv = b.x + side * need, alt = b.x - side * need;
        if (nv - fw[k] / 2 >= .005 && nv + fw[k] / 2 <= .995) a[k].x = nv;
        else if (alt - fw[k] / 2 >= .005 && alt + fw[k] / 2 <= .995) a[k].x = alt;
      }
    }
    const clear = (v, w, dir) => {
      v = clamp(v, w / 2 + .015, 1 - w / 2 - .015);
      for (const k of still) {
        const need = (w + fw[k]) / 2 + .025, o = a[k].x;
        if (Math.abs(v - o) >= need) continue;
        const side = dir || Math.sign(v - o) || 1, nv = o + side * need, back = o - side * need;
        if (nv - w / 2 >= .005 && nv + w / 2 <= .995) v = nv;
        // ISSUE-271: no room beyond them (the turtle at the finish by the frame's edge): stop a body short instead of
        // ending inside them (the rabbit arrived inside the turtle)
        else if (back - w / 2 >= .005 && back + w / 2 <= .995) v = back;
      }
      return v;
    };
    // ISSUE-243: two walkers set off side by side, not one on top of the other (the rabbit started on the turtle's back)
    // ISSUE-245: a race starts from ONE line: with a start line in the shot, everyone setting off stands on it, side by
    // side in lanes (one a step further back), not spread along the track (the rabbit started ahead of the turtle)
    const startP = (Array.isArray(s.props) ? s.props : []).find(p => p.icon === 'start' && p.x != null);
    const racers = startP && go.length > 1 ? go.filter(k => Math.abs(a[k].x - +startP.x) < .35) : [];
    if (racers.length > 1) racers.forEach((k, j) => { a[k].x = +startP.x + .02; a[k]._lane = j; });
    const rest = go.filter(k => !racers.includes(k));
    if (go.length > 1) { const ts = spread(go.map(k => a[k].to), go.map(k => fw[k])); go.forEach((k, j) => { a[k].to = ts[j]; }); }
    if (rest.length > 1) { const xs0 = spread(rest.map(k => a[k].x), rest.map(k => fw[k])); rest.forEach((k, j) => { a[k].x = xs0[j]; }); }
    go.forEach(k => {
      const d = Math.sign(a[k].to - a[k].x), walk = Math.abs(a[k].to - a[k].x);
      if (!racers.includes(k)) a[k].x = clear(a[k].x, fw[k], -d); a[k].to = clear(a[k].to, fw[k], d);
      // ISSUE-271: pushed so that the walk is gone (both ends cleared to one spot): still walk the same way to where
      // they end, coming in from further back (off the edge if need be)
      if ((a[k].to - a[k].x) * d < Math.min(walk, .12)) a[k].x = clamp(a[k].to - d * Math.max(walk, .12), -.3, 1.3);
    });
  }
  const CAMS = ['wide', 'med', 'close', 'two', 'ots', 'prop', 'low', 'push'];
  function pickCam(s, prev) {
    const n = s.actors.length, props = Array.isArray(s.props) ? s.props : [];
    let k = CAMS.includes(s.cam) ? s.cam : null;
    // ISSUE-273 (R021 shot selection): a shot in a new place first shows the place (wide, or low after a wide)
    const ps = s.i > 0 ? shots[s.i - 1] : null;
    if (!k && ps && s.bg && ps.bg && s.bg !== ps.bg) k = prev === 'wide' ? 'low' : 'wide';
    // ISSUE-273 (R003 staging): the reveal shows the thing revealed — never a listener's back in front of it (ots)
    if (!k && S.twist && +S.twist.reveal === s.i + 1) k = props.some(p => p.then) && prev !== 'prop' ? 'prop' : prev === 'med' ? 'two' : 'med';
    if (!k) {
      if (props.some(p => p.hold) && s.i > 0) k = 'prop';
      else if (s.say && s.say.text && n >= 2) k = ['two', 'ots', 'close'][s.i % 3];
      else if (s.say && s.say.text) k = s.i % 2 ? 'close' : 'med';
      else if (s.big || s.fx === 'burst') k = 'wide';
      else k = n >= 2 ? (s.i % 2 ? 'wide' : 'low') : (s.i % 2 ? 'push' : 'wide');
    }
    if (k === prev && k !== 'push') {
      // the same framing twice reads as nothing happened: take the nearest other one
      const alt = { wide: 'low', low: 'wide', med: n >= 2 ? 'two' : 'close', two: 'ots', ots: 'close', close: n >= 2 ? 'ots' : 'med', prop: 'close' };
      k = alt[k] || 'med';
    }
    if ((k === 'two' || k === 'ots') && n < 2) k = 'close';
    if (k === 'prop' && !props.length) k = 'close';
    return k;
  }

  // ---------- timeline ----------
  const shots = (S.shots || []).slice(0, 40).map(s => ({ ...s }));
  if (!shots.length) shots.push({ caption: S.title || '…' });
  if (S.title && !shots[0].caption) shots[0].caption = S.title;
  let t0 = 0;
  let prevActors = [];
  shots.forEach((s, i) => {
    const say = s.say && s.say.text ? String(s.say.text) : '';
    const longest = Math.max([...say].length, [...String(s.caption || '')].length * .6, [...String(s.narrate || '')].length);
    const auto = Math.max(2.0, 1.0 + longest / 11);
    // with a voice-over (ISSUE-222) the shot lasts as long as the line, plus a breath
    const vd = s.voice && +s.voice.dur > 0 ? +s.voice.dur : 0;
    s.dur = vd ? clamp(Math.max(+s.dur || 0, vd + .55), 1.2, 16) : clamp(+s.dur || auto, 1.2, 12);
    // ISSUE-260: every cut on a whole frame
    s.dur = Math.max(1, Math.round(s.dur * FPS)) / FPS;
    if (vd) {
      // where each spoken word ends in the text, for the typing bubble and the lit-up narration
      const said = String(s.voice.of === 'say' ? (s.say && s.say.text) || '' : s.voice.of === 'narrate' ? s.narrate || '' : s.caption || '');
      let cur = 0; s.voice.marks = [];
      (s.voice.words || []).forEach(w => { const at = said.indexOf(String(w[2]), cur); if (at >= 0) { cur = at + String(w[2]).length; s.voice.marks.push([+w[0], cur]); } });
      s.voice.len = said.length;
    }
    s.start = t0; t0 += s.dur; s.i = i;
    // actors carry over from the shot before when not given
    let a = Array.isArray(s.actors) ? s.actors.map(x => ({ ...x })) : prevActors.map(x => ({ id: x.id, x: x.to != null ? x.to : x.x, pose: 'idle', face: x.face }));
    if (s.say && s.say.who && !a.some(x => x.id === s.say.who)) a.push({ id: s.say.who });
    const n = a.length;
    a.forEach((x, k) => {
      who(x.id);
      // animals are long: they get more room so two of them do not overlap (ISSUE-224)
      const wide = a.some(y => who(y.id).species);
      if (x.x == null) { const old = prevActors.find(p => p.id === x.id); x.x = old ? (old.to != null ? old.to : old.x) : (n === 1 ? .5 : n === 2 ? (wide ? [.2, .8] : [.3, .7])[k] : .2 + .6 * k / Math.max(1, n - 1)); }
      x.x = clamp(+x.x, .08, .92);
      if (x.to != null) x.to = clamp(+x.to, .08, .92);
    });
    // ISSUE-271: "hold" written on the actor ({"id":"r","hold":"carrot"}) is the same as a prop held by them
    a.forEach(x => { if (typeof x.hold === 'string' && x.hold && !(s.props || []).some(p => p.hold === x.id)) s.props = [...(Array.isArray(s.props) ? s.props : []), { icon: x.hold, hold: x.id }]; });
    s.actors = a; prevActors = a;
    // the status bar values carry on until a shot changes them (ISSUE-226)
    if (!s.stats && i > 0) s.stats = shots[i - 1].stats;
    // things happen on a spoken word (ISSUE-234): `on: "คำ"` becomes a time in the shot
    a.forEach(x => { if (x.then && x.then.on != null && x.then.at == null) { const w = wordTime(s, x.then.on); if (w != null) x.then.at = w; } });
    // ISSUE-273 (R016 reaction): a startle on the same word as the thing that startles comes a beat after it (0.12 s,
    // inside the sync check's 0.2 s) — the cause is seen first, then the face
    const stim = [s.fx_on, ...(Array.isArray(s.props) ? s.props : []).map(p => p.then && p.then.on), ...[].concat(s.sfx || []).map(f => f && f.on)].filter(w => w != null).map(String);
    a.forEach(x => { const th = x.then; if (th && th.at != null && th.on != null && stim.includes(String(th.on)) && (['shock', 'scared'].includes(th.face) || ['!', 'shock'].includes(th.emote) || th.pose === 'shock')) th.at = +th.at + .12; });
    (Array.isArray(s.props) ? s.props : []).forEach((p, k) => {
      const w = p.on != null && p.at == null ? wordTime(s, p.on) : null; p._at = w != null ? w : p.at != null ? +p.at : .3 + k * .12;
      if (p.then) { const w2 = p.then.on != null ? wordTime(s, p.then.on) : null; p.then._at = w2 != null ? w2 : p.then.at != null ? +p.then.at : null; }
    });
    if (s.fx_on != null) { const w = wordTime(s, s.fx_on); if (w != null) s.fxAt = w; }
    // ISSUE-260: every "on a word" in the shot and when the picture does it, for the app's sync check
    s._ev = [];
    const ev = (word, at) => { if (word != null && String(word).trim()) s._ev.push([i, String(word), at == null ? null : +at]); };
    if (s.fx_on != null) ev(s.fx_on, s.fxAt);
    a.forEach(x => { if (x.then && x.then.on != null) ev(x.then.on, x.then.at); if (typeof x.exit === 'string') ev(x.exit, wordTime(s, x.exit)); });
    (Array.isArray(s.props) ? s.props : []).forEach(p => { if (p.on != null) ev(p.on, p._at); if (p.then && p.then.on != null) ev(p.then.on, p.then._at); });
    [].concat(s.sfx || []).forEach(f => { if (f && typeof f === 'object' && f.on != null) ev(f.on, wordTime(s, f.on)); });
    // every body gets room on screen (ISSUE-234): measured widths, pushed apart, kept inside the frame
    if (LOOK !== 'podcast' && LOOK !== 'top') roomFor(s);
  });
  // ISSUE-273 (R029 twist, R037 pacing, R036 silence): the declared reveal (top-level twist.reveal, 1-based) is held
  // 0.6 s longer so it can be read, the music takes a breath just before it, and the camera pushes in on it (camera())
  const REVEAL = S.twist && +S.twist.reveal > 0 && +S.twist.reveal <= shots.length ? +S.twist.reveal - 1 : -1;
  if (REVEAL >= 0) {
    const r = shots[REVEAL], evs = (r._ev || []).filter(e => e[2] != null).map(e => +e[2]);
    r.revealAt = evs.length ? Math.min(...evs) : r.fxAt != null ? r.fxAt : Math.min(r.dur * .35, LEAD + .6);
    r.dur = Math.round((r.dur + .6) * FPS) / FPS;
    t0 = 0; shots.forEach(x => { x.start = t0; t0 += x.dur; });
  }
  // the framing of each shot (ISSUE-234): given or chosen from what happens, never the same twice in a row
  shots.forEach((s, i) => { s.camK = pickCam(s, i ? shots[i - 1].camK : null); });
  const DUR = t0 + (S.cta ? 2.4 : 0);
  const shotAt = t => { for (let i = shots.length - 1; i >= 0; i--) if (t >= shots[i].start) return i; return 0; };
  window.DUR = DUR;
  // what the sound track does when (read by the app before rendering)
  const cues = [];
  shots.forEach((s, i) => {
    cues.push([s.start, i === 0 ? 'whoosh' : 'whoosh']);
    if (s.say && s.say.text) cues.push([s.start + .22, 'msg']);
    (s.props || []).forEach((p, k) => { cues.push([s.start + (p._at != null ? p._at : .3 + k * .12), 'pop']); if (p.then && p.then._at != null) cues.push([s.start + p.then._at, p.then.state === 'break' ? 'boom' : 'pop']); });
    if (s.big) cues.push([s.start + .15, 'boom']);
    if (s.rank) cues.push([s.start + .1, s.rank === 1 ? 'boom' : 'pop']);
    if (s.fx === 'burst' || s.fx === 'shake') cues.push([s.start + (s.fxAt != null ? s.fxAt : .2), 'boom']);
    if (s.fx === 'sparkle' || s.fx === 'hearts') cues.push([s.start + .35, 'ding']);
  });
  if (S.cta) cues.push([t0, 'ding']);
  if (REVEAL >= 0) cues.push([shots[REVEAL].start + shots[REVEAL].revealAt, 'hush']);
  window.CUES = cues;

  // ---------- poses ----------
  // arms/legs: [a1, a2] — a1 from straight down (outward is +), a2 the bend at elbow/knee; or {ik:[x,y], bend}
  const IDLE = { arms: { L: [.3, -.1], R: [.3, -.1] }, legs: { L: [.1, -.04], R: [.1, -.04] }, tilt: 0, lean: 0, squash: 1 };
  const POSES = {
    idle: {},
    talk: { arms: { L: [.3, -.1], R: [1.0, -1.0] } },
    wave: { arms: { L: [.3, -.1], R: [2.5, .4] } },
    point: { arms: { L: [.3, -.1], R: [1.5, .05] } },
    cheer: { arms: { L: [2.6, .3], R: [2.6, .3] }, legs: { L: [.2, -.1], R: [.2, -.1] } },
    shrug: { arms: { L: [1.0, 1.25], R: [1.0, 1.25] }, tilt: .12 },
    think: { arms: { L: [.5, -1.4], R: { ik: [.07, -.66], bend: -1 } }, tilt: -.1 },
    facepalm: { arms: { L: [.3, -.1], R: { ik: [.02, -.78], bend: -1 } }, tilt: .18, lean: .05 },
    sad: { arms: { L: [.1, -.02], R: [.1, -.02] }, tilt: .28, lean: .07, squash: .96 },
    shock: { arms: { L: { ik: [-.25, -.86], bend: 1 }, R: { ik: [.25, -.86], bend: 1 } }, squash: 1.04 },
    hips: { arms: { L: [.9, -2.2], R: [.9, -2.2] }, legs: { L: [.16, -.04], R: [.16, -.04] } },
    cross: { arms: { L: { ik: [.1, -.45], bend: -1 }, R: { ik: [-.1, -.43], bend: -1 } } },
    run: {}, walk: {}, jump: { arms: { L: [2.4, .2], R: [2.4, .2] }, legs: { L: [.5, -1.2], R: [.5, -1.2] } },
    sit: { legs: { L: [1.5, -1.5], R: [1.5, -1.5] } },
    // ISSUE-241: eating, the hand brings the food to the mouth (animals eat their own way, in drawBeast)
    eat: { arms: { L: [.3, -.1], R: { ik: [.05, -.7], bend: -1 } }, tilt: .06 },
  };
  const poseOf = name => { const p = POSES[name] || {}; return { arms: { ...IDLE.arms, ...(p.arms || {}) }, legs: { ...IDLE.legs, ...(p.legs || {}) }, tilt: p.tilt || 0, lean: p.lean || 0, squash: p.squash || 1 }; };
  function limbVal(v, side, shx, shy, l1, l2) { return Array.isArray(v) ? v : ik(side, shx, shy, v.ik[0], v.ik[1], l1, l2, v.bend || 1); }
  function ik(side, sx, sy, tx, ty, l1, l2, bend = 1) {
    const vx = tx - sx, vy = ty - sy; let d = Math.hypot(vx, vy);
    d = clamp(d, Math.abs(l1 - l2) + 1e-4, (l1 + l2) * .999);
    const at = Math.atan2(side * vx, vy);
    const al = Math.acos(clamp((l1 * l1 + d * d - l2 * l2) / (2 * l1 * d), -1, 1));
    const be = Math.acos(clamp((l1 * l1 + l2 * l2 - d * d) / (2 * l1 * l2), -1, 1));
    return [at + bend * al, -bend * (Math.PI - be)];
  }
  const FACES = {
    normal: { eyes: 'normal', mouth: 'smile' },
    happy: { eyes: 'happy', mouth: 'grin', blush: true },
    laugh: { eyes: 'happy', mouth: 'grin', browUp: 1, blush: true },
    love: { eyes: 'happy', mouth: 'smile', blush: true },
    sad: { eyes: 'normal', mouth: 'frown', browAng: -.35, look: [0, .5] },
    cry: { eyes: 'normal', mouth: 'frown', browAng: -.4, look: [0, .5], tear: true },
    shock: { eyes: 'wide', mouth: 'o', browUp: 1.6 },
    scared: { eyes: 'wide', mouth: 'teeth', browAng: -.3, sweat: true },
    angry: { eyes: 'normal', mouth: 'teeth', browAng: .5 },
    smug: { eyes: 'smug', mouth: 'smirk' },
    think: { eyes: 'normal', mouth: 'flat', look: [.5, -.6], browOne: 1 },
    tired: { eyes: 'half', mouth: 'flat' },
    dizzy: { eyes: 'spiral', mouth: 'o' },
  };

  // ---------- the character ----------
  function limbPts(ox, oy, side, a1, a2, l1, l2) {
    const ex = ox + side * Math.sin(a1) * l1, ey = oy + Math.cos(a1) * l1;
    const b = a1 + a2; return [[ox, oy], [ex, ey], [ex + side * Math.sin(b) * l2, ey + Math.cos(b) * l2], b];
  }
  function drawLimb(c, p, w, ink) {
    c.beginPath(); c.moveTo(...p[0]);
    if (LOOK === 'rubberhose') {
      // rubber hose: one soft curve, no elbow
      const mx = (p[0][0] + p[2][0]) / 2, my = (p[0][1] + p[2][1]) / 2;
      c.quadraticCurveTo(p[1][0] * 2 - mx, p[1][1] * 2 - my, ...p[2]);
    } else { c.lineTo(...p[1]); c.lineTo(...p[2]); }
    c.lineWidth = w; c.strokeStyle = ink; c.lineCap = 'round'; c.lineJoin = 'round'; c.stroke();
  }
  const HANDS = {};
  // ISSUE-241: where each head is on the screen (x, y, head radius in px), for the signs above it
  const HEADPT = {};
  // a four-legged animal seen from the side, its face turned to us; same faces, poses read as animal moves (ISSUE-224)
  const FURS = { gray: ['#9c9a97', '#ecebe8', '#5f5d5a'], grey: ['#9c9a97', '#ecebe8', '#5f5d5a'], white: ['#f1ede6', '#ffffff', '#b9b2a8'], brown: ['#9a6a3e', '#efdcc2', '#5e3d20'], black: ['#3a3533', '#8a837e', '#1d1a19'], orange: ['#e07a2e', '#fbf3e8', '#8a4a1a'], golden: ['#d9a55a', '#f6e4c2', '#8a5a24'] };
  const FUR_WORDS = [['เทา', 'gray'], ['ขาว', 'white'], ['น้ำตาล', 'brown'], ['ดำ', 'black'], ['ส้ม', 'orange'], ['ทอง', 'golden']];
  function furOf(ch, sp) {
    if (ch.buffalo && !ch.color) return { ...sp, fur: '#55555c', light: '#85858c', dark: '#2c2c30', spots: false, horns: '#d8d0bc', bigHorns: true };
    if (sp.shell || !ch.color) return sp;
    const w = String(ch.color).toLowerCase(), key = FURS[w] ? w : (FUR_WORDS.find(([th]) => w.includes(th)) || [])[1];
    return key ? { ...sp, fur: FURS[key][0], light: FURS[key][1], dark: FURS[key][2] } : sp;
  }
  function drawBeast(c, o) {
    const sp = furOf(o.ch, SPECIES[o.ch.species]), s = o.s, flip = o.flip || 1, t = o.t, k = sp.bulk;
    const chalk = LOOK === 'chalk', rh = LOOK === 'rubberhose';
    const fur = chalk ? null : rh ? '#1c1c1c' : sp.fur, light = chalk ? null : rh ? '#f4efe4' : sp.light, dark = rh ? '#000000' : sp.dark;
    const lw = .013, L = .142 * sp.leg, legW = (sp.shell ? .095 : .088) * Math.sqrt(k);
    const pose = o.pose, happy = ['happy', 'laugh', 'love', 'smug'].includes(o.faceName) || pose === 'cheer';
    const sad = ['sad', 'cry', 'tired'].includes(o.faceName) || pose === 'sad' || o.body === 'tired' || o.body === 'scared';
    const full = o.body === 'full', eat = !!o.eat;
    const sit = pose === 'sit' || (eat && (sp.upright || sp.hop)), jump = pose === 'jump' || pose === 'cheer' || (pose === 'shock' && (t % 1) < .5);
    const lift = jump ? Math.abs(Math.sin(t * 6)) * .07 : 0;
    const shY = -(2 * L) * .96, ph = t * 9 * (full || o.body === 'tired' ? .55 : 1) * clamp(1 / Math.sqrt(sp.leg * Math.max(.3, o.nat || 1)), .65, 1.5), walk = o.walking ? 1 : 0;
    c.save(); c.translate(o.x, o.y); if (o.rot) c.rotate(o.rot);
    if (o.alpha != null) c.globalAlpha = o.alpha;
    if (!chalk) { c.save(); c.scale(s, s); ellipse(c, 0, 0, .3 * k, .035); c.fillStyle = 'rgba(40,20,30,.2)'; c.fill(); c.restore(); }
    // ISSUE-260: squashed down a body gets wider, stretched up thinner (its size stays)
    { const sq = o.squash || 1; c.scale(s * flip * clamp(Math.pow(sq, -.82), .6, 1.6), s * sq); } c.translate(0, -lift + (o.bob || 0));
    // a full belly waddles side to side
    if (full && o.walking) c.rotate(Math.sin(t * 9 * .55) * .06);
    const leg = (x, y, a1, a2, near) => {
      const p = limbPts(x, y, 1, a1, a2, L, L);
      c.beginPath(); c.moveTo(...p[0]); c.lineTo(...p[1]); c.lineTo(...p[2]); c.lineCap = 'round'; c.lineJoin = 'round';
      if (!chalk) { c.lineWidth = legW + lw * 2; c.strokeStyle = INK; c.stroke(); c.lineWidth = legW; c.strokeStyle = near ? fur : dark; c.stroke(); }
      else { c.lineWidth = lw; c.strokeStyle = T.ink; c.stroke(); }
      ellipse(c, p[2][0] + .025, p[2][1] - .005, .04, .022); fs(c, chalk ? null : (near ? fur : dark), lw);
    };
    const swing = .5 * walk, fx = .16 * k, bx = -.16 * k;
    let HX = 0, HY = 0, grip = null;
    const hr = .135 * Math.sqrt(k), nod = (sad ? .06 : 0) + Math.sin(t * 2.2 + o.ch.idx) * .006;
    const headDown = eat && !sp.hop && !sp.upright && !sp.trunk && !sit;
    const qhx = fx + .14 * k + (sit ? -.06 : 0) + (headDown ? .08 * k : 0), qhy = headDown ? -hr * 1.05 + Math.max(0, Math.sin(t * (sp.graze ? 3.5 : 7))) * .02 : shY - (sit ? .36 : .2) + nod;
    const neck = (w, col) => { c.beginPath(); c.moveTo(fx - .02, shY - .12); c.quadraticCurveTo(qhx - .03, qhy + .03, qhx, qhy); c.lineCap = 'round'; c.lineWidth = w; c.strokeStyle = col; c.stroke(); };
    // ISSUE-239: a walk puts the feet down one at a time, hind then front on the same side (lateral sequence:
    // near hind, near front, far hind, far front, a quarter cycle apart), not the two diagonal pairs of a trot;
    // pillar legs (elephant) hardly bend
    const kn = sp.column ? .25 : 1;
    const hindA = q => Math.sin(q) * swing - .05, hindK = q => .35 * (sp.column ? .3 : 1) + Math.max(0, Math.sin(q + Math.PI)) * .4 * walk * kn;
    const frontA = q => sit ? .55 : Math.sin(q) * swing + (jump ? .5 : 0), frontK = q => sit ? -.2 : -Math.max(0, Math.sin(q + 1)) * .6 * walk * kn - (jump ? .9 : 0);
    if (sp.hop) {
      // hops instead of steps: the whole body springs up and stretches, the feet tuck in the air
      // ISSUE-245: a real hop is a half-bound: the hind feet push off together and the body stretches out nose-up,
      // the front paws land first, then the hind feet swing forward beside them and the back arches (gather). A dash
      // is the same cycle twice as fast and longer
      const amp = o.dash ? 1.7 : 1, rate = o.dash ? 5.5 : 2.6 * (full || o.body === 'tired' ? .6 : 1);
      const hp = walk ? (t * rate) % 1 : 0, air = walk && hp < .55 ? Math.sin(hp / .55 * Math.PI) : 0, ext = walk ? Math.sin(hp * TAU) : 0;
      const hsh = (-.09 * Math.max(0, ext) + .08 * Math.max(0, -ext)) * k * amp, fsh = .08 * Math.max(0, ext) * k * amp;
      c.translate(0, -air * .11 * amp); c.rotate(-ext * .13 * amp); c.scale(1 + ext * .09 * amp, 1 - ext * .06 * amp);
      if (o.crouch) { c.translate(0, o.crouch * .03); c.scale(1 + o.crouch * .06, 1 - o.crouch * .1); }
      const up = eat ? .3 : sit ? .12 : 0, ink = chalk ? T.ink : INK;
      c.save(); c.translate(-.12 * k, -.02); c.rotate(-up); c.translate(.12 * k, .02);
      // far feet, darker
      ellipse(c, -.08 * k + hsh, -.02 - air * .03, .13 * k, .034, ext * .35); fs(c, chalk ? null : dark, lw);
      line(c, .13 * k, -.2 * k, .16 * k + fsh, -.01, .045, ink); if (!chalk) line(c, .13 * k, -.2 * k, .16 * k + fsh, -.01, .045 - lw * 2, dark);
      // the puff tail
      circle(c, -.29 * k, -.25 * k, .065); fs(c, light, lw);
      // haunch + back + chest as one body
      const hb = () => { c.beginPath(); c.arc(-.13 * k, -.17 * k, .165 * k, 0, TAU); c.moveTo(.2 * k, -.24 * k); c.ellipse(-.01 * k, -.22 * k, .22 * k, .14 * k, -.28, 0, TAU); c.moveTo(.23 * k, -.27 * k); c.arc(.12 * k, -.27 * k, .11 * k, 0, TAU); if (full) { c.moveTo(.32 * k, -.14 * k); c.arc(.12 * k, -.14 * k, .2 * k, 0, TAU); } };
      hb(); if (!chalk) { c.fillStyle = fur; c.fill(); c.save(); hb(); c.clip(); ellipse(c, (full ? .14 : .1) * k, (full ? -.08 : -.12) * k, (full ? .17 : .2) * k, (full ? .13 : .09) * k, -.3); c.fillStyle = light; c.fill(); c.restore(); }
      hb(); c.lineWidth = lw; c.strokeStyle = ink; c.stroke();
      if (!chalk) { hb(); c.fillStyle = fur; c.fill(); c.save(); hb(); c.clip(); ellipse(c, (full ? .14 : .1) * k, (full ? -.08 : -.12) * k, (full ? .17 : .2) * k, (full ? .13 : .09) * k, -.3); c.fillStyle = light; c.fill(); c.restore(); }
      // the thigh line that makes it a rabbit's haunch
      c.beginPath(); c.arc(-.13 * k, -.17 * k, .12 * k, -2.6, -.3); c.lineWidth = lw * .8; c.strokeStyle = ink; c.stroke();
      // near hind foot (long, flat) and near front leg (short)
      ellipse(c, -.04 * k + hsh, -.02 - air * .03, .15 * k, .036, ext * .35); fs(c, fur, lw);
      if (eat) {
        // the front paws hold the food up to the mouth
        line(c, .16 * k, -.22 * k, .27 * k, -.33 * k, .05, ink); if (!chalk) line(c, .16 * k, -.22 * k, .27 * k, -.33 * k, .05 - lw * 2, fur);
        circle(c, .27 * k, -.33 * k, .03); fs(c, fur, lw);
      } else {
        line(c, .16 * k, -.19 * k, .19 * k + fsh, -.01, .05, ink); if (!chalk) line(c, .16 * k, -.19 * k, .19 * k + fsh, -.01, .05 - lw * 2, fur);
        ellipse(c, .2 * k + fsh, -.012, .035, .02); fs(c, fur, lw);
      }
      c.restore();
      HX = .2 * k - (eat ? .03 : 0); HY = -.43 * k - (sit ? .03 : 0) - (eat ? .08 : 0);
      if (eat) grip = [HX + .1, HY + .12];
    } else if (sp.upright) {
      // ISSUE-239: a monkey stands on two bent legs, long arms hanging to its ankles and swinging as it walks, the tail
      // curling up behind; sitting, the knees come up in front
      const ink = chalk ? T.ink : INK, hipY = sit ? -.12 : -.25, lg = .125, sw2 = walk ? .55 : 0;
      c.translate(0, walk ? -Math.abs(Math.sin(ph)) * .015 : 0);
      const limb = (x, y, a, l1, l2, near, foot) => {
        const p = limbPts(x, y, 1, a[0], a[1], l1, l2);
        c.beginPath(); c.moveTo(...p[0]); c.lineTo(...p[1]); c.lineTo(...p[2]); c.lineCap = 'round'; c.lineJoin = 'round';
        if (!chalk) { c.lineWidth = .058 + lw * 2; c.strokeStyle = INK; c.stroke(); c.lineWidth = .058; c.strokeStyle = near ? fur : dark; c.stroke(); }
        else { c.lineWidth = lw; c.strokeStyle = ink; c.stroke(); }
        if (foot) ellipse(c, p[2][0] + .025, p[2][1] - .004, .045, .02); else circle(c, p[2][0], p[2][1], .03);
        fs(c, chalk ? null : (near ? (foot ? fur : light) : dark), lw);
        return p[2];
      };
      c.beginPath(); c.moveTo(-.06, hipY - .03); c.bezierCurveTo(-.3, hipY + .03, -.38, hipY - .2, -.27, hipY - .31); c.quadraticCurveTo(-.2, hipY - .37, -.17, hipY - .29);
      c.lineCap = 'round'; c.lineWidth = .03; c.strokeStyle = ink; c.stroke(); if (!chalk) { c.lineWidth = .03 - lw * 1.6; c.strokeStyle = fur; c.stroke(); }
      const legA = q => sit ? [1.35, -1.3] : [.25 + Math.sin(q) * sw2 * .6, -.55 - Math.max(0, Math.sin(q + 1.2)) * .5 * walk];
      const shx = .07, shy2 = hipY - .25;
      const armA = q => jump ? [2.6 + Math.sin(t * 9 + q) * .2, .3] : sit ? [.9, .3] : [Math.sin(q) * sw2 * .7 + .12, .3];
      limb(-.02, hipY, legA(ph + Math.PI), lg, lg, false, true);
      limb(shx - .02, shy2, armA(ph), .12, .12, false, false);
      const bodyP = () => { c.beginPath(); c.ellipse(.03, hipY - .13, .12 * k * (full ? 1.35 : 1), .17 * k, .2, 0, TAU); };
      if (!chalk) { bodyP(); c.lineWidth = lw * 2; c.strokeStyle = INK; c.stroke(); bodyP(); c.fillStyle = fur; c.fill(); c.save(); bodyP(); c.clip(); ellipse(c, .07, hipY - .09, .07 * k, .12 * k, .2); c.fillStyle = light; c.fill(); c.restore(); }
      else { bodyP(); c.lineWidth = lw; c.strokeStyle = ink; c.stroke(); }
      limb(.02, hipY, legA(ph), lg, lg, true, true);
      HX = .1; HY = hipY - .39;
      grip = limb(shx, shy2, eat ? ik(1, shx, shy2, HX + .08, HY + .1 + Math.max(0, Math.sin(t * 5)) * .03, .12, .12, -1) : armA(ph + Math.PI), .12, .12, true, false);
    } else {
    if (!chalk) neck(.11 * k, INK);
    // the body tips up around the hips when sitting
    c.save();
    if (sit) { c.translate(bx, shY + .02); c.rotate(-.55); c.translate(-bx, -(shY + .02)); }
    // far legs first, darker
    if (!sit) leg(bx + .03, shY, hindA(ph + Math.PI), hindK(ph + Math.PI), false);
    leg(fx + .03, shY, frontA(ph + Math.PI * 1.5), frontK(ph + Math.PI * 1.5), false);
    // the tail: wags when happy, hangs when sad
    const wag = happy ? Math.sin(t * 15) * .45 : Math.sin(t * 2) * .08, up = sad ? -.6 : happy ? .5 : .1;
    c.save(); c.translate(bx - .1 * k, shY - .05); c.rotate(-(up + wag) * .6);
    if (sp.tail === 'bush') {
      c.beginPath(); c.moveTo(0, -.02); c.quadraticCurveTo(-.16, -.03, -.27, .08); c.quadraticCurveTo(-.14, .07, 0, .04); c.closePath(); fs(c, fur, lw);
      if (sp.tip && !chalk) { ellipse(c, -.24, .06, .04, .025, .5); fs(c, light, lw); }
    } else if (sp.tail === 'thin') {
      c.beginPath(); c.moveTo(0, 0); c.quadraticCurveTo(-.14, -.06, -.22, -.16); c.lineWidth = .028; c.lineCap = 'round'; c.strokeStyle = chalk ? T.ink : INK; c.stroke();
      if (!chalk) { c.lineWidth = .016; c.strokeStyle = fur; c.stroke(); }
    } else if (sp.tail === 'up') {
      c.beginPath(); c.moveTo(0, 0); c.bezierCurveTo(-.1, -.02, -.12, -.2, -.06, -.3); c.quadraticCurveTo(-.03, -.35, .01, -.33); c.lineWidth = .03; c.lineCap = 'round'; c.strokeStyle = chalk ? T.ink : INK; c.stroke();
      if (!chalk) { c.lineWidth = .018; c.strokeStyle = fur; c.stroke(); }
    } else if (sp.tail === 'puff') { circle(c, -.02, 0, .05); fs(c, light, lw); }
    else { ellipse(c, -.01, 0, .035, .025); fs(c, fur, lw); }
    c.restore();
    // a long barrel with a deeper chest, a lighter belly, a darker saddle on the wolf, stripes on the tiger
    const body = sp.shell
      ? () => { c.beginPath(); c.ellipse(-.01 * k, shY - .01, .27 * k, .22 * k, 0, Math.PI, TAU); c.closePath(); }
      : () => { c.beginPath(); c.ellipse(-.02 * k, shY - .08, .24 * k, .12 * k, 0, 0, TAU); c.moveTo(fx + .16 * k, shY - .09); c.arc(fx + .02 * k, shY - .09, .14 * k, 0, TAU); if (full) { c.moveTo(.2 * k, shY + .0); c.ellipse(-.01 * k, shY + .0, .21 * k, .14 * k, 0, 0, TAU); } };
    if (sp.shell) {
      // a domed shell with plates and a pale rim, the legs and head poking out of it
      body(); c.fillStyle = chalk ? 'transparent' : sp.shell; c.fill();
      if (!chalk) {
        c.save(); body(); c.clip();
        c.strokeStyle = sp.dark; c.lineWidth = .012;
        for (const [px, py, pr] of [[-.01, -.13, .075], [-.15, -.07, .065], [.13, -.07, .065], [-.01, -.24, .05]]) {
          c.beginPath(); for (let i = 0; i < 6; i++) { const an = i / 6 * TAU + Math.PI / 6; c.lineTo(px * k + Math.cos(an) * pr * k, shY + py * k + Math.sin(an) * pr * k * .8); } c.closePath(); c.stroke();
        }
        c.restore();
        c.beginPath(); c.ellipse(-.01 * k, shY - .01, .285 * k, .035 * k, 0, 0, TAU); c.fillStyle = light; c.fill(); c.lineWidth = lw; c.strokeStyle = INK; c.stroke();
      }
    } else if (!chalk) {
      body(); c.lineWidth = lw * 2; c.strokeStyle = INK; c.stroke();
      body(); c.fillStyle = fur; c.fill();
      c.save(); body(); c.clip();
      ellipse(c, .03 * k, shY + .03, .3 * k, .07 * k); c.fillStyle = light; c.fill();
      if (sp.saddle) { c.globalAlpha *= .55; ellipse(c, -.08 * k, shY - .17, .22 * k, .07 * k); c.fillStyle = dark; c.fill(); c.globalAlpha /= .55; }
      if (sp.spots) for (const [sx2, sy2, sr] of [[-.12, -.1, .06], [.05, -.13, .045], [-.02, -.04, .035]]) { ellipse(c, sx2 * k, shY + sy2, sr * k, sr * .8 * k); c.fillStyle = dark; c.fill(); }
      if (sp.stripes) for (let i = 0; i < 5; i++) { c.beginPath(); c.moveTo(-.2 * k + i * .09 * k, shY - .18); c.quadraticCurveTo(-.17 * k + i * .09 * k, shY - .08, -.21 * k + i * .09 * k, shY - .02); c.lineWidth = .02; c.strokeStyle = dark; c.stroke(); }
      c.restore();
    }
    if (chalk || sp.shell) { body(); c.lineWidth = lw; c.strokeStyle = chalk ? T.ink : INK; c.stroke(); }
    // near legs over the body
    if (!sit) leg(bx, shY, hindA(ph), hindK(ph), true);
    else { ellipse(c, bx + .02, shY + .1, .11 * k, .08 * k, .3); fs(c, fur, lw); }
    leg(fx, shY, frontA(ph + Math.PI * .5), frontK(ph + Math.PI * .5), true);
    c.restore();
    neck(.11 * k - (chalk ? 0 : lw * 2), chalk ? T.ink : fur);
    }
    // the head, the face turned to the camera so the feelings read
    const hx = sp.hop || sp.upright ? HX : qhx, hy = sp.hop || sp.upright ? HY + nod : qhy;
    c.save(); c.translate(hx, hy); c.rotate((o.tilt || 0) * .6 + (sad ? .12 : 0) + (headDown ? .35 : 0)); c.translate(-hx, -hy);
    const ear = (sx) => {
      // ISSUE-245: ears act: straight up and quivering in shock, drooping down the sides when sad or worn out
      const shock = ['shock', 'scared'].includes(o.faceName) || pose === 'shock';
      const ex = hx + sx * hr * .55, ey = hy - hr * .7, back = sp.ear === 'long' && sad ? 1.65 : sad ? .5 : shock ? -.18 + Math.sin(t * 40) * .03 : 0;
      c.save(); c.translate(ex, ey); c.rotate(sx * (.25 + back));
      if (sp.ear === 'point') {
        c.beginPath(); c.moveTo(-hr * .38, .02); c.lineTo(0, -hr * .95); c.lineTo(hr * .38, .02); c.closePath(); fs(c, fur, lw);
        if (!chalk) { c.beginPath(); c.moveTo(-hr * .18, 0); c.lineTo(0, -hr * .6); c.lineTo(hr * .18, 0); c.closePath(); c.fillStyle = rh ? '#555555' : '#e9b3b3'; c.fill(); }
      } else if (sp.ear === 'long') {
        const el = sp.hop ? 1.45 : .75, ec = -hr * (sp.hop ? 1.5 : .9), ew = hr * (sp.hop ? .26 : .22);
        c.rotate(Math.sin(t * 1.7 + sx) * .04);
        ellipse(c, 0, ec, ew, hr * el); fs(c, fur, lw);
        if (!chalk) {
          ellipse(c, 0, ec + hr * .08, ew * .5, hr * el * .78); c.fillStyle = '#f2b4b8'; c.fill();
          if (sp.tipEar) { c.save(); ellipse(c, 0, ec, ew, hr * el); c.clip(); c.fillStyle = sp.tipEar; c.fillRect(-ew, ec - hr * el, ew * 2, hr * el * .28); c.restore(); ellipse(c, 0, ec, ew, hr * el); fs(c, null, lw); }
        }
      } else if (sp.ear === 'flop') { /* drawn over the head, below */ }
      else if (sp.ear === 'big') { c.rotate(-sx * .25); ellipse(c, sx * hr * .45, hr * .75, hr * .62, hr * .8); fs(c, fur, lw); if (!chalk) { ellipse(c, sx * hr * .45, hr * .75, hr * .4, hr * .58); c.fillStyle = '#d9a3a8'; c.fill(); } }
      else { const er = sp.bigEars ? .45 : .28; circle(c, 0, -hr * .15, hr * er); fs(c, fur, lw); if (sp.bigEars && !chalk) { circle(c, 0, -hr * .15, hr * er * .6); c.fillStyle = '#f0b8bc'; c.fill(); } }
      c.restore();
    };
    if (sp.mane) {
      // a lion's mane: a ring of dark tufts behind the head
      c.beginPath(); for (let i = 0; i <= 16; i++) { const an = i / 16 * TAU, rr = hr * (i % 2 ? 1.35 : 1.6); c.lineTo(hx + Math.cos(an) * rr, hy + Math.sin(an) * rr); } c.closePath(); fs(c, chalk ? null : sp.mane, lw);
    }
    if (sp.crest && !chalk) {
      c.beginPath(); c.moveTo(fx - .06, shY - .2); c.quadraticCurveTo(hx - .1, hy - .1, hx - hr * .2, hy - hr * .9);
      c.lineCap = 'round'; c.lineWidth = .05; c.strokeStyle = sp.crest; c.stroke();
    }
    if (sp.ear === 'side') for (const sx of [-1, 1]) { circle(c, hx + sx * hr * 1.0, hy - hr * .05, hr * .3); fs(c, fur, lw); if (!chalk) { circle(c, hx + sx * hr * 1.0, hy - hr * .05, hr * .17); c.fillStyle = light; c.fill(); } }
    else if (sp.ear !== 'none') { ear(-1); ear(1); }
    if (sp.horns || sp.antlers) for (const sx of [-1, 1]) {
      if (sp.bigHorns) { c.save(); c.translate(hx + sx * hr * .6, hy - hr * .55); c.beginPath(); c.moveTo(0, 0); c.quadraticCurveTo(sx * hr * .9, -hr * .1, sx * hr * .75, -hr * .75); c.lineCap = 'round'; c.lineWidth = .05; c.strokeStyle = INK; c.stroke(); c.lineWidth = .05 - lw * 2; c.strokeStyle = chalk ? T.paper : sp.horns; c.stroke(); c.restore(); continue; }
      c.save(); c.translate(hx + sx * hr * .45, hy - hr * .8); c.lineCap = 'round';
      c.beginPath(); c.moveTo(0, 0);
      if (sp.antlers) { c.lineTo(sx * hr * .25, -hr * .9); c.moveTo(sx * hr * .12, -hr * .45); c.lineTo(sx * hr * .5, -hr * .65); c.moveTo(sx * hr * .2, -hr * .72); c.lineTo(-sx * hr * .05, -hr * 1.05); }
      else c.quadraticCurveTo(sx * hr * .35, -hr * .3, sx * hr * .2, -hr * .55);
      c.lineWidth = .03; c.strokeStyle = INK; c.stroke(); c.lineWidth = .018; c.strokeStyle = chalk ? T.ink : (sp.horns || '#c8a77a'); c.stroke();
      c.restore();
    }
    // ISSUE-239: the head and the muzzle are ONE shape with one outline (no ring drawn across the face), the mouth is
    // an animal's: a line from under the nose back along the muzzle that turns up or down with the feeling, and opens
    // as a jaw when it talks or laughs — not a person's grin pasted on the snout
    const muzzle = !sp.trunk && !sp.pignose && !sp.faceMask && !sp.shell;
    const ml = .03 + .06 * sp.snout, mx = hx + ml * .55, my = hy + hr * .42, mrx = hr * .38 + ml * .5, mry = hr * .3;
    const headP = () => { c.beginPath(); c.arc(hx, hy, hr, 0, TAU); if (muzzle) { c.moveTo(mx + mrx, my); c.ellipse(mx, my, mrx, mry, 0, 0, TAU); } };
    if (chalk) { headP(); c.lineWidth = lw; c.strokeStyle = T.ink; c.stroke(); }
    else {
      headP(); c.lineWidth = lw * 2; c.strokeStyle = INK; c.lineJoin = 'round'; c.stroke();
      headP(); c.fillStyle = fur; c.fill();
      c.save(); headP(); c.clip(); c.fillStyle = light;
      if (sp.faceMask) {
        // a monkey's pale face: two eye lobes and a wide lower face
        circle(c, hx - hr * .3, hy - hr * .12, hr * .42); c.fill(); circle(c, hx + hr * .3, hy - hr * .12, hr * .42); c.fill(); ellipse(c, hx, hy + hr * .38, hr * .7, hr * .5); c.fill();
      } else if (!sp.shell) { ellipse(c, hx, hy + hr * .55, hr * .75, hr * .55); c.fill(); }
      if (muzzle) {
        ellipse(c, mx, my, mrx, mry); c.fill();
      }
      c.restore();
    }
    // floppy ears hang OVER the sides of the head (behind it they were hidden): dog, cow, goat, pig
    if (sp.ear === 'flop') for (const sx of [-1, 1]) {
      c.save(); c.translate(hx + sx * hr * .86, hy - hr * .5); c.rotate(-sx * (.22 - (sad ? .2 : 0)) + Math.sin(t * 2 + sx) * .04);
      ellipse(c, 0, hr * .4, hr * .24, hr * .5); fs(c, chalk ? null : dark, lw); c.restore();
    }
    const fm = (o.face && o.face.mouth) || 'smile';
    const chew = eat ? Math.max(0, Math.sin(t * (sp.hop || sp.whisk ? 14 : sp.graze ? 3.5 : 7))) * (sp.hop ? .3 : .5) : 0;
    const open = eat ? chew : fm === 'o' ? clamp((o.face.open || 1) * .55, .3, 1) : fm === 'grin' ? .55 : fm === 'teeth' ? .4 : 0;
    const ink2 = chalk ? T.ink : INK;
    // from the front of the mouth (fx0, fy0) back to its corner (bx0, by0); w = the size of the mouth; sym = a face
    // seen from the front (monkey), both corners move
    const mouth = (fx0, fy0, bx0, by0, w, sym) => {
      const up = fm === 'frown' ? -1 : fm === 'flat' || fm === 'o' ? 0 : 1, smirk = fm === 'smirk';
      const cy = by0 - up * w * .3 - (smirk ? w * .25 : 0), fy = sym ? fy0 - up * w * .3 : fy0;
      if (open > 0) {
        const jaw = w * (.3 + open * .75), midx = (fx0 + bx0) / 2;
        const jp = () => { c.beginPath(); c.moveTo(fx0, fy); c.quadraticCurveTo(midx, fy0 + w * .1, bx0, cy); c.quadraticCurveTo(midx + (sym ? 0 : w * .15), fy0 + jaw * 1.1, fx0 - (sym ? 0 : w * .05), fy0 + jaw * .85); c.closePath(); };
        jp(); fs(c, chalk ? null : '#5a1e24', lw * .8, ink2);
        if (!chalk) {
          c.save(); jp(); c.clip();
          if (fm === 'teeth') { c.fillStyle = '#ffffff'; c.fillRect(Math.min(fx0, bx0) - w, fy0 - w, Math.abs(fx0 - bx0) + w * 2, w * 1.12); }
          else { ellipse(c, midx + (sym ? 0 : w * .1), fy0 + jaw * .95, Math.abs(fx0 - bx0) * .35, jaw * .35); c.fillStyle = '#e8828f'; c.fill(); }
          c.restore(); jp(); fs(c, null, lw * .8, ink2);
        }
        // a happy dog's tongue hangs out
        if (sp.tongue && !chalk && fm !== 'teeth' && fm !== 'o') {
          c.beginPath(); c.moveTo(fx0 - w * .35, fy0 + jaw * .6); c.lineTo(fx0 - w * .02, fy0 + jaw * .6); c.quadraticCurveTo(fx0 + w * .02, fy0 + jaw * 1.9, fx0 - w * .2, fy0 + jaw * 1.9); c.quadraticCurveTo(fx0 - w * .4, fy0 + jaw * 1.9, fx0 - w * .35, fy0 + jaw * .6); c.closePath(); fs(c, '#ec7f8f', lw * .8, ink2);
          line(c, fx0 - w * .18, fy0 + jaw * .8, fx0 - w * .18, fy0 + jaw * 1.5, lw * .5, '#b8505f');
        }
      } else {
        c.beginPath(); c.moveTo(fx0, fy); c.quadraticCurveTo((fx0 + bx0) / 2, fy0 + w * (up > 0 ? .22 : up < 0 ? -.05 : 0), bx0, cy);
        c.lineWidth = lw * .9; c.strokeStyle = ink2; c.lineCap = 'round'; c.stroke();
      }
    };
    if (sp.trunk) {
      mouth(hx + hr * .38, hy + hr * .66, hx - hr * .02, hy + hr * .6, hr * .32);
      // the trunk hangs from the face and sways
      const sw = Math.sin(t * 2.4 + o.ch.idx) * .03;
      const cu = eat ? (Math.sin(t * 2.5) * .5 + .5) : 0;
      c.beginPath(); c.moveTo(hx + hr * .15, hy + hr * .2); c.bezierCurveTo(hx + hr * .7, hy + hr * .5, hx + hr * (.55 + cu * .9) + sw, hy + hr * (1.3 + cu * .2), hx + hr * (.85 - cu * .45) + sw, hy + hr * (1.6 - cu * .95));
      c.lineCap = 'round'; c.lineWidth = hr * .42; c.strokeStyle = INK; c.stroke(); if (!chalk) { c.lineWidth = hr * .42 - lw * 2; c.strokeStyle = fur; c.stroke(); }
    } else if (sp.pignose) {
      const px = hx + hr * .78, py = hy + hr * .12;
      mouth(hx + hr * .72, hy + hr * .5, hx + hr * .2, hy + hr * .52, hr * .38);
      ellipse(c, px, py, hr * .22, hr * .3); fs(c, chalk ? null : '#e98a9a', lw);
      for (const d of [-1, 1]) { ellipse(c, px + hr * .02, py + d * hr * .11, hr * .06, hr * .05); c.fillStyle = '#7a3a44'; c.fill(); }
    } else if (sp.faceMask) {
      for (const d of [-1, 1]) { circle(c, hx + d * hr * .07, hy + hr * .22, hr * .035); c.fillStyle = INK; c.fill(); }
      mouth(hx + hr * .3, hy + hr * .52, hx - hr * .3, hy + hr * .52, hr * .4, true);
    } else if (sp.shell) {
      // a turtle's face is smooth: two little nostrils and a beak line
      for (const d of [0, 1]) { circle(c, hx + hr * (.55 + d * .14), hy + hr * .05, hr * .035); c.fillStyle = INK; c.fill(); }
      mouth(hx + hr * .92, hy + hr * .3, hx + hr * .25, hy + hr * .48, hr * .42);
    } else {
      const nx = mx + ml * .5 + hr * .2, ny = my - hr * .12;
      const f0x = nx - hr * .05, f0y = my + mry * .45;
      // the line from the nose down to the mouth
      if (!sp.teeth) line(c, nx - hr * .02, ny + hr * .06, f0x, f0y, lw * .8, ink2);
      mouth(f0x, f0y, mx - mrx * .3, my + mry * .3, hr * .5);
      if (sp.teeth && !chalk && open === 0) { c.beginPath(); c.rect(nx - hr * .1, ny + hr * .12, hr * .16, hr * .17); fs(c, '#ffffff', lw * .6); line(c, nx - hr * .02, ny + hr * .12, nx - hr * .02, ny + hr * .29, lw * .5, INK); }
      ellipse(c, nx, ny + (eat ? Math.sin(t * 30) * hr * .02 : 0), hr * .13, hr * .09); fs(c, chalk ? null : (sp.nose || '#1d1a1e'), lw * .8);
      if (sp.whisk) for (const d of [-1, 0, 1]) { line(c, nx - hr * .05, ny + hr * .06, nx + hr * .75, ny + hr * (.04 + d * .22), lw * .45, chalk ? T.ink : INK); line(c, nx - hr * .25, ny + hr * .08, nx - hr * .95, ny + hr * (.06 + d * .22), lw * .45, chalk ? T.ink : INK); }
    }
    // the same faces as the people, smaller
    c.save(); c.translate(hx, hy - hr * .12); const fk = hr / .19 * .95; c.scale(fk, fk); drawFace(c, 0, 0, .19, { ...o.face, mouth: 'none' }, o); c.restore();
    c.restore();
    const m = c.getTransform(); const mp = new DOMPoint(...(grip || [mx + ml + hr * .3, my + .02])).matrixTransform(m);
    { const hp = new DOMPoint(hx, hy).matrixTransform(m); HEADPT[o.ch.id] = [hp.x, hp.y, hr * Math.hypot(m.a, m.b), Math.sign(m.a) || 1]; }
    HANDS[o.ch.id + 'R'] = [mp.x, mp.y, 0]; HANDS[o.ch.id + 'L'] = [mp.x, mp.y, 0];
    c.restore();
  }
  function drawStick(c, o) {
    const s = o.s, flip = o.flip || 1, ch = o.ch;
    const lw = .017, limbW = LOOK === 'rubberhose' ? .036 : .028;
    const chalk = LOOK === 'chalk';
    c.save(); c.translate(o.x, o.y); if (o.rot) c.rotate(o.rot);
    if (o.alpha != null) c.globalAlpha = o.alpha;
    if (!chalk) { c.save(); c.scale(s, s); ellipse(c, 0, 0, .2, .035); c.fillStyle = LOOK === 'podcast' ? 'rgba(0,0,0,.35)' : 'rgba(40,20,30,.2)'; c.fill(); c.restore(); }
    { const sq = o.squash || 1; c.scale(s * flip * clamp(Math.pow(sq, -.82), .6, 1.6), s * sq); } c.rotate(o.lean || 0); c.translate(0, o.bob || 0);
    const hipY = -.3, shY = -.535;
    if (!o.noLegs) for (const [k, side] of [['L', -1], ['R', 1]]) {
      const [a1, a2] = o.legs[k];
      const p = limbPts(side * .055, hipY, side, a1, a2, .155, .155);
      drawLimb(c, p, limbW, INK);
      if (LOOK === 'rubberhose') { ellipse(c, p[2][0] + side * .04, p[2][1] + .01, .075, .038); fs(c, INK, 0); }
      else { ellipse(c, p[2][0] + side * .022, p[2][1] + .004, .042, .022); fs(c, chalk ? null : INK, chalk ? .012 : 0); }
    }
    // torso: a bean
    const tw = o.body === 'full' ? .34 : .25, tTop = -.62, tBot = -.27;
    const torso = () => { c.beginPath(); c.roundRect(-tw / 2, tTop, tw, tBot - tTop, [.1, .1, .12, .12]); };
    if (chalk) { torso(); fs(c, null, .014); }
    else {
      torso(); c.fillStyle = LOOK === 'rubberhose' ? '#141414' : ch.col; c.fill();
      c.save(); torso(); c.clip();
      c.fillStyle = 'rgba(30,10,40,.18)'; c.fillRect(tw / 2 - tw * .38, tTop, tw * .4, 1);
      if (ch.tie) { c.beginPath(); c.moveTo(0, tTop + .01); c.lineTo(.03, tTop + .06); c.lineTo(0, tBot - .05); c.lineTo(-.03, tTop + .06); c.closePath(); c.fillStyle = '#1e1e2a'; c.fill(); c.fillStyle = '#f4f1ea'; c.fillRect(-tw, tTop, tw * 2, .02); }
      c.restore();
      torso(); fs(c, null, lw);
    }
    // arms
    for (const [k, side] of [['L', -1], ['R', 1]]) {
      const [a1, a2] = limbVal(o.arms[k], side, side * .1, shY, .14, .13);
      const p = limbPts(side * .1, shY, side, a1, a2, .14, .13);
      drawLimb(c, p, limbW, INK);
      if (LOOK === 'rubberhose') { circle(c, p[2][0], p[2][1], .046); fs(c, '#ffffff', .014); }
      else { circle(c, p[2][0], p[2][1], .03); fs(c, chalk ? null : INK, chalk ? .012 : 0); }
      const m = c.getTransform(); const pt = new DOMPoint(p[2][0], p[2][1]).matrixTransform(m);
      HANDS[ch.id + k] = [pt.x, pt.y, (p[3])];
    }
    // head
    const hr = LOOK === 'rubberhose' ? .2 : .19, hx = 0, hy = -.765;
    c.save(); c.translate(hx, hy); c.rotate(o.tilt || 0); c.translate(-hx, -hy);
    if (ch.hair === 'bun') { circle(c, hx - hr * .2, hy - hr * 1.05, hr * .42); fs(c, chalk ? null : '#3a2a22', lw); }
    if (ch.hair === 'long') { c.beginPath(); c.ellipse(hx, hy + hr * .15, hr * 1.12, hr * 1.18, 0, Math.PI * .95, Math.PI * 2.05); fs(c, chalk ? null : '#3a2a22', lw); }
    circle(c, hx, hy, hr);
    if (chalk) fs(c, null, .014);
    else {
      c.fillStyle = T.head; c.fill();
      c.save(); circle(c, hx, hy, hr); c.clip(); c.beginPath(); c.arc(hx, hy, hr + .01, 0, TAU); c.arc(hx - .045, hy - .04, hr, 0, TAU, true); c.fillStyle = T.headSh; c.fill(); c.restore();
      if (o.face.blush) { ellipse(c, hx - .1, hy + .06, .035, .02); ellipse(c, hx + .1, hy + .06, .035, .02); c.fillStyle = 'rgba(240,120,120,.4)'; c.fill(); }
      circle(c, hx, hy, hr); fs(c, null, lw);
    }
    if (ch.hair === 'tuft') { c.beginPath(); c.moveTo(hx - .06, hy - hr * .95); c.quadraticCurveTo(hx - .02, hy - hr * 1.5, hx + .02, hy - hr * .98); c.quadraticCurveTo(hx + .06, hy - hr * 1.45, hx + .08, hy - hr * .9); fs(c, null, .014); }
    if (ch.hat === 'cap') { c.beginPath(); c.arc(hx, hy - hr * .2, hr * 1.0, Math.PI, 0); c.closePath(); fs(c, chalk ? null : ch.col, lw); c.beginPath(); c.moveTo(hx + hr * .7, hy - hr * .22); c.quadraticCurveTo(hx + hr * 1.6, hy - hr * .25, hx + hr * 1.55, hy - hr * .1); c.lineTo(hx + hr * .7, hy - hr * .1); c.closePath(); fs(c, chalk ? null : ch.col, lw); }
    if (ch.hat === 'beret') { ellipse(c, hx - .02, hy - hr * .85, hr * .95, hr * .32, -.15); fs(c, chalk ? null : '#2a2a3a', lw); }
    if (ch.hat === 'bowler' || (LOOK === 'rubberhose' && ch.hat === 'none')) { c.beginPath(); c.arc(hx, hy - hr * .55, hr * .62, Math.PI, 0); c.closePath(); fs(c, INK, lw); ellipse(c, hx, hy - hr * .55, hr * .95, hr * .12); fs(c, INK, lw); }
    if (ch.hat === 'top') { c.beginPath(); c.roundRect(hx - hr * .6, hy - hr * 2.0, hr * 1.2, hr * 1.15, .01); fs(c, INK, lw); ellipse(c, hx, hy - hr * .85, hr * 1.0, hr * .16); fs(c, INK, lw); }
    drawFace(c, hx, hy, hr, o.face, o);
    { const m = c.getTransform(), hp = new DOMPoint(hx, hy).matrixTransform(m); HEADPT[ch.id] = [hp.x, hp.y, hr * Math.hypot(m.a, m.b), Math.sign(m.a) || 1]; }
    if (ch.glasses) { for (const sd of [-1, 1]) { circle(c, hx + sd * .072, hy - .005, .055); fs(c, null, .011); } line(c, hx - .017, hy - .01, hx + .017, hy - .01, .011); }
    c.restore();
    c.restore();
  }
  function drawFace(c, hx, hy, hr, f, o) {
    const ex = .072, ey = hy - .005, er = .042, look = f.look || [0, 0], kind = f.eyes || 'normal';
    const eyeCol = LOOK === 'chalk' ? T.ink : INK;
    for (const side of [-1, 1]) {
      const x = hx + side * ex, y = ey; const blink = f.blink || 0;
      c.lineWidth = .015; c.strokeStyle = eyeCol; c.lineCap = 'round';
      if (LOOK === 'rubberhose' && kind !== 'happy' && kind !== 'spiral') {
        // pie eyes: a tall black oval with a wedge cut out
        ellipse(c, x, y - .01, .03, .05 * (1 - blink * .9)); fs(c, INK, 0);
        c.beginPath(); c.moveTo(x + .004, y - .02); c.arc(x + .004, y - .02, .03, -1.2, -.5); c.closePath(); c.fillStyle = '#fff'; c.fill(); continue;
      }
      if (kind === 'happy') { c.beginPath(); c.arc(x, y + .015, .032, Math.PI * 1.1, Math.PI * 1.9); c.stroke(); continue; }
      if (kind === 'spiral') { c.beginPath(); const rot = (o.t || 0) * 9 * side; for (let a = 0; a < 14; a += .3) { const r = .004 + a * .0032; const px = x + Math.cos(a + rot) * r, py = y + Math.sin(a + rot) * r; a ? c.lineTo(px, py) : c.moveTo(px, py); } c.lineWidth = .011; c.stroke(); continue; }
      const r = kind === 'wide' ? er * 1.3 : er; const pr = kind === 'wide' ? r * .3 : .45 * r;
      c.save(); ellipse(c, x, y, r, r * (1 - blink * .92));
      if (LOOK !== 'chalk') { c.fillStyle = '#fff'; c.fill(); }
      c.lineWidth = .013; c.strokeStyle = eyeCol; c.stroke(); c.clip();
      const px = x + look[0] * r * .45, py = y + look[1] * r * .45;
      circle(c, px, py, pr); c.fillStyle = eyeCol; c.fill();
      if (LOOK !== 'chalk') { circle(c, px - pr * .35, py - pr * .35, pr * .3); c.fillStyle = '#fff'; c.fill(); }
      if (kind === 'smug' || kind === 'half') { c.fillStyle = T.head || T.paper; c.fillRect(x - r - .01, y - r - .01, r * 2 + .02, r * (kind === 'half' ? .9 : 1.05)); line(c, x - r, y - r * (kind === 'half' ? .1 : -.05), x + r, y - r * (kind === 'half' ? .1 : -.05), .014, eyeCol); }
      c.restore();
    }
    const by = ey - .07 - (f.browUp || 0) * .03, ba = f.browAng || 0;
    for (const side of [-1, 1]) {
      const up = f.browOne === side ? .03 : 0; c.save(); c.translate(hx + side * ex, by - up); c.rotate(side * ba);
      c.beginPath(); c.moveTo(-.03, .006); c.quadraticCurveTo(0, -.01, .03, .006); c.lineWidth = .014; c.strokeStyle = eyeCol; c.stroke(); c.restore();
    }
    const mx = hx, my = hy + .085, m = f.mouth || 'smile';
    c.lineWidth = .014; c.strokeStyle = eyeCol; c.lineCap = 'round';
    if (m === 'smile') { c.beginPath(); c.arc(mx, my - .04, .045, .5, Math.PI - .5); c.stroke(); }
    else if (m === 'flat') line(c, mx - .03, my, mx + .03, my, .014, eyeCol);
    else if (m === 'frown') { c.beginPath(); c.arc(mx, my + .04, .04, Math.PI + .6, -.6); c.stroke(); }
    else if (m === 'smirk') { c.beginPath(); c.moveTo(mx - .035, my + .005); c.quadraticCurveTo(mx + .01, my + .02, mx + .045, my - .02); c.stroke(); }
    else if (m === 'o') { ellipse(c, mx, my + .005, .02, .026 * (f.open || 1)); fs(c, LOOK === 'chalk' ? null : '#5a1e24', .012, eyeCol); }
    else if (m === 'grin' || m === 'teeth') {
      const w = .058, h = .042;
      const mp = () => { c.beginPath(); if (m === 'grin') { c.moveTo(mx - w, my - .015); c.quadraticCurveTo(mx, my - .005, mx + w, my - .015); c.quadraticCurveTo(mx + w * .8, my + h * 1.5, mx, my + h * 1.3); c.quadraticCurveTo(mx - w * .8, my + h * 1.5, mx - w, my - .015); c.closePath(); } else c.roundRect(mx - w * .7, my - h / 2, w * 1.4, h, .012); };
      mp(); c.fillStyle = LOOK === 'chalk' ? 'rgba(0,0,0,0)' : m === 'grin' ? '#7a2630' : '#fff'; c.fill();
      if (m === 'teeth') { c.save(); mp(); c.clip(); line(c, mx - w, my, mx + w, my, .008, eyeCol); c.restore(); }
      mp(); c.lineWidth = .013; c.strokeStyle = eyeCol; c.stroke();
    }
    if (f.tear) { c.beginPath(); const tx = hx + .085, ty = hy + .03 + ((o.t || 0) * .12 % .12); c.moveTo(tx, ty - .02); c.quadraticCurveTo(tx + .02, ty + .01, tx, ty + .025); c.quadraticCurveTo(tx - .02, ty + .01, tx, ty - .02); fs(c, '#8fd8ff', .008, eyeCol); }
    if (f.sweat) { c.beginPath(); const sx = hx + hr * .95, sy = hy - hr * .5; c.moveTo(sx, sy - .03); c.quadraticCurveTo(sx + .025, sy + .01, sx, sy + .02); c.quadraticCurveTo(sx - .025, sy + .01, sx, sy - .03); fs(c, '#8fd8ff', .008, eyeCol); }
  }

  // ---------- signs above the head (ISSUE-241) ----------
  // the comic-strip signs for what a character feels (Mort Walker's "emanata": sweat drops, zzz, an anger mark…),
  // drawn in screen pixels round the head point [x, y, head radius, facing]; q = 0..1 as the sign pops in
  function drawEmote(c, kind, hp, t, q) {
    const [x, y, r0, dir] = hp, r = Math.max(48, r0 * 1.2), pop = backOut(clamp(q)), lw = Math.max(2, r * .07);
    c.lineJoin = 'round'; c.lineCap = 'round';
    const drop = (dx, dy, sz, rot) => { c.save(); c.translate(dx, dy); c.rotate(rot); c.beginPath(); c.moveTo(0, -sz); c.quadraticCurveTo(sz * .8, sz * .2, 0, sz * .7); c.quadraticCurveTo(-sz * .8, sz * .2, 0, -sz); c.fillStyle = '#8fd8ff'; c.fill(); c.lineWidth = lw * .8; c.strokeStyle = INK; c.stroke(); c.restore(); };
    const heart = (hx, hy, sz) => { c.beginPath(); c.moveTo(hx, hy + sz * .35); c.bezierCurveTo(hx - sz, hy - sz * .3, hx - sz * .45, hy - sz, hx, hy - sz * .45); c.bezierCurveTo(hx + sz * .45, hy - sz, hx + sz, hy - sz * .3, hx, hy + sz * .35); c.fillStyle = '#e8506a'; c.fill(); c.lineWidth = lw * .7; c.strokeStyle = INK; c.stroke(); };
    const star = (sx, sy, sz) => { c.beginPath(); for (let i = 0; i < 8; i++) { const a = i / 8 * TAU - Math.PI / 2, rr = i % 2 ? sz * .35 : sz; c.lineTo(sx + Math.cos(a) * rr, sy + Math.sin(a) * rr); } c.closePath(); c.fillStyle = '#ffd84a'; c.fill(); c.lineWidth = lw * .6; c.strokeStyle = INK; c.stroke(); };
    const word = (str, wx, wy, sz, col) => { c.font = `800 ${sz}px ${FONT}`; c.textAlign = 'center'; c.textBaseline = 'middle'; c.lineWidth = sz * .16; c.strokeStyle = '#fff'; c.strokeText(str, wx, wy); c.fillStyle = col; c.fillText(str, wx, wy); };
    if (kind === 'zzz') for (let i = 0; i < 3; i++) { const ph = (t * .5 + i / 3) % 1; c.globalAlpha = Math.min(1, (1 - ph) * 1.6); word('Z', x + dir * r * (.9 + ph * 1.1), y - r * (.9 + ph * 1.6), r * (.45 + ph * .5), '#3a4a9a'); }
    else if (kind === 'sweat') { const b = Math.sin(t * 6) * r * .05; drop(x + dir * r * 1.05, y - r * .55 + b, r * .22 * pop, dir * .5); drop(x + dir * r * 1.25, y - r * .1 + b, r * .17 * pop, dir * .9); }
    else if (kind === 'anger') { const sz = r * .45 * pop * (1 + Math.sin(t * 9) * .08), ax = x + dir * r * .8, ay = y - r * .85; c.strokeStyle = '#d6283a'; c.lineWidth = lw * 1.3; for (let i = 0; i < 4; i++) { const a = i * Math.PI / 2 + Math.PI / 4; c.beginPath(); c.arc(ax + Math.cos(a) * sz, ay + Math.sin(a) * sz, sz * .55, a + Math.PI * .75, a + Math.PI * 1.25); c.stroke(); } }
    else if (kind === '!' || kind === '?') word(kind, x + dir * r * .3, y - r * 1.75, r * 1.1 * pop, kind === '!' ? '#d6283a' : '#2f63c9');
    else if (kind === 'heart') for (let i = 0; i < 3; i++) { const ph = (t * .45 + i / 3) % 1; c.globalAlpha = Math.min(1, (1 - ph) * 1.8); heart(x + dir * r * (.4 + Math.sin(ph * 6 + i) * .4), y - r * (1 + ph * 1.6), r * .3); }
    else if (kind === 'music') for (let i = 0; i < 2; i++) { const ph = (t * .5 + i / 2) % 1, nx = x + dir * r * (1 + ph * .8), ny = y - r * (.7 + ph * 1.4); c.globalAlpha = Math.min(1, (1 - ph) * 1.8); ellipse(c, nx, ny, r * .15, r * .11, -.4); c.fillStyle = INK; c.fill(); line(c, nx + r * .13, ny, nx + r * .13, ny - r * .55, lw, INK); line(c, nx + r * .13, ny - r * .55, nx + r * .35, ny - r * .4, lw, INK); }
    else if (kind === 'sparkle') for (let i = 0; i < 4; i++) { const a = i / 4 * TAU + .4, tw = Math.max(0, Math.sin(t * 5 + i * 1.7)); star(x + Math.cos(a) * r * 1.5, y - r * .2 + Math.sin(a) * r * 1.3, r * .22 * tw * pop); }
    else if (kind === 'shock') { c.strokeStyle = INK; c.lineWidth = lw; for (let i = -2; i <= 2; i++) { const a = -Math.PI / 2 + i * .45, r1 = r * (1.25 + .1 * Math.sin(t * 20)), r2 = r1 + r * .4 * pop; c.beginPath(); c.moveTo(x + Math.cos(a) * r1, y + Math.sin(a) * r1); c.lineTo(x + Math.cos(a) * r2, y + Math.sin(a) * r2); c.stroke(); } }
    else if (kind === 'burp') { const ph = (t * .45) % 1; if (ph < .5) { const q2 = ph / .5; c.globalAlpha = 1 - q2; for (const [dx, dy, rr] of [[0, 0, .22], [.2, -.12, .17], [-.15, -.16, .15]]) { circle(c, x + dir * r * (1.25 + dx + q2 * .4), y + r * (.35 + dy - q2 * .6), r * rr * (1 + q2)); c.fillStyle = '#ffffff'; c.fill(); c.lineWidth = lw * .6; c.strokeStyle = INK; c.stroke(); } } }
    c.globalAlpha = 1;
  }

  // ---------- props (icons) ----------
  function prop(c, name, x, y, r, t) {
    c.save(); c.translate(x, y); c.scale(r / 100, r / 100);
    const A = LOOK === 'chalk' ? null : undefined;
    const fill = col => LOOK === 'chalk' ? null : col;
    const lw = 7;
    switch (name) {
      case 'coffee': c.beginPath(); c.roundRect(-45, -40, 80, 90, [4, 4, 22, 22]); fs(c, fill('#f4f1ea'), lw); c.beginPath(); c.arc(40, 5, 22, -1.4, 1.4); fs(c, null, lw); c.fillStyle = fill('#7a4a2a') || 'rgba(0,0,0,0)'; c.fillRect(-38, -32, 66, 14); for (let i = -1; i <= 1; i++) { c.beginPath(); c.moveTo(i * 22 - 5, -55); c.bezierCurveTo(i * 22 + 10, -75 - Math.sin(t * 4 + i) * 8, i * 22 - 15, -90, i * 22, -110); fs(c, null, 5); } break;
      case 'money': c.rotate(-.12); c.beginPath(); c.roundRect(-90, -50, 180, 100, 10); fs(c, fill('#7fcf8a'), lw); circle(c, 0, 0, 30); fs(c, fill('#bff0c4'), 5); text(c, '฿', 0, 2, 44, LOOK === 'chalk' ? T.ink : '#1d5a2a'); break;
      case 'coin': circle(c, 0, 0, 60); fs(c, fill('#f5c63a'), lw); circle(c, 0, 0, 42); fs(c, null, 4); text(c, '฿', 0, 3, 52, LOOK === 'chalk' ? T.ink : '#7a5410'); break;
      case 'phone': c.beginPath(); c.roundRect(-45, -85, 90, 170, 16); fs(c, fill('#2a2d38'), lw); c.beginPath(); c.roundRect(-35, -68, 70, 128, 6); fs(c, fill('#9fd3ff'), 0); circle(c, 0, 70, 6); fs(c, fill('#ddd'), 0); break;
      case 'laptop': c.beginPath(); c.roundRect(-80, -70, 160, 105, 8); fs(c, fill('#2a2d38'), lw); c.beginPath(); c.roundRect(-68, -58, 136, 80, 4); fs(c, fill('#9fd3ff'), 0); c.beginPath(); c.moveTo(-105, 35); c.lineTo(105, 35); c.lineTo(90, 55); c.lineTo(-90, 55); c.closePath(); fs(c, fill('#c9ccd6'), lw); break;
      case 'heart': c.beginPath(); c.moveTo(0, 60); c.bezierCurveTo(-110, -10, -60, -90, 0, -40); c.bezierCurveTo(60, -90, 110, -10, 0, 60); fs(c, fill('#ef4b6c'), lw); break;
      case 'idea': circle(c, 0, -20, 55); fs(c, fill('#ffe27a'), lw); c.beginPath(); c.roundRect(-25, 30, 50, 34, 6); fs(c, fill('#b9bdc8'), lw); for (let i = 0; i < 7; i++) { const a = -Math.PI / 2 + (i - 3) * .45; line(c, Math.cos(a) * 75, -20 + Math.sin(a) * 75, Math.cos(a) * (95 + Math.sin(t * 6) * 6), -20 + Math.sin(a) * (95 + Math.sin(t * 6) * 6), 6, LOOK === 'chalk' ? T.ink : '#f2b52a'); } break;
      case 'clock': circle(c, 0, 0, 70); fs(c, fill('#fff'), lw); line(c, 0, 0, Math.cos(t * 2 - 1.5) * 45, Math.sin(t * 2 - 1.5) * 45, 7, LOOK === 'chalk' ? T.ink : INK); line(c, 0, 0, 0, -32, 7, LOOK === 'chalk' ? T.ink : INK); break;
      case 'house': c.beginPath(); c.moveTo(-80, -10); c.lineTo(0, -85); c.lineTo(80, -10); c.closePath(); fs(c, fill('#e0392f'), lw); c.beginPath(); c.rect(-62, -10, 124, 80); fs(c, fill('#f4e3c3'), lw); c.beginPath(); c.rect(-16, 20, 32, 50); fs(c, fill('#8a5a3a'), 5); break;
      case 'car': c.beginPath(); c.roundRect(-100, -20, 200, 55, 14); fs(c, fill('#2f63c9'), lw); c.beginPath(); c.moveTo(-55, -20); c.lineTo(-30, -60); c.lineTo(40, -60); c.lineTo(65, -20); c.closePath(); fs(c, fill('#9fd3ff'), lw); circle(c, -55, 38, 22); fs(c, fill('#2a2a2a'), lw); circle(c, 55, 38, 22); fs(c, fill('#2a2a2a'), lw); break;
      case 'book': c.beginPath(); c.moveTo(0, -50); c.quadraticCurveTo(-50, -70, -95, -50); c.lineTo(-95, 55); c.quadraticCurveTo(-50, 35, 0, 55); c.quadraticCurveTo(50, 35, 95, 55); c.lineTo(95, -50); c.quadraticCurveTo(50, -70, 0, -50); c.closePath(); fs(c, fill('#fff'), lw); line(c, 0, -50, 0, 55, 6, LOOK === 'chalk' ? T.ink : INK); break;
      case 'question': text(c, '?', 0, 0, 190, LOOK === 'chalk' ? T.accent : '#f2b52a', LOOK === 'chalk' ? T.paper : INK, 12, 800); break;
      case 'exclaim': text(c, '!', 0, 0, 190, LOOK === 'chalk' ? T.accent : '#e0392f', LOOK === 'chalk' ? T.paper : INK, 12, 800); break;
      case 'chart': case 'down': { const up = name === 'chart'; const hs = up ? [40, 70, 105, 140] : [140, 105, 70, 40]; hs.forEach((h, i) => { const k = clamp((t * 2.2) - i * .25); c.beginPath(); c.rect(-90 + i * 46, 70 - h * backOut(k), 36, h * backOut(k)); fs(c, fill(up ? '#3fa35b' : '#e0392f'), 6); }); line(c, -100, 72, 100, 72, 7, LOOK === 'chalk' ? T.ink : INK); break; }
      case 'gift': c.beginPath(); c.rect(-70, -30, 140, 100); fs(c, fill('#ef4b6c'), lw); c.beginPath(); c.rect(-80, -55, 160, 30); fs(c, fill('#ef4b6c'), lw); c.fillStyle = fill('#ffe27a') || 'rgba(0,0,0,0)'; c.fillRect(-12, -55, 24, 125); break;
      case 'star': { c.beginPath(); for (let i = 0; i < 10; i++) { const a = -Math.PI / 2 + i * Math.PI / 5 + t; const rr = i % 2 ? 36 : 80; c.lineTo(Math.cos(a) * rr, Math.sin(a) * rr); } c.closePath(); fs(c, fill('#ffe14d'), lw); break; }
      case 'fire': c.beginPath(); c.moveTo(0, 70); c.bezierCurveTo(-80, 60, -60, -10, -20, -40 + Math.sin(t * 9) * 6); c.bezierCurveTo(-15, -10, 10, -10, 5, -80 + Math.sin(t * 7) * 8); c.bezierCurveTo(60, -30, 80, 50, 0, 70); fs(c, fill('#ff8a2a'), lw); break;
      case 'food': c.beginPath(); c.arc(0, 0, 80, 0, Math.PI); c.closePath(); fs(c, fill('#f4f1ea'), lw); c.beginPath(); c.ellipse(0, 0, 70, 22, 0, Math.PI, 0); fs(c, fill('#f2b52a'), 5); break;
      case 'trash': c.beginPath(); c.moveTo(-60, -40); c.lineTo(60, -40); c.lineTo(48, 80); c.lineTo(-48, 80); c.closePath(); fs(c, fill('#8a93a3'), lw); c.beginPath(); c.roundRect(-72, -62, 144, 22, 6); fs(c, fill('#6c7484'), lw); break;
      case 'check': circle(c, 0, 0, 70); fs(c, fill('#3fa35b'), lw); c.beginPath(); c.moveTo(-32, 0); c.lineTo(-8, 26); c.lineTo(36, -26); fs(c, null, 12, LOOK === 'chalk' ? T.ink : '#fff'); break;
      case 'cross': circle(c, 0, 0, 70); fs(c, fill('#e0392f'), lw); line(c, -28, -28, 28, 28, 12, LOOK === 'chalk' ? T.ink : '#fff'); line(c, 28, -28, -28, 28, 12, LOOK === 'chalk' ? T.ink : '#fff'); break;
      // ISSUE-234: the things fables and everyday stories handle
      case 'jar': {
        // a glass jar: pebbles (or coins) up to the fill level, a lid
        const lvl = clamp(PROP_FILL == null ? .4 : PROP_FILL), top = -70, bot = 80, h = (bot - top - 10) * lvl;
        c.save(); c.beginPath(); c.roundRect(-62, top, 124, bot - top, [14, 14, 26, 26]); c.clip();
        const R = rng(7); for (let yy = bot - 14; yy > bot - 10 - h; yy -= 16) for (let xx = -54 + (yy % 2 ? 0 : 8); xx < 54; xx += 18) { ellipse(c, xx + (R() - .5) * 6, yy, 10, 8, R()); fs(c, fill(['#a9a49b', '#8f8a82', '#c4beb4'][Math.floor(R() * 3)]), 2); }
        c.restore();
        c.beginPath(); c.roundRect(-62, top, 124, bot - top, [14, 14, 26, 26]); c.fillStyle = 'rgba(190,225,245,.25)'; c.fill(); c.lineWidth = lw; c.strokeStyle = LOOK === 'chalk' ? T.ink : INK; c.stroke();
        c.beginPath(); c.roundRect(-52, top - 26, 104, 26, 6); fs(c, fill('#b5651d'), lw);
        line(c, -40, top + 20, -40, bot - 30, 6, 'rgba(255,255,255,.6)');
        break;
      }
      case 'stone': ellipse(c, 0, 10, 70, 48, -.15); fs(c, fill('#a9a49b'), lw); ellipse(c, -18, -6, 22, 12, -.3); c.fillStyle = 'rgba(255,255,255,.35)'; c.fill(); break;
      case 'carrot': c.beginPath(); c.moveTo(-18, -40); c.lineTo(18, -40); c.lineTo(0, 85); c.closePath(); fs(c, fill('#ef7d2d'), lw); for (let i = 0; i < 3; i++) line(c, -10 + i * 4, -10 + i * 25, 6 + i * 2, -6 + i * 25, 4, LOOK === 'chalk' ? T.ink : '#b5531d'); for (const a of [-.5, 0, .5]) { c.save(); c.translate(0, -40); c.rotate(a); c.beginPath(); c.ellipse(0, -30, 10, 32, 0, 0, TAU); fs(c, fill('#3fa35b'), 5); c.restore(); } break;
      // ISSUE-243: the START: a painted line across the ground and a small red pennant (the checkered flag is the finish)
      case 'start': {
        c.beginPath(); c.moveTo(-70, 86); c.lineTo(70, 86); c.lineTo(150, 170); c.lineTo(-150, 170); c.closePath(); fs(c, fill('#ffffff'), lw * .7);
        line(c, 95, 88, 95, -60, 8, LOOK === 'chalk' ? T.ink : '#5a4a3a');
        c.beginPath(); c.moveTo(95, -60); c.quadraticCurveTo(140, -48 + Math.sin(t * 6) * 5, 175, -38 + Math.sin(t * 6 + 1) * 6); c.quadraticCurveTo(140, -26, 95, -18); c.closePath(); fs(c, fill('#e0392f'), lw * .8);
        break;
      }
      case 'flag': line(c, -40, 90, -40, -90, 9, LOOK === 'chalk' ? T.ink : '#5a4a3a'); c.beginPath(); for (let i = 0; i <= 8; i++) { const xx = -40 + i * 13; c.lineTo(xx, -88 + Math.sin(t * 6 + i * .8) * 6); } for (let i = 8; i >= 0; i--) { const xx = -40 + i * 13; c.lineTo(xx, -20 + Math.sin(t * 6 + i * .8) * 6); } c.closePath(); fs(c, fill('#ffffff'), lw); for (let i = 0; i < 4; i++) for (let j = 0; j < 2; j++) if ((i + j) % 2) { c.fillStyle = LOOK === 'chalk' ? T.ink : INK; c.fillRect(-40 + i * 26, -84 + j * 32 + Math.sin(t * 6 + i * 1.6) * 6, 26, 30); } break;
      case 'trophy': c.beginPath(); c.moveTo(-60, -70); c.lineTo(60, -70); c.quadraticCurveTo(60, 20, 0, 30); c.quadraticCurveTo(-60, 20, -60, -70); fs(c, fill('#f5c63a'), lw); c.beginPath(); c.arc(-62, -35, 26, Math.PI * .5, Math.PI * 1.5); c.arc(62, -35, 26, -Math.PI * .5, Math.PI * .5); c.lineWidth = lw; c.strokeStyle = LOOK === 'chalk' ? T.ink : INK; c.stroke(); c.beginPath(); c.rect(-12, 30, 24, 30); fs(c, fill('#f5c63a'), lw); c.beginPath(); c.roundRect(-45, 60, 90, 26, 6); fs(c, fill('#8a5a2b'), lw); break;
      case 'box': c.beginPath(); c.rect(-75, -30, 150, 100); fs(c, fill('#c8955a'), lw); c.save(); c.translate(0, -30 - (PROP_OPEN || 0) * 70); c.rotate(-(PROP_OPEN || 0) * .5); c.beginPath(); c.rect(-82, -26, 164, 26); fs(c, fill('#b07f45'), lw); c.restore(); line(c, 0, -30, 0, 70, 5, LOOK === 'chalk' ? T.ink : '#8a6538'); break;
      case 'key': circle(c, -45, 0, 32); fs(c, fill('#f5c63a'), lw); circle(c, -45, 0, 12); fs(c, fill(T.paper), 4); c.beginPath(); c.rect(-15, -10, 100, 20); fs(c, fill('#f5c63a'), lw); c.beginPath(); c.rect(50, 10, 14, 22); c.rect(72, 10, 12, 16); fs(c, fill('#f5c63a'), 5); break;
      case 'letter': c.beginPath(); c.rect(-90, -55, 180, 110); fs(c, fill('#f4f1ea'), lw); c.beginPath(); c.moveTo(-90, -55); c.lineTo(0, 15); c.lineTo(90, -55); fs(c, null, 5); break;
      // ISSUE-238: a landmark tree (a wide banyan with hanging roots) and a carrot patch; both stand on the ground
      case 'tree': {
        c.beginPath(); c.moveTo(-22, 100); c.quadraticCurveTo(-14, 30, -10, -20); c.lineTo(10, -20); c.quadraticCurveTo(14, 30, 22, 100); c.closePath(); fs(c, fill('#7a5232'), lw * .6);
        for (const rx of [-62, -40, 38, 60]) line(c, rx, -12, rx + Math.sin(t * 1.3 + rx) * 2, 70 + (rx % 3) * 6, 3, LOOK === 'chalk' ? T.ink : '#6b4a2b');
        const crown = () => { c.beginPath(); for (const [bx, by, br] of [[-55, -30, 42], [0, -55, 52], [55, -30, 42], [-28, -70, 40], [30, -72, 40], [0, -20, 40]]) { c.moveTo(bx + br, by); c.arc(bx, by, br, 0, TAU); } };
        crown(); c.lineWidth = lw * 1.2; c.strokeStyle = LOOK === 'chalk' ? T.ink : INK; c.stroke(); crown(); c.fillStyle = fill('#3f8a4a') || 'rgba(0,0,0,0)'; c.fill();
        c.fillStyle = LOOK === 'chalk' ? 'transparent' : 'rgba(255,255,255,.12)'; for (const [bx, by] of [[-40, -60], [20, -80], [50, -40]]) { circle(c, bx, by, 16); c.fill(); }
        break;
      }
      case 'carrots': {
        // a little field: a soil bed with carrot tops; with `then: gone` it is eaten bare, leaving the soil
        ellipse(c, 0, 18, 110, 26); fs(c, fill('#8a5a34'), lw * .7);
        if (!PROP_BARE) for (let i = 0; i < 5; i++) {
          const cx = -80 + i * 40, cy = 8 + (i % 2) * 6;
          c.beginPath(); c.moveTo(cx - 9, cy); c.lineTo(cx + 9, cy); c.lineTo(cx, cy + 22); c.closePath(); fs(c, fill('#ef7d2d'), 4);
          for (const a of [-.45, 0, .45]) { c.save(); c.translate(cx, cy); c.rotate(a + Math.sin(t * 2 + i) * .05); ellipse(c, 0, -20, 6, 20); fs(c, fill('#3fa35b'), 3); c.restore(); }
        }
        break;
      }
      default: circle(c, 0, 0, 50); fs(c, fill('#ffe27a'), lw); text(c, String(name).slice(0, 2), 0, 2, 44, LOOK === 'chalk' ? T.ink : INK);
    }
    c.restore();
  }
  // a thing that changes during the shot (ISSUE-234): fills up, counts, piles up, moves, breaks, opens, goes, glows
  let PROP_FILL = null, PROP_OPEN = 0, PROP_BARE = false;
  // ISSUE-238: each thing has its own natural size and stands on the ground (its foot at the ground line),
  // so a flag is a flag on the ground and a pebble is a pebble; `size` scales it, `air: true` lets it float
  const isGrounded = p => PROP_NAT[p.icon] && !p.air && !p.hold && !(p.then && (p.then.x != null || p.then.y != null));
  function propPos(p, s) {
    const nat = PROP_NAT[p.icon] || [1, 0], r = 95 * (+p.size || 1) * nat[0], x = (+p.x || .5) * W;
    if (isGrounded(p)) return { x, y: groundAt(s.bg, x) - r * nat[1] + 4, r, ground: true };
    return { x, y: (+p.y || .42) * H, r, ground: false };
  }
  // the ground's height at x: flat, except on a hill, which rises from left to right to a top
  function groundAt(kind, x) {
    if (kind !== 'hill') return GROUND;
    const q = clamp((x / W - .18) / .62);
    return GROUND - 430 * q * q * (3 - 2 * q);
  }
  function slopeAt(kind, x) { return Math.atan2(groundAt(kind, x + 20) - groundAt(kind, x - 20), 40); }
  function propPhase(p, s, lt) {
    // the change runs from when the thing appears to its `then` moment (or the end of the shot)
    const a = p._at != null ? p._at : .3, b = p.then && p.then._at != null ? p.then._at : Math.max(a + .4, s.dur - .5);
    return { grow: ease(clamp((lt - a - .2) / Math.max(.3, b - a - .2))), after: p.then && p.then._at != null ? clamp((lt - p.then._at) / .45) : 0 };
  }
  function drawProp(c, p, x, y, r, t, lt, s) {
    const ph = propPhase(p, s, lt), th = p.then || {};
    if (th.x != null || th.y != null) {
      // moving into something that stands on the ground (a pebble into the jar): land in its mouth, wherever it now stands
      const tx = p._into ? p._into.x : th.x != null ? +th.x * W : x, ty = p._into ? p._into.y : th.y != null ? +th.y * H : y;
      const q = ease(ph.after); x = lerp(x, tx, q); y = lerp(y, ty, q) - Math.sin(q * Math.PI) * 120;
      if (p._into && ph.after >= 1) return;
    }
    if (th.state === 'gone' && p.icon === 'carrots') PROP_BARE = ph.after > .5;
    else if (th.state === 'gone') { r *= 1 - ph.after; if (r <= 1) return; }
    if (th.state === 'glow' || p.glow) { const g = .5 + .5 * Math.sin(t * 5); c.save(); c.globalAlpha *= .35 + .25 * g; circle(c, x, y, r * (1.05 + .1 * g)); c.fillStyle = '#fff3a0'; c.fill(); c.restore(); }
    PROP_FILL = Array.isArray(p.fill) ? lerp(+p.fill[0] || 0, +p.fill[1] || 0, ph.grow) : p.fill != null ? +p.fill : null;
    PROP_OPEN = th.state === 'open' ? backOut(ph.after) : 0;
    if (th.state === 'break' && ph.after > 0) {
      // two halves falling apart
      for (const side of [-1, 1]) {
        c.save(); c.beginPath(); c.rect(side < 0 ? x - r * 1.5 : x, y - r * 1.5, r * 1.5, r * 3); c.clip();
        c.translate(side * ph.after * r * .5, ph.after * ph.after * r * .8); c.translate(x, y); c.rotate(side * ph.after * .6); c.translate(-x, -y);
        prop(c, p.icon, x, y, r, t); c.restore();
      }
    } else if (Array.isArray(p.stack)) {
      // a pile that grows: each new one drops on top
      const n = Math.max(1, Math.round(lerp(+p.stack[0] || 1, +p.stack[1] || 1, ph.grow)));
      for (let k = 0; k < Math.min(n, 12); k++) prop(c, p.icon, x + ((k * 37) % 3 - 1) * r * .18, y - k * r * .32, r * .8, t);
    } else prop(c, p.icon, x, y, r, t);
    PROP_FILL = null; PROP_OPEN = 0; PROP_BARE = false;
    if (Array.isArray(p.count)) {
      // the number sits on the thing it counts
      const v = Math.round(lerp(+p.count[0] || 0, +p.count[1] || 0, ph.grow));
      text(c, v.toLocaleString('en-US'), x, y - r * 1.15, Math.max(40, r * .55), '#ffffff', '#1d1a22', 10, 900);
    }
  }

  // ---------- backgrounds ----------
  const GROUND = 1460, FIG = 560;
  function bg(c, kind, t, cam) {
    const P = T.paper;
    c.fillStyle = P; c.fillRect(-W, -H, W * 3, H * 3);
    if (LOOK === 'chalk') {
      // the board, with a little chalk dust that never moves
      const R = rng(99); c.fillStyle = 'rgba(255,255,255,.035)';
      for (let i = 0; i < 900; i++) { c.fillRect(-W * .5 + R() * W * 2, -H * .2 + R() * H * 1.4, 2 + R() * 3, 1 + R() * 2); }
      c.fillStyle = 'rgba(255,255,255,.05)'; for (let i = 0; i < 6; i++) { c.beginPath(); c.ellipse(200 + i * 160, 500 + (i % 3) * 300, 220, 40, -.2, 0, TAU); c.fill(); }
      c.fillStyle = '#7a4f2c'; c.fillRect(-W, GROUND + 40, W * 3, 40); c.fillStyle = '#5c3a1e'; c.fillRect(-W, GROUND + 80, W * 3, H);
      return;
    }
    if (LOOK === 'podcast') {
      const g = c.createRadialGradient(540, 700, 80, 540, 800, 1100); g.addColorStop(0, '#2b3150'); g.addColorStop(1, '#0d0f18'); c.fillStyle = g; c.fillRect(-W, -H, W * 3, H * 3);
      // acoustic panels and a lit sign
      for (let i = 0; i < 4; i++) { c.fillStyle = i % 2 ? '#1f2338' : '#242a44'; c.fillRect(70 + i * 245, 260, 210, 520); }
      c.save(); c.shadowColor = '#f2b52a'; c.shadowBlur = 30; text(c, S.show || 'PODCAST', 540, 190, 64, '#f2b52a', null, 0, 800); c.restore();
      return;
    }
    const gray = LOOK === 'rubberhose';
    const col = (a, b) => gray ? b : a;
    if (OUTDOOR.includes(kind)) { place2d(c, kind, t, col); return; }
    const sky = { room: col('#f3e3c8', '#dcd5c6'), office: col('#dfe8ef', '#d9d6cc'), street: col('#cfe6f2', '#dad4c6'), park: col('#cfe9f5', '#ddd8ca'), night: col('#1b2447', '#3a3a3a'), plain: P }[kind] || P;
    c.fillStyle = sky; c.fillRect(-W, -H, W * 3, GROUND + H);
    const R = rng(hash(kind) + 7);
    if (kind === 'room') {
      c.fillStyle = col('#f7d9a8', '#cfc8b8'); c.fillRect(150, 380, 330, 420); c.lineWidth = 10; c.strokeStyle = INK; c.strokeRect(150, 380, 330, 420); line(c, 315, 380, 315, 800, 8); line(c, 150, 590, 480, 590, 8);
      c.fillStyle = col('#9ad0ef', '#bdb6a6'); c.fillRect(162, 392, 141, 186); c.fillRect(327, 392, 141, 186);
      c.beginPath(); c.rect(700, 450, 220, 160); fs(c, col('#ffffff', '#efe9dc'), 8); circle(c, 810, 530, 45); fs(c, col('#f2b52a', '#b7b0a0'), 6);
      // plant
      c.beginPath(); c.moveTo(860, GROUND); c.lineTo(840, GROUND - 120); c.lineTo(960, GROUND - 120); c.lineTo(940, GROUND); c.closePath(); fs(c, col('#c86b3c', '#8a8577'), 7);
      for (let i = 0; i < 5; i++) { c.beginPath(); c.ellipse(900 + (i - 2) * 30, GROUND - 200 - Math.abs(i - 2) * -20, 30, 80, (i - 2) * .35 + Math.sin(t * 1.3 + i) * .04, 0, TAU); fs(c, col('#3fa35b', '#6e6a5e'), 6); }
    } else if (kind === 'office') {
      for (let i = 0; i < 6; i++) line(c, 120, 300 + i * 40, 560, 300 + i * 40, 6, col('#b7c5d3', '#bdb6a6'));
      c.lineWidth = 9; c.strokeStyle = INK; c.strokeRect(110, 280, 460, 250);
      c.beginPath(); c.rect(620, 1050, 380, 40); fs(c, col('#b07a4a', '#8a8577'), 8); line(c, 650, 1090, 650, GROUND, 10); line(c, 970, 1090, 970, GROUND, 10);
      c.beginPath(); c.roundRect(700, 880, 220, 150, 10); fs(c, col('#2a2d38', '#3a3a3a'), 8); c.fillStyle = col('#9fd3ff', '#bdb6a6'); c.fillRect(714, 894, 192, 122); line(c, 810, 1030, 810, 1050, 10);
    } else if (kind === 'street') {
      for (let i = 0; i < 7; i++) { const bw = 140 + R() * 90, bh = 380 + R() * 420, x = -200 + i * 230; c.beginPath(); c.rect(x, GROUND - bh, bw, bh); fs(c, col(['#f1c4a4', '#c9d6e6', '#f3e3c8', '#d8c8ef'][i % 4], ['#cfc8b8', '#bdb6a6'][i % 2]), 7); for (let w = 0; w < 4; w++) for (let h2 = 0; h2 < Math.floor(bh / 110); h2++) { c.fillStyle = col('#fff6d8', '#e6e0d2'); c.fillRect(x + 18 + w * (bw - 36) / 4, GROUND - bh + 30 + h2 * 100, (bw - 60) / 4, 50); } }
    } else if (kind === 'park') {
      for (let i = 0; i < 3; i++) { const cx = (200 + i * 380 + t * 8) % 1400 - 100; c.beginPath(); for (const [bx, by, br] of [[-70, 0, 50], [-20, -30, 65], [40, -10, 55], [85, 10, 40]]) { c.moveTo(cx + bx + br, 380 + i * 90 + by); c.arc(cx + bx, 380 + i * 90 + by, br, 0, TAU); } fs(c, '#ffffff', 0); }
      c.beginPath(); c.moveTo(-W, GROUND - 120); c.quadraticCurveTo(300, GROUND - 420, 700, GROUND - 160); c.quadraticCurveTo(1000, GROUND - 330, W * 2, GROUND - 120); c.lineTo(W * 2, GROUND); c.lineTo(-W, GROUND); fs(c, col('#9ed39a', '#bfb9aa'), 0);
      c.beginPath(); c.rect(150, GROUND - 300, 40, 300); fs(c, col('#8a5a3a', '#6e6a5e'), 7); circle(c, 170, GROUND - 360, 130); fs(c, col('#3fa35b', '#8a8577'), 8);
    } else if (kind === 'night') {
      const R2 = rng(5); c.fillStyle = '#fff'; for (let i = 0; i < 60; i++) { const tw = .5 + .5 * Math.sin(t * 3 + i); c.globalAlpha = .4 + .6 * tw; c.fillRect(R2() * W, R2() * 900, 4, 4); } c.globalAlpha = 1;
      circle(c, 820, 330, 90); fs(c, '#fff3c4', 0);
    }
    // ground
    c.fillStyle = { room: col('#d9b48c', '#bfb8a8'), office: col('#c9ced8', '#bfb8a8'), street: col('#9aa0ab', '#a9a294'), park: col('#7cc27a', '#b3ad9e'), night: col('#20283d', '#2a2a2a'), plain: col('#efe7d6', '#e4ddcd') }[kind] || '#efe7d6';
    c.fillRect(-W, GROUND, W * 3, H); line(c, -W, GROUND, W * 2, GROUND, 8, INK);
  }

  // ---------- places the story happens in (ISSUE-227): forest, snow, mountain, river, cave, beach, field ----------
  // each shot may also say its time of day ("time": day | sunset | night), so the picture follows the words
  const OUTDOOR = ['forest', 'snow', 'mountain', 'river', 'cave', 'beach', 'field', 'hill'];
  let TIME = 'day';
  function skyOf(col) {
    if (TIME === 'night') return [col('#0f1733', '#2a2a2a'), col('#26335e', '#3d3d3d')];
    if (TIME === 'sunset') return [col('#3d3a7a', '#5a5a5a'), col('#f59a5b', '#b0aaa0')];
    return [col('#7fc3ef', '#cfc9bb'), col('#d9f0fb', '#e6e1d4')];
  }
  function pine(c, x, base, h, fill, snow) {
    c.beginPath(); c.rect(x - h * .05, base - h * .25, h * .1, h * .25); fs(c, '#6b4a2b', 6);
    for (let i = 0; i < 3; i++) {
      const w = h * (.42 - i * .1), y = base - h * (.2 + i * .25);
      c.beginPath(); c.moveTo(x - w, y); c.lineTo(x, y - h * .38); c.lineTo(x + w, y); c.closePath(); fs(c, fill, 6);
      if (snow) { c.beginPath(); c.moveTo(x - w * .45, y - h * .22); c.lineTo(x, y - h * .38); c.lineTo(x + w * .45, y - h * .22); c.closePath(); fs(c, '#ffffff', 0); }
    }
  }
  function place2d(c, kind, t, col) {
    const [top, low] = skyOf(col), night = TIME === 'night', R = rng(hash(kind) + 11);
    const g = c.createLinearGradient(0, -200, 0, GROUND); g.addColorStop(0, top); g.addColorStop(1, low);
    c.fillStyle = g; c.fillRect(-W, -H, W * 3, GROUND + H);
    if (kind !== 'cave') {
      if (night) { const R2 = rng(5); c.fillStyle = '#fff'; for (let i = 0; i < 70; i++) { c.globalAlpha = .4 + .6 * (.5 + .5 * Math.sin(t * 3 + i)); c.fillRect(R2() * W, R2() * 800, 4, 4); } c.globalAlpha = 1; circle(c, 820, 330, 80); fs(c, '#fff3c4', 0); }
      else if (TIME === 'sunset') { circle(c, 300, GROUND - 380, 120); fs(c, col('#ffcf6b', '#d8d2c4'), 0); }
      else { circle(c, 850, 300, 75); fs(c, col('#fff2a8', '#ece6d8'), 0); }
    }
    const dim = (hex) => night ? shade(hex, .45) : TIME === 'sunset' ? shade(hex, .8) : hex;
    let ground = col('#7cc27a', '#b3ad9e');
    if (kind === 'forest' || kind === 'snow') {
      const snow = kind === 'snow';
      for (let i = 0; i < 9; i++) pine(c, -60 + i * 150 + R() * 60, GROUND - 160 - R() * 40, 300 + R() * 120, dim(col(snow ? '#5f8f7a' : '#3f7d4e', '#8a8577')), snow);
      for (let i = 0; i < 5; i++) pine(c, -40 + i * 280 + R() * 80, GROUND + 10, 520 + R() * 180, dim(col(snow ? '#4c7d66' : '#2f6b3e', '#6e6a5e')), snow);
      ground = snow ? dim(col('#f4f7fb', '#efe9dc')) : dim(col('#5f9a4f', '#a9a294'));
      if (snow) { c.fillStyle = 'rgba(255,255,255,.85)'; const R3 = rng(77); for (let i = 0; i < 90; i++) { const x = (R3() * W + Math.sin(t + i) * 30), y = (R3() * GROUND + t * 120 * (.5 + R3())) % GROUND; c.beginPath(); c.arc(x, y, 3 + R3() * 4, 0, TAU); c.fill(); } }
    } else if (kind === 'mountain') {
      const peak = (x, w, h, fill) => { c.beginPath(); c.moveTo(x - w, GROUND - 60); c.lineTo(x, GROUND - 60 - h); c.lineTo(x + w, GROUND - 60); c.closePath(); fs(c, fill, 7); c.beginPath(); c.moveTo(x - w * .25, GROUND - 60 - h * .75); c.lineTo(x, GROUND - 60 - h); c.lineTo(x + w * .25, GROUND - 60 - h * .75); c.lineTo(x + w * .08, GROUND - 60 - h * .68); c.lineTo(x - w * .1, GROUND - 60 - h * .72); c.closePath(); fs(c, '#ffffff', 0); };
      peak(200, 420, 820, dim(col('#7c8aa6', '#9a9486'))); peak(760, 480, 980, dim(col('#6a7894', '#8a8577'))); peak(1100, 320, 600, dim(col('#8796b0', '#a9a294')));
      // a rocky ledge to stand on
      c.beginPath(); c.moveTo(-W, GROUND - 40); for (let x = -W; x <= W * 2; x += 90) c.lineTo(x, GROUND - 40 - R() * 30); c.lineTo(W * 2, GROUND); c.lineTo(-W, GROUND); fs(c, dim(col('#8d8f94', '#a9a294')), 6);
      ground = dim(col('#7d7f84', '#a9a294'));
    } else if (kind === 'river') {
      for (let i = 0; i < 6; i++) { c.beginPath(); c.arc(-80 + i * 230, GROUND - 330, 150 + R() * 60, Math.PI, 0); fs(c, dim(col('#4f9a55', '#8a8577')), 6); }
      c.fillStyle = dim(col('#3d8fd6', '#a9a294')); c.fillRect(-W, GROUND - 260, W * 3, 200);
      c.strokeStyle = 'rgba(255,255,255,.6)'; c.lineWidth = 6; for (let i = 0; i < 10; i++) { const y = GROUND - 240 + (i % 4) * 48, x = ((i * 170 + t * 90) % 1300) - 120; c.beginPath(); c.moveTo(x, y); c.quadraticCurveTo(x + 40, y - 12, x + 80, y); c.stroke(); }
      for (let i = 0; i < 9; i++) line(c, 40 + i * 120, GROUND - 40, 30 + i * 120 + Math.sin(t * 2 + i) * 8, GROUND - 130, 7, dim(col('#5d8a3a', '#6e6a5e')));
      ground = dim(col('#7cae5a', '#b3ad9e'));
    } else if (kind === 'cave') {
      c.fillStyle = col('#1d1a22', '#2a2a2a'); c.fillRect(-W, -H, W * 3, H * 3);
      const glow = c.createRadialGradient(540, GROUND - 300, 40, 540, GROUND - 300, 700); glow.addColorStop(0, col('rgba(255,170,80,.55)', 'rgba(220,220,220,.4)')); glow.addColorStop(1, 'rgba(0,0,0,0)'); c.fillStyle = glow; c.fillRect(-W, -H, W * 3, H * 3);
      for (let i = 0; i < 9; i++) { const x = -40 + i * 140 + R() * 40, h = 120 + R() * 220; c.beginPath(); c.moveTo(x - 50, 0); c.lineTo(x, h); c.lineTo(x + 50, 0); c.closePath(); fs(c, col('#3a3340', '#444444'), 6); }
      c.beginPath(); c.moveTo(-W, 0); c.quadraticCurveTo(-60, 900, -W, GROUND); c.lineTo(-W, 0); fs(c, col('#2c2631', '#3a3a3a'), 6);
      c.beginPath(); c.moveTo(W * 2, 0); c.quadraticCurveTo(1140, 900, W * 2, GROUND); fs(c, col('#2c2631', '#3a3a3a'), 6);
      ground = col('#3a3340', '#4a4a4a');
    } else if (kind === 'beach') {
      c.fillStyle = dim(col('#2f8fd0', '#a9a294')); c.fillRect(-W, GROUND - 420, W * 3, 330);
      c.strokeStyle = 'rgba(255,255,255,.75)'; c.lineWidth = 7; for (let i = 0; i < 4; i++) { const y = GROUND - 100 - i * 6, x0 = ((t * 60 + i * 300) % 1400) - 200; c.beginPath(); c.moveTo(x0, y); c.quadraticCurveTo(x0 + 150, y - 25, x0 + 300, y); c.stroke(); }
      c.beginPath(); c.moveTo(900, GROUND); c.quadraticCurveTo(880, GROUND - 260, 940, GROUND - 480); c.lineWidth = 26; c.strokeStyle = '#8a5a3a'; c.stroke();
      for (let i = 0; i < 6; i++) { c.save(); c.translate(940, GROUND - 480); c.rotate(-2.6 + i * .55 + Math.sin(t * 1.5 + i) * .05); c.beginPath(); c.ellipse(90, 0, 100, 22, 0, 0, TAU); fs(c, dim(col('#3fa35b', '#8a8577')), 5); c.restore(); }
      ground = dim(col('#efd9a0', '#e4ddcd'));
    } else if (kind === 'field') {
      c.beginPath(); c.moveTo(-W, GROUND - 260); c.quadraticCurveTo(400, GROUND - 420, 900, GROUND - 280); c.quadraticCurveTo(1100, GROUND - 330, W * 2, GROUND - 260); c.lineTo(W * 2, GROUND); c.lineTo(-W, GROUND); fs(c, dim(col('#8fc06a', '#b3ad9e')), 0);
      for (let r = 0; r < 6; r++) { c.fillStyle = dim(col(r % 2 ? '#a8d66b' : '#7fb84f', '#bfb9aa')); c.fillRect(-W, GROUND - 230 + r * 38, W * 3, 26); }
      // ISSUE-243: no house of its own (it showed up in every field shot, story or not): only bushes far away
      for (const [bx, br] of [[120, 34], [170, 26], [700, 30], [940, 38], [985, 26]]) { circle(c, bx, GROUND - 262, br); fs(c, dim(col('#6aa64a', '#a9a394')), 0); }
      ground = dim(col('#9ccf6a', '#b3ad9e'));
    } else if (kind === 'hill') {
      // ISSUE-238: a hill to climb: far hills, then the slope itself rising to the right to a flat top;
      // people and things on it stand on the slope (groundAt), so a flag at the top is on the top
      c.beginPath(); c.moveTo(-W, GROUND - 300); c.quadraticCurveTo(200, GROUND - 520, 520, GROUND - 380); c.quadraticCurveTo(800, GROUND - 600, W * 2, GROUND - 420); c.lineTo(W * 2, GROUND); c.lineTo(-W, GROUND); fs(c, dim(col('#a7cf86', '#c4beb0')), 0);
      const hc = dim(col('#7fbf5a', '#b3ad9e'));
      c.beginPath(); c.moveTo(-W, GROUND); for (let x = -W; x <= W * 2; x += 30) c.lineTo(x, groundAt('hill', x)); c.lineTo(W * 2, GROUND + H); c.lineTo(-W, GROUND + H); c.closePath(); fs(c, hc, 0);
      c.beginPath(); for (let x = -W; x <= W * 2; x += 30) c.lineTo(x, groundAt('hill', x)); c.lineWidth = 8; c.strokeStyle = INK; c.stroke();
      // a worn path up the slope and tufts of grass
      c.beginPath(); for (let x = 0; x <= W; x += 30) c.lineTo(x, groundAt('hill', x) + 40); c.lineWidth = 34; c.strokeStyle = dim(col('#d9c08a', '#cfc8b8')); c.stroke();
      const R4 = rng(41); for (let i = 0; i < 26; i++) { const x = R4() * W * 1.2 - 60, y = groundAt('hill', x) + 70 + R4() * 300; for (const a of [-.4, 0, .4]) line(c, x, y, x + Math.sin(a) * 24, y - 30, 5, dim(col('#5f9a3f', '#8a8577'))); }
      return;
    }
    c.fillStyle = ground; c.fillRect(-W, GROUND, W * 3, H); line(c, -W, GROUND, W * 2, GROUND, 8, INK);
  }
  function shade(hex, k) { const n = parseInt(String(hex).slice(1), 16); const f = v => Math.max(0, Math.min(255, Math.round(v * k))); return `rgb(${f(n >> 16 & 255)},${f(n >> 8 & 255)},${f(n & 255)})`; }

  // ---------- one shot ----------
  function actorState(s, a, lt, t, k) {
    const ch = who(a.id), shot = s;
    const prev = shots[s.i - 1];
    const pa = prev && prev.actors.find(x => x.id === a.id);
    const pose = poseOf(a.pose || (shot.say && shot.say.who === a.id ? 'talk' : 'idle'));
    let P = pose;
    if (pa && lt < .35) { const q = backOut(clamp(lt / .35)); const from = poseOf(pa.pose || 'idle'); P = blendPose(from, pose, q); }
    if (a.then && lt > (+a.then.at || s.dur / 2)) { const q = backOut(clamp((lt - (+a.then.at || s.dur / 2)) / .3)); P = blendPose(pose, poseOf(a.then.pose), q); }
    const face = { ...(FACES[a.face || autoFace(shot, a, ch)] || FACES.normal) };
    if (a.then && a.then.face && lt > (+a.then.at || s.dur / 2)) Object.assign(face, FACES[a.then.face] || {});
    // blink every ~3.5 s, a different moment per person
    const bp = (t + ch.idx * 1.37) % 3.5; face.blink = bp < .14 ? Math.sin(bp / .14 * Math.PI) : 0;
    // talking: the mouth opens with the voice's loudness (ISSUE-260: env, 12 a second), else an uneven guess
    const talking = shot.say && shot.say.who === a.id && lt > LEAD && lt < LEAD + typeDur(shot) + .4;
    const env = shot.voice && shot.voice.of === 'say' && Array.isArray(shot.voice.env) && shot.voice.env.length ? shot.voice.env : null;
    if (talking && env) { const v = +env[clamp(Math.floor((lt - LEAD) * 12), 0, env.length - 1)] || 0; if (v > .28) { face.mouth = 'o'; face.open = .45 + v * .9; } }
    else if (talking) { const v = .22 + .34 * Math.abs(Math.sin(t * 10) * Math.sin(t * 3.7 + 1)); if (v > .36) { face.mouth = 'o'; face.open = v * 2; } }
    // ISSUE-241: a body state that shows what happened (full belly, worn out, scared, proud) and a sign above the head;
    // both can change on a word with then: {on, body, emote}
    const thenOn = a.then && lt > (+a.then.at || s.dur / 2);
    const body = (thenOn && a.then.body) || a.body || null;
    let emote = (thenOn && a.then.emote) || a.emote || null;
    if (!emote && body === 'tired') emote = 'sweat';
    if (!emote && body === 'scared') emote = 'sweat';
    if (!emote && body === 'full') emote = 'burp';
    const curPose = (thenOn && a.then.pose) || a.pose || null;
    const eating = curPose === 'eat';
    const slow = body === 'full' || body === 'tired' ? .55 : 1;
    // people chew too
    if (eating && !ch.species) { face.mouth = Math.sin(t * 8) > 0 ? 'o' : 'flat'; face.open = .7; }
    let x = a.x * W, legs = P.legs, arms = P.arms, bob = Math.sin(t * TAU / 3.2 + ch.idx) * .006, lean = P.lean;
    const walking = a.to != null && Math.abs(a.to - a.x) > .01;
    // ISSUE-245: a dash (dash: true, or someone running far in a shot with a dust puff): a crouch to wind up, then gone
    // in half a second with speed lines and dust — not an even glide across the whole shot. Heading off the side,
    // they leave the frame, and the camera stays where they started
    const isDash = walking && (a.dash || ((s.fx === 'puff' || a.pose === 'run') && Math.abs(a.to - a.x) > .3));
    let dashing = 0, crouch = 0;
    if (isDash) {
      const go = s.fxAt != null ? s.fxAt : s.dur * .3, end = a.to > .85 ? a.to + .6 : a.to < .15 ? a.to - .6 : a.to;
      crouch = clamp(inv(go - .35, go, lt)) * (lt < go ? 1 : 0);
      const q = clamp((lt - go) / .55);
      x = lerp(a.x, end, q * q) * W;
      dashing = q > 0 && q < 1 ? 1 : 0;
    } else if (walking) {
      const q = clamp(inv(.1, .85, lt / s.dur)); x = lerp(a.x, a.to, ease(q)) * W;
      // ISSUE-273 (R013 walk cycle): a stride, seen in the figure's own frame where forward is +x (flip turns it): both
      // thighs take the same angle θ so the feet scissor (one ahead, one behind), the leg swinging forward bends its knee
      // and the planted one stays straight; the arms swing against the legs. The phase comes from how far the body
      // has gone, one cycle per two steps of 2 × 0.31 × sin(0.55) body heights, so a planted foot stays put on the
      // ground instead of sliding (the old cycle ran on the clock, both legs swinging the same way)
      const A = .55, cyc = 4 * .31 * Math.sin(A) * (+a.size || 1) * FIG * (s.fit || 1) * natOf(ch) * (1 - (a._lane || 0) * .1);
      // a triangle wave, so the planted foot goes back at exactly the body's speed (a sine ran it 34% too fast mid-step)
      // the swinging leg's shin trails behind its knee by more than the thigh leans (|thigh + knee| > |thigh|), so its
      // foot clears the ground; the hips drop as the legs spread so the planted foot stays on the ground (R014-like
      // ground contact, no foot through the floor)
      const gait = ph => {
        const u = (2 / Math.PI) * Math.asin(Math.sin(ph)), th = Math.asin(Math.sin(A) * u), bob = .31 * (1 - Math.cos(th));
        const X = .31 * Math.sin(A), up = Math.cos(ph) > 0;
        // the swinging foot travels from where it left the ground to where it lands, lifted on an arc (IK, knee forward)
        const swing = (side, p) => { const k = p * .5 + ease(p) * .5; return ik(side, side * .055, -.3, side * .055 + X * (2 * k - 1), .01 - bob - .07 * Math.sin(p * Math.PI), .155, .155, side); };
        const R = up ? swing(1, (u + 1) / 2) : [th, 0], L = up ? [th, 0] : swing(-1, (1 - u) / 2);
        return { legs: { L, R }, arms: { L: [.2 - Math.sin(ph) * .45, -.3], R: [.2 - Math.sin(ph) * .45, -.3] }, bob };
      };
      const phAt = xx => Math.abs(xx - a.x * W) / Math.max(1, cyc) * TAU;
      if (q > 0 && q < 1) { const ph = phAt(x), g = gait(ph); legs = g.legs; arms = g.arms; bob = g.bob; lean = .06 * Math.sign(a.to - a.x); }
      else if (q >= 1) {
        // ISSUE-260: arriving, the legs and arms settle into the pose with a little overshoot, not in one frame
        const te = .85 * s.dur, k = clamp((lt - te) / .3);
        if (k < 1) { const g = gait(phAt(a.to * W)), b = backOut(k); legs = mixLimbs(g.legs, legs, b); arms = mixLimbs(g.arms, arms, b); lean = .06 * Math.sign(a.to - a.x) * (1 - b); }
      }
    }
    if (dashing) { const ph = t * 18; legs = { L: [Math.sin(ph) * .9 + .1, -Math.max(0, Math.sin(ph + 1)) * 1.1], R: [Math.sin(ph + Math.PI) * .9 + .1, -Math.max(0, Math.sin(ph + Math.PI + 1)) * 1.1] }; arms = { L: [Math.sin(ph + Math.PI) * .9 + .3, -1.2], R: [Math.sin(ph) * .9 + .3, -1.2] }; lean = .16 * Math.sign(a.to - a.x); }
    if (crouch) { lean = -.08 * Math.sign(a.to - a.x) * crouch; bob += .03 * crouch; }
    if ((a.pose === 'wave') && !walking) arms = { ...arms, R: [2.5 + Math.sin(t * 9) * .25, .4 + Math.sin(t * 9) * .3] };
    if ((a.pose === 'talk' || (!a.pose && talking)) && !walking) arms = { ...arms, R: [1.0 + Math.sin(t * 5) * .15, -1.0 + Math.sin(t * 4.3) * .25] };
    let jumpSq = 1;
    if (a.pose === 'cheer' || a.pose === 'jump') {
      const hu = Math.abs(Math.sin(t * 6)); bob -= hu * .06;
      // ISSUE-260: squash on the ground, stretch on the way up and down (the width follows: the body keeps its size)
      jumpSq = hu < .2 ? 1 - .14 * (1 - hu / .2) : 1 + .07 * Math.abs(Math.cos(t * 6));
    }
    if (body === 'proud') lean -= .04;
    if (body === 'tired' || body === 'full') bob += Math.sin(t * 3) * .006;   // heavy breathing
    if (body === 'scared') x += Math.sin(t * 70) * 1.6;                       // trembling
    if (a.pose === 'shock' && lt < .5) bob -= Math.sin(lt / .5 * Math.PI) * .05;
    // facing: toward the other person, or the way they walk
    let flip = a.face_dir === 'left' ? -1 : a.face_dir === 'right' ? 1 : (walking ? Math.sign(a.to - a.x) || 1 : (a.x > .5 ? -1 : 1));
    if (s.actors.length === 1 && !walking && !a.face_dir) flip = 1;
    // a little line boil (hand drawn): the joints shift a hair every 4 frames
    const f = Math.floor(t * FPS / 4), R = rng(hash(a.id) + f * 31);
    const jit = v => Array.isArray(v) ? [v[0] + (R() - .5) * .03, v[1] + (R() - .5) * .03] : v;
    const lane = a._lane || 0;
    // ISSUE-260: arriving out of a blur, or leaving into one
    let fade = 1, blur = 0;
    if (a.enter) { const k = easeOut(clamp(lt / .35)); fade = .4 + .6 * k; blur = 14 * (1 - k); }
    if (a.exit) { const at = typeof a.exit === 'string' ? (wordTime(s, a.exit) ?? s.dur - .45) : s.dur - .45, k = easeIn(clamp((lt - at) / .45)); fade *= 1 - k; blur = Math.max(blur, 14 * k); }
    return { fade, blur, x, y: groundAt(s.bg, x) + (a.y != null ? (+a.y - .5) * 200 : 0) - lane * 85, lane, dash: dashing, crouch, camX: isDash ? a.x * W : null, rot: slopeAt(s.bg, x) * .45, s: (+a.size || 1) * FIG * (s.fit || 1) * natOf(ch) * (1 - lane * .1), nat: natOf(ch), flip, ch, face, arms: { L: jit(arms.L), R: jit(arms.R) }, legs: { L: jit(legs.L), R: jit(legs.R) }, tilt: P.tilt + Math.sin(t * 1.7 + ch.idx) * .02 + (body === 'proud' ? -.12 : body === 'tired' ? .15 : 0), lean, squash: P.squash * jumpSq * (body === 'scared' ? .92 : 1) * (1 - crouch * .14), bob, t, body, emote, eat: eating, emoteAt: thenOn && a.then.emote ? (+a.then.at || s.dur / 2) : 0, lt, noLegs: LOOK === 'podcast', pose: a.pose || (talking ? 'talk' : 'idle'), walking: isDash ? !!dashing : walking && lt / s.dur > .1 && lt / s.dur < .85, faceName: a.then && a.then.face && lt > (+a.then.at || s.dur / 2) ? a.then.face : (a.face || autoFace(shot, a, ch)) };
  }
  // ISSUE-243: the feeling the words give a character who was given no face: what the character says, or the part of
  // the narration about them (from their name to the next character's name)
  const FEEL_WORDS = [['laugh', ['หัวเราะ', 'ฮ่า', 'ขำ', 'ขบขัน']], ['smug', ['เยาะ', 'อวด', 'โอ้อวด', 'ท้า', 'ช้าเป็นเต่า', 'ดูถูก']], ['shock', ['ตกใจ', 'สะดุ้ง', 'หา!', 'อะไรนะ', 'ไม่จริง', 'ได้ยังไง']],
    ['scared', ['กลัว', 'ตัวสั่น', 'หวาด']], ['angry', ['โกรธ', 'โมโห', 'ฉุน']], ['cry', ['ร้องไห้', 'น้ำตา']], ['sad', ['เศร้า', 'เสียใจ', 'ผิดหวัง', 'แพ้']],
    ['tired', ['เหนื่อย', 'หอบ', 'ง่วง', 'หลับ', 'อิ่ม', 'ท้องตึง', 'วิ่งไม่ไหว', 'วิ่งไม่ออก']], ['think', ['คิด', 'สงสัย', 'นับ']], ['love', ['รัก', 'ชอบ']],
    ['happy', ['ดีใจ', 'เย้', 'ชนะ', 'สำเร็จ', 'ยิ้ม', 'สนุก', 'อร่อย', 'ได้สิ']]];
  function autoFace(shot, a, ch) {
    let text = '';
    if (shot.say && shot.say.who === a.id) text = String(shot.say.text || '');
    else {
      const all = [shot.narrate, shot.see].filter(Boolean).join(' '), at = all.indexOf(ch.name);
      if (at < 0) return null;
      const others = Object.values(cast).filter(o => o !== ch && o.name).map(o => all.indexOf(o.name, at + 1)).filter(i => i > at);
      text = all.slice(at, others.length ? Math.min(...others) : undefined);
    }
    for (const [f, ws] of FEEL_WORDS) if (ws.some(w => text.includes(w))) return f;
    return /!/.test(text) && shot.say && shot.say.who === a.id ? 'happy' : null;
  }
  const mixLimbs = (u, v, q) => { const m = (x, y) => (Array.isArray(x) && Array.isArray(y)) ? [lerp(x[0], y[0], q), lerp(x[1], y[1], q)] : q < .5 ? x : y; return { L: m(u.L, v.L), R: m(u.R, v.R) }; };
  function blendPose(a, b, q) {
    const mix = (u, v) => (Array.isArray(u) && Array.isArray(v)) ? [lerp(u[0], v[0], q), lerp(u[1], v[1], q)] : q < .5 ? u : v;
    return { arms: { L: mix(a.arms.L, b.arms.L), R: mix(a.arms.R, b.arms.R) }, legs: { L: mix(a.legs.L, b.legs.L), R: mix(a.legs.R, b.legs.R) }, tilt: lerp(a.tilt, b.tilt, q), lean: lerp(a.lean, b.lean, q), squash: lerp(a.squash, b.squash, q) };
  }
  const typeDur = s => s.say && s.say.text ? (s.voice && s.voice.of === 'say' ? +s.voice.dur : Math.min(graphemes(String(s.say.text)).length * .035, s.dur * .6)) : 0;
  // how much of the spoken text has been said at this moment (0..1), from the voice's word times
  function saidPart(s, lt) {
    const v = s.voice, t = lt - LEAD; if (!v || !v.len) return null;
    if (t >= v.dur) return 1; if (t < 0) return 0;
    let n = 0; for (const m of v.marks) if (m[0] <= t) n = m[1];
    if (!v.marks.length) n = v.len * t / v.dur;
    return clamp(n / v.len);
  }

  // the box a body takes in the world: from the feet to the top of the head (ears and horns too)
  function boxOf(st) {
    const k = st.ch.species ? SPECIES[st.ch.species].bulk : 0;
    const hw = (st.ch.species ? (SPECIES[st.ch.species].upright ? .5 : .56 * k + .51) : .46) * st.s / 2, top = st.s * (st.ch.species ? .95 : 1.0);
    return { l: st.x - hw, r: st.x + hw, t: st.y - top, b: st.y + 10 };
  }
  function boxAll(list) {
    const bs = list.map(boxOf);
    return { l: Math.min(...bs.map(b => b.l)), r: Math.max(...bs.map(b => b.r)), t: Math.min(...bs.map(b => b.t)), b: Math.max(...bs.map(b => b.b)) };
  }
  // frame a box: as big as fits (between zmin and zmax), its middle at screen height `atY`
  function frameBox(bx, zmin, zmax, atY) {
    const bw = bx.r - bx.l + 80, bh = bx.b - bx.t + 60;
    const fit = Math.min(W * .94 / bw, H * .5 / bh);
    const z = Math.min(clamp(fit, zmin, zmax), fit);   // never zoom in so far that the box is cut
    return { z, cx: (bx.l + bx.r) / 2, cy: (bx.t + bx.b) / 2 - (atY - H / 2) / z };
  }
  function camera(s, lt, states) {
    states = states.map(st => st.camX != null ? { ...st, x: st.camX, y: groundAt(s.bg, st.camX) - (st.lane || 0) * 85 } : st);
    const kind = s.camK || s.cam || 'wide';
    let z = 1, cx = 540, cy = 960;
    const speaker = states.find(x => s.say && x.ch.id === s.say.who) || states[0];
    const other = states.find(x => x !== speaker);
    const midX = states.length ? states.reduce((a, b) => a + b.x, 0) / states.length : 540;
    let fr = null;
    // the things in the shot that matter (ISSUE-234) are framed with the people
    // landmarks (a big tree, a house) set the place but are not what the shot is about
    const keyProps = (Array.isArray(s.props) ? s.props : []).filter(p => !p.hold && !(['tree', 'house'].includes(p.icon) && !p.front) && (p.front || p.fill != null || p.stack || p.count || p.then || p.glow || s.props.length <= 3));
    const withProps = b => keyProps.reduce((a, p) => { const ps = propPos(p, s), x = ps.x, y = ps.y, r = ps.r * .65; return { l: Math.min(a.l, x - r), r: Math.max(a.r, x + r), t: Math.min(a.t, y - r), b: Math.max(a.b, y + r) }; }, b);
    if (LOOK === 'podcast') { z = kind === 'close' ? 1.15 : 1.0; cx = kind === 'close' && speaker ? lerp(540, speaker.x, .6) : 540; cy = 960; }
    else if (!states.length) { z = 1; cx = 540; cy = 1000; }
    else if (kind === 'med') fr = frameBox(withProps(boxAll(states)), 1.05, 1.6, 1130);
    else if (kind === 'two' && other) fr = frameBox(boxAll([speaker, other]), 1.1, 1.75, 1120);
    else if (kind === 'close' || kind === 'ots') {
      // the face fills the middle of the frame, never cut: the head and shoulders of the one who matters
      const st = speaker, b = boxOf(st), bk = st.ch.species ? SPECIES[st.ch.species].bulk : 0, hx = st.x + (st.flip || 1) * st.s * (.3 * bk + .06);
      // an animal's head sits out in front of its body (drawBeast: fx + .14k); a person's is over the shoulders
      const head = st.ch.species ? { l: hx - st.s * .36, r: hx + st.s * .36, t: b.t, b: st.y - st.s * .22 } : { l: st.x - st.s * .3, r: st.x + st.s * .3, t: b.t, b: st.y - st.s * .42 };
      fr = frameBox(head, kind === 'ots' ? 1.5 : 1.7, kind === 'ots' ? 2.1 : 2.6, kind === 'ots' ? 1000 : 1060);
      if (kind === 'ots' && other) fr.cx += Math.sign(other.x - st.x || 1) * W * .07 / fr.z;
    } else if (kind === 'prop') {
      // the thing being acted on: a held thing at the hand, else the first thing on the floor or in the air
      // ISSUE-244: the thing the shot is about (it changes, counts, fills — not a house or tree that sets the place),
      // where it really stands (on a hill it is up the slope, not at its old height), with the one acting on it
      const list = Array.isArray(s.props) ? s.props : [];
      const p = list.find(p => p.hold) || list.find(p => p.then || p.fill != null || p.count || p.stack) || list.find(p => !['house', 'tree'].includes(p.icon)) || list[0];
      const holder = p && p.hold ? states.find(x => x.ch.id === p.hold) : null;
      if (holder) {
        const px = holder.x + (holder.flip || 1) * holder.s * .3, py = holder.y - holder.s * .55;
        fr = { z: 2.3, cx: px, cy: py - (1050 - H / 2) / 2.3 };
      } else if (p) {
        const ps = propPos(p, s), pb = { l: ps.x - ps.r, r: ps.x + ps.r, t: ps.y - ps.r, b: ps.y + ps.r };
        const near = states.slice().sort((a, b) => Math.abs(a.x - ps.x) - Math.abs(b.x - ps.x))[0];
        const bx = near ? boxAll([near]) : pb;
        fr = frameBox({ l: Math.min(pb.l, bx.l), r: Math.max(pb.r, bx.r), t: Math.min(pb.t, bx.t), b: Math.max(pb.b, bx.b) }, 1.2, 2.3, 900);   // above the captions
      } else fr = frameBox(boxAll(states), 1.2, 2.0, 1060);
    } else if (kind === 'low') {
      // a low camera: the ground near the bottom of the frame, the figures tall against the sky
      const bx = withProps(boxAll(states)); fr = frameBox(bx, 1.05, 1.35, 1120);   // ISSUE-245: feet above the caption bar
    } else if (kind === 'push') {
      const q = ease(clamp(lt / s.dur)), end = frameBox(boxAll([speaker]), 1.3, 1.7, 1100);
      z = lerp(1, end.z, q); cx = lerp(540, end.cx, q); cy = lerp(1000, end.cy, q);
    } else { z = 1; cx = 540; cy = 960 + 40; }
    if (fr) { z = fr.z; cx = fr.cx; cy = fr.cy; }
    z *= 1 + .06 * (1 - Math.exp(-lt / 4));              // ISSUE-260: a slow creep while the shot lasts (≈1.5%/s, easing to 6%)
    // ISSUE-273 (R023 motivated move): the reveal pushes in 10% as it happens — a move with a reason, once a film
    if (s.revealAt != null && lt > s.revealAt) z *= 1 + .1 * ease(clamp((lt - s.revealAt) / .7));
    z *= 1 + .06 * (1 - easeOut(clamp(lt / .3)));        // a punch on the cut
    const [dx, dy] = shake(lt + s.i * 3, 3, s.i);        // a hand-held drift
    let sx = 0, sy = 0;
    if (s.fx === 'shake' || s.fx === 'burst' || s.big) { const k = Math.exp(-14 * Math.max(0, lt - .15)); [sx, sy] = shake(lt * 3, 16 * k, 2); }
    // keep the camera inside the stage
    const half = W / 2 / z, halfH = H / 2 / z;
    cx = clamp(cx, half - 80, W - half + 80); cy = clamp(cy, halfH - 200, H - halfH + (kind === 'prop' ? 420 : 120));   // a close look at a thing on the ground may look lower (ISSUE-244)
    return { z, cx: cx + dx + sx, cy: cy + dy + sy };
  }
  // ---------- where the words go (ISSUE-226): caption on top, the big word under it, the bubble under both, the
  // narration at the bottom above the status bar — measured once per shot so nothing covers anything else
  function layout(c, s) {
    if (s._lay) return s._lay;
    c.save();
    let top = 260;
    let capN = 0;
    if (s.caption) { c.font = `800 82px ${FONT}`; capN = wrap(c, String(s.caption), 920).slice(0, 3).length; top = 300 + (capN - 1) * 50 + 55; }
    const bigY = s.caption ? top + 115 : 420;
    if (s.big) top = bigY + 100;
    let narTop = H;
    if (s.narrate) { c.font = `600 50px ${FONT}`; const n = wrap(c, String(s.narrate), 900).slice(0, 3).length, bh = n * 66 + 40; const by = Math.min(1600 - bh / 2, 1820 - bh); narTop = by; }
    c.restore();
    s._lay = { free: top + 25, bigY, narTop };
    return s._lay;
  }
  function bubble(c, s, lt, st) {
    if (!s.say || !s.say.text || !st) return;
    const full = String(s.say.text), g = graphemes(full);
    const k = s.voice && s.voice.of === 'say' ? saidPart(s, lt) : clamp((lt - .2) / Math.max(.01, typeDur(s)));
    const shown = g.slice(0, Math.ceil(g.length * k)).join('');
    const pop = backOut(clamp((lt - .12) / .25)); if (pop <= 0) return;
    c.save();
    c.font = `600 52px ${FONT}`;
    const lines = wrap(c, full, 760);
    const lh = 70, bw = Math.min(860, Math.max(...lines.map(l => c.measureText(l).width)) + 90), bh = lines.length * lh + 60;
    const lay = layout(c, s);
    let bx = clamp(st.hx - bw / 2, 50, W - 50 - bw), by = clamp(st.hy - bh - 70, 330, 1200);
    // never over the caption or the big word, never into the narration
    by = Math.max(by, lay.free);
    if (by + bh > lay.narTop - 30) by = Math.max(lay.free, lay.narTop - 30 - bh);
    c.translate(st.hx, by + bh); c.scale(pop, pop); c.translate(-st.hx, -(by + bh));
    const dark = LOOK === 'chalk' || LOOK === 'podcast' || LOOK === 'retro';
    c.beginPath(); c.roundRect(bx, by, bw, bh, 40);
    c.moveTo(clamp(st.hx - 24, bx + 40, bx + bw - 90), by + bh - 2); c.lineTo(st.hx, Math.min(st.hy - 20, by + bh + 70)); c.lineTo(clamp(st.hx + 30, bx + 70, bx + bw - 40), by + bh - 2);
    fs(c, dark ? 'rgba(10,12,18,.82)' : '#ffffff', 8, dark ? T.text : INK);
    c.fillStyle = dark ? T.text : INK; c.textAlign = 'left'; c.textBaseline = 'middle';
    // the typed part only, line by line
    let left = shown;
    lines.forEach((l, i) => { const part = left.slice(0, l.length); left = left.slice(l.length).replace(/^\s+/, ''); c.fillText(part, bx + 45, by + 30 + lh / 2 + i * lh); });
    if (LOOK !== 'podcast' && cast[s.say.who] && Object.keys(cast).length > 1) { c.font = `700 34px ${FONT}`; c.fillStyle = cast[s.say.who].col; c.fillText(cast[s.say.who].name, bx + 45, by - 26); }
    c.restore();
  }
  function caption(c, s, lt) {
    if (!s.caption) return;
    const k = backOut(clamp(lt / .28)); if (k <= 0) return;
    c.save(); c.font = `800 82px ${FONT}`;
    const lines = wrap(c, String(s.caption), 920).slice(0, 3);
    c.translate(540, 300); c.scale(.7 + .3 * k, .7 + .3 * k); c.globalAlpha = clamp(k);
    lines.forEach((l, i) => {
      const y = (i - (lines.length - 1) / 2) * 100;
      if (LOOK === 'chalk') text(c, l, 0, y, 82, T.accent, null, 0, 800);
      else text(c, l, 0, y, 82, '#ffffff', '#1d1a22', 16, 800);
    });
    c.restore();
  }
  function narrate(c, s, lt) {
    if (!s.narrate) return;
    const k = clamp(lt / .2); c.save(); c.globalAlpha = k; c.font = `600 50px ${FONT}`;
    const lines = wrap(c, String(s.narrate), 900).slice(0, 3);
    const bh = lines.length * 66 + 40, by = layout(c, s).narTop;
    c.beginPath(); c.roundRect(60, by, 960, bh, 24); c.fillStyle = 'rgba(15,15,20,.72)'; c.fill();
    const part = s.voice && s.voice.of === 'narrate' ? saidPart(s, lt) : null;
    if (part == null) lines.forEach((l, i) => text(c, l, 540, by + 20 + 33 + i * 66, 50, '#fff', null, 0, 600));
    else {
      // karaoke: the words already said light up as the voice reads them
      const full = String(s.narrate), said = Math.round(part * full.length); let cur = 0;
      c.textAlign = 'left'; c.textBaseline = 'middle';
      lines.forEach((l, i) => {
        const at = Math.max(cur, full.indexOf(l, cur)); cur = at + l.length;
        const n = clamp(said - at, 0, l.length), w = c.measureText(l).width, x = 540 - w / 2, y = by + 20 + 33 + i * 66;
        c.fillStyle = '#ffd84a'; c.fillText(l.slice(0, n), x, y);
        c.fillStyle = '#ffffff'; c.fillText(l.slice(n), x + c.measureText(l.slice(0, n)).width, y);
      });
    }
    c.restore();
  }
  function bigText(c, s, lt) {
    if (!s.big) return;
    const k = backOut(clamp((lt - .1) / .3)); if (k <= 0) return;
    let str = String(s.big);
    const m = str.match(/[\d,.]+/);
    if (m) { const n = parseFloat(m[0].replace(/,/g, '')); if (isFinite(n) && n > 0) { const q = easeOut(clamp((lt - .1) / .9)); const dec = (m[0].split('.')[1] || '').length; str = str.replace(m[0], (n * q).toLocaleString('en-US', { minimumFractionDigits: dec, maximumFractionDigits: dec })); } }
    c.save(); c.translate(540, layout(c, s).bigY); c.scale(k, k); c.rotate(-.04);
    if (s.fx === 'burst' && LOOK !== 'chalk') { c.beginPath(); const R = rng(9); for (let i = 0; i < 26; i++) { const a = i / 26 * TAU, rr = i % 2 ? 150 : 250 + R() * 60; c.lineTo(Math.cos(a) * rr * 1.6, Math.sin(a) * rr * .8); } c.closePath(); fs(c, '#ffd23a', 8); }
    text(c, str, 0, 0, 150, LOOK === 'chalk' ? T.accent : T.accent === '#141414' ? '#141414' : '#ffffff', LOOK === 'chalk' ? null : '#1d1a22', 22, 900);
    c.restore();
  }
  function board(c, s, lt) {
    // chalkboard: lines written left to right as if by hand, then circled
    const lines = Array.isArray(s.board) ? s.board : s.board ? [s.board] : [];
    const prev = shots[s.i - 1], had = prev && Array.isArray(prev.board) ? prev.board.map(String) : [];
    let n = 0;
    lines.slice(0, 5).forEach((l, i) => {
      const old = had.includes(String(l)); const st = old ? -1 : .3 + (n++) * .9;
      const k = old ? 1 : clamp((lt - st) / Math.max(.4, [...String(l)].length * .06));
      if (k <= 0) return;
      c.save(); c.font = `700 74px ${FONT}`; const w = c.measureText(String(l)).width;
      const x = 540 - w / 2, y = 620 + i * 120;
      c.beginPath(); c.rect(x - 10, y - 60, (w + 20) * k, 120); c.clip();
      text(c, String(l), 540, y, 74, i === lines.length - 1 && lines.length > 1 ? T.accent : T.ink, null, 0, 700);
      c.restore();
      if (i === lines.length - 1 && lines.length > 1) {
        const q = clamp((lt - st - 1) / .6); if (q > 0) { c.beginPath(); c.ellipse(540, y, w / 2 + 50, 70, -.03, -1.6, -1.6 + TAU * easeOut(q)); c.lineWidth = 7; c.strokeStyle = T.accent; c.lineCap = 'round'; c.stroke(); }
      }
    });
  }

  // ---------- compositing ----------
  const C = document.getElementById('c'); C.width = W; C.height = H;
  const out = C.getContext('2d');
  const W3 = ['block', 'toon', 'retro', 'obby'].includes(LOOK) && window.WORLD3D && window.THREE ? window.WORLD3D({ LOOK, W, H, FONT, prop, drawFace, who }) : null;
  const grains = [];
  for (let k = 0; k < 4; k++) { const g = document.createElement('canvas'); g.width = g.height = 256; const gc = g.getContext('2d'); const id = gc.createImageData(256, 256); const R = rng(k + 11); for (let i = 0; i < id.data.length; i += 4) { const v = 128 + (R() - .5) * 120; id.data[i] = id.data[i + 1] = id.data[i + 2] = v; id.data[i + 3] = 255; } gc.putImageData(id, 0, 0); grains.push(g); }

  function frame(t) {
    const c = out, f = Math.round(t * FPS);
    c.setTransform(1, 0, 0, 1, 0, 0); c.globalAlpha = 1; c.filter = 'none';
    if (S.cta && t >= DUR - 2.4) { endCard(c, t - (DUR - 2.4)); grade(c, f, t); return; }
    const i = shotAt(t), s = shots[i], lt = t - s.start;
    const ta = TWOS ? Math.max(s.start, Math.floor(t * 12 + 1e-6) / 12) : t;
    const states = s.actors.map((a, k) => actorState(s, a, ta - s.start, ta, k));
    if (W3) { frame3d(c, t, f, s, lt, states); return; }
    if (LOOK === 'top') { frameTop(c, t, f, s, lt); return; }
    const cam = camera(s, lt, states);
    c.save();
    c.translate(W / 2, H / 2); c.scale(cam.z, cam.z); c.translate(-cam.cx, -cam.cy);
    TIME = s.time || (s.bg === 'night' ? 'night' : 'day');
    bg(c, s.bg || (LOOK === 'chalk' ? 'board' : ['plain', 'room', 'park', 'street'][Math.floor(i / 2) % 4]), t, cam);
    if (LOOK === 'chalk') board(c, s, lt);
    if (LOOK === 'podcast') desk(c, s, states, lt, t);
    // props on the floor / in the air, then the people
    const props = Array.isArray(s.props) ? s.props.slice(0, 6) : [];
    const front = p => p.front || p.fill != null || p.stack || p.count || p.then || p.glow || s.camK === 'prop';
    // things on the ground stand on it and grow up from their foot; only floating things bob
    props.forEach(p => {
      p._into = null;
      if (!p.then || p.then.x == null) return;
      const tx = +p.then.x * W, hit = props.filter(q => q !== p && isGrounded(q)).map(q => ({ q, pos: propPos(q, s) })).find(o => Math.abs(o.pos.x - tx) < .12 * W);
      if (hit) p._into = { x: hit.pos.x, y: hit.pos.y - hit.pos.r * .75 };
    });
    const floorProp = (p, k) => {
      const q = backOut(clamp((lt - (p._at != null ? p._at : .3 + k * .12)) / .3)); if (q <= 0) return;
      const ps = propPos(p, s), foot = ps.ground ? ps.r * (PROP_NAT[p.icon][1]) : 0;
      drawProp(c, p, ps.x, ps.y + foot * (1 - q) + (ps.ground || p.fill != null || p.stack || p.count ? 0 : Math.sin(t * 2.2 + k) * 10), ps.r * q, t, lt, s);
    };
    props.forEach((p, k) => { if (p.hold || front(p)) return; floorProp(p, k); });
    const heads = {};
    const otsSp = states.find(x => s.say && x.ch.id === s.say.who) || states[0];
    const otsHide = s.camK === 'ots' && states.length > 1 ? states.find(x => x !== otsSp) : null;
    states.slice().sort((p, q) => (q.lane || 0) - (p.lane || 0)).forEach(st => {
      if (st === otsHide) return;
      const dim = LOOK === 'podcast' && s.say && s.say.who && s.say.who !== st.ch.id;
      if (dim) st.alpha = .45;
      if (st.fade < 1) st.alpha = (st.alpha == null ? 1 : st.alpha) * st.fade;
      if (st.fade <= .01) return;
      if (st.blur > .3) { c.save(); c.filter = `blur(${(st.blur * cam.z).toFixed(1)}px)`; }
      if (st.ch.species) drawBeast(c, st); else drawStick(c, st);
      if (st.blur > .3) c.restore();
      // head position on screen for the speech bubble
      const m = c.getTransform(); const hp = new DOMPoint(st.x + (st.ch.species ? st.s * .3 * (st.flip || 1) : 0), st.y - st.s * (st.ch.species ? .62 : .77) * (st.squash || 1)).matrixTransform(m);
      heads[st.ch.id] = { hx: hp.x, hy: hp.y - 120 * cam.z };
    });
    if (s.camK === 'ots' && states.length > 1) {
      // over the shoulder (ISSUE-234): the listener's back, big and dark at the edge of the frame, the speaker beyond
      const sp = states.find(x => s.say && x.ch.id === s.say.who) || states[0], li = states.find(x => x !== sp);
      const side = Math.sign(li.x - sp.x) || 1, fs2 = li.s * 1.6, flip = -side;
      // the head's centre on screen: in the lower corner on the listener's side
      const hxS = W / 2 + side * W * .34, hyS = H * .76;
      const hxW = cam.cx + (hxS - W / 2) / cam.z, hyW = cam.cy + (hyS - H / 2) / cam.z;
      const bk = li.ch.species ? SPECIES[li.ch.species].bulk : 0;
      const fx = hxW - (li.ch.species ? flip * fs2 * (.3 * bk + .06) : 0), fy = hyW + fs2 * (li.ch.species ? .5 : .77);
      c.save(); c.filter = 'brightness(0.32) blur(3px)';
      const fg = { ...li, x: fx, y: fy, s: fs2, flip, alpha: .96 };
      if (fg.ch.species) drawBeast(c, fg); else drawStick(c, fg);
      c.restore();
    }
    props.forEach((p, k) => { if (!p.hold && front(p)) floorProp(p, k); });
    // ISSUE-243: a sound word is drawn, not spoken: sfx {sound, on|at, show: "ฟึ่บ!", who} pops up as comic lettering
    [].concat(s.sfx || []).forEach((f, k) => {
      if (!f || typeof f !== 'object' || !f.show) return;
      const at = (f.on ? wordTime(s, f.on) : null) ?? (f.at != null ? +f.at : .3), q = (lt - at) / .9;
      if (q < 0 || q > 1) return;
      const hp = f.who && HEADPT[f.who], cw = c.canvas.width, ch2 = c.canvas.height;
      const x = hp ? hp[0] + hp[3] * hp[2] * 1.6 : cw * (.5 + (k % 2 ? .12 : -.12)), y = hp ? hp[1] - hp[2] * 1.9 : ch2 * .3;
      c.save(); c.setTransform(1, 0, 0, 1, 0, 0); c.globalAlpha = q > .7 ? (1 - q) / .3 : 1;
      c.translate(x, y - q * 30); c.rotate(-.14 + (k % 2) * .2); const sc = backOut(clamp(q * 4)); c.scale(sc, sc);
      const sz = Math.round(cw * .1); c.font = `900 ${sz}px ${FONT}`; c.textAlign = 'center'; c.textBaseline = 'middle'; c.lineJoin = 'round';
      c.lineWidth = sz * .3; c.strokeStyle = '#ffffff'; c.strokeText(String(f.show), 0, 0);
      c.lineWidth = sz * .14; c.strokeStyle = INK; c.strokeText(String(f.show), 0, 0);
      c.fillStyle = '#ffd84a'; c.fillText(String(f.show), 0, 0); c.restore();
    });
    states.forEach(st => { if (st !== otsHide && st.emote && HEADPT[st.ch.id]) { c.save(); c.setTransform(1, 0, 0, 1, 0, 0); drawEmote(c, st.emote, HEADPT[st.ch.id], t, clamp((st.lt - st.emoteAt) / .3)); c.restore(); } });
    // ISSUE-245: food being eaten gets smaller bite by bite and is gone when the eating stops (the carrot stayed at the
    // rabbit's mouth after it had finished and sat down full)
    props.forEach(p => {
      if (!p.hold) return; const h = HANDS[p.hold + 'R']; if (!h) return;
      const a = s.actors.find(x => x.id === p.hold), st = states.find(x => x.ch.id === p.hold);
      let size = +p.size || 1;
      if (a && st && (a.pose === 'eat' || (a.then && a.then.pose === 'eat'))) {
        if (!st.eat && a.pose === 'eat') return;
        if (st.eat) {
          const t0 = a.pose === 'eat' ? 0 : (+a.then.at || s.dur / 2), t1 = a.pose === 'eat' && a.then && a.then.pose && a.then.pose !== 'eat' ? (+a.then.at || s.dur / 2) : s.dur;
          size *= 1 - .6 * clamp((lt - t0) / Math.max(.3, t1 - t0));
        }
      }
      c.save(); c.setTransform(1, 0, 0, 1, 0, 0); drawProp(c, p, h[0], h[1] - 30 * cam.z, 70 * cam.z * size, t, lt, s); c.restore();
    });
    if (s.fx === 'sparkle' || s.fx === 'hearts') states.forEach((st, k) => { for (let j = 0; j < 5; j++) { const a = j / 5 * TAU + t * 1.5, q = clamp((lt - .3) / .4); if (q <= 0) continue; c.save(); c.translate(st.x + Math.cos(a) * 200, st.y - st.s * .9 + Math.sin(a) * 120); c.scale(q * .35, q * .35); if (s.fx === 'hearts') prop(c, 'heart', 0, 0, 100, t); else prop(c, 'star', 0, 0, 100, t); c.restore(); } });
    // ISSUE-245: the dust comes on the word (fx_on), where the runner pushed off, and trails behind a dash; nobody else
    // is wrapped in it
    const dashers = states.filter(st => st.camX != null);
    if (s.fx === 'puff') (dashers.length ? dashers : states).forEach(st => {
      const at = s.fxAt != null ? s.fxAt : dashers.length ? s.dur * .3 : 0, q = clamp((lt - at) / .9); if (q <= 0 || q >= 1) return;
      const x0 = st.camX != null ? st.camX : st.x, gy = groundAt(s.bg, x0) - (st.lane || 0) * 85, dir = st.camX != null ? Math.sign(st.x - x0) || 1 : 0;
      c.save(); c.globalAlpha = (1 - q) * .95;
      for (let j = 0; j < 7; j++) { const r = (34 + (j % 3) * 14) * (1 + q * 1.4); circle(c, x0 + (j - 3) * 38 * (1 + q) - dir * q * 60, gy - 18 - q * 70 - (j % 2) * 30 * q, r); fs(c, '#f3efe6', 5); }
      c.restore();
    });
    dashers.forEach(st => {
      if (!st.dash) return;
      const dir = Math.sign(st.x - st.camX) || 1, top = st.y - st.s * .55;
      c.save(); c.lineCap = 'round';
      for (let j = 0; j < 5; j++) { const yy = top + j * st.s * .11, len = st.s * (.5 + (j % 2) * .3); c.globalAlpha = .7; line(c, st.x - dir * st.s * .35, yy, st.x - dir * (st.s * .35 + len), yy, 7, INK); }
      for (let j = 0; j < 3; j++) { const bx = st.x - dir * st.s * (.4 + j * .3); circle(c, bx, groundAt(s.bg, bx) - 18, 26 + j * 10); c.globalAlpha = .8 - j * .2; fs(c, '#f3efe6', 4); }
      c.restore();
    });
    c.restore();
    // things on the screen itself, not in the world
    c.setTransform(1, 0, 0, 1, 0, 0);
    // the picture check (ISSUE-234) looks at the pictures alone: no words at all
    if (!window.NOCAP) {
      caption(c, s, lt);
      bigText(c, s, lt);
      const sp = s.say && s.say.who ? heads[s.say.who] : null;
      bubble(c, s, lt, sp);
      narrate(c, s, lt);
    }
    grade(c, f, t);
  }
  // ---------- Top N on real photos (ISSUE-223) ----------
  const PHOTOS = {};
  shots.forEach(s => { if (s.photo && !PHOTOS[s.photo]) { const im = new Image(); im.src = s.photo; PHOTOS[s.photo] = im; } });
  // the app's own font (IBM Plex Sans Thai) is loaded before the first frame: a canvas only asks for a font when it
  // draws, so without this the first frames came out in the system's fallback font (ISSUE-225)
  const fontsReady = () => Promise.all([400, 500, 600, 700, 800, 900].map(w => document.fonts.load(`${w} 50px ${FONT}`, 'กขคAa1').catch(() => null)));
  window.__setup = () => Promise.all([fontsReady(), ...Object.values(PHOTOS).map(im => im.decode().catch(() => null))]);
  function frameTop(c, t, f, s, lt) {
    const im = s.photo && PHOTOS[s.photo], q = clamp(lt / s.dur);
    c.fillStyle = T.paper; c.fillRect(0, 0, W, H);
    if (im && im.naturalWidth) {
      // a slow Ken Burns move, in and out by turns, drifting sideways
      const base = Math.max(W / im.naturalWidth, H / im.naturalHeight), z = s.i % 2 ? lerp(1.2, 1.06, ease(q)) : lerp(1.06, 1.2, ease(q));
      const dw = im.naturalWidth * base * z, dh = im.naturalHeight * base * z;
      c.drawImage(im, (W - dw) / 2 + ((s.i % 3) - 1) * 50 * (q - .5), (H - dh) / 2, dw, dh);
    } else {
      const g = c.createLinearGradient(0, 0, W, H); g.addColorStop(0, '#24314f'); g.addColorStop(1, '#5b2a4f'); c.fillStyle = g; c.fillRect(0, 0, W, H);
    }
    const sh = c.createLinearGradient(0, 0, 0, H);
    sh.addColorStop(0, 'rgba(0,0,0,.6)'); sh.addColorStop(.28, 'rgba(0,0,0,0)'); sh.addColorStop(.5, 'rgba(0,0,0,.08)'); sh.addColorStop(1, 'rgba(0,0,0,.85)');
    c.fillStyle = sh; c.fillRect(0, 0, W, H);
    if (s.tag) { c.save(); c.font = `700 40px ${FONT}`; const w = c.measureText(s.tag).width + 60; c.beginPath(); c.roundRect(540 - w / 2, 205, w, 66, 33); c.fillStyle = 'rgba(0,0,0,.5)'; c.fill(); text(c, s.tag, 540, 238, 40, '#ffffff', null, 0, 700); c.restore(); }
    if (s.rank) {
      const k = backOut(clamp((lt - .05) / .35));
      if (k > 0) { c.save(); c.translate(540, 1080); c.scale(k, k); text(c, '#' + s.rank, 0, 0, 230, T.accent, '#111111', 20, 900); c.restore(); }
      const a = clamp((lt - .3) / .3);
      if (a > 0) { c.save(); c.globalAlpha = a; c.font = `800 84px ${FONT}`; wrap(c, String(s.name || ''), 940).slice(0, 2).forEach((l, i) => text(c, l, 540, 1270 + i * 100 + (1 - a) * 30, 84, '#ffffff', '#111111', 14, 800)); c.restore(); }
    }
    caption(c, s, lt);
    narrate(c, s, lt);
    if (s.credit) { c.save(); c.font = `500 24px ${FONT}`; c.fillStyle = 'rgba(255,255,255,.7)'; c.textAlign = 'left'; c.textBaseline = 'alphabetic'; c.fillText(String(s.credit).slice(0, 80), 36, 1890); c.restore(); }
    grade(c, f, t);
  }
  function frame3d(c, t, f, s, lt, states) {
    // the world is 3D (world3d.js); the words on top stay here
    states.forEach(st => { st.armA = { L: limbVal(st.arms.L, -1, -.1, -.535, .14, .13), R: limbVal(st.arms.R, 1, .1, -.535, .14, .13) }; });
    const r = W3.render(c, t, s, lt, states, s.camK || s.cam || 'wide');
    // ISSUE-271: the signs over the head (zzz, sweat, !, burp …) in the 3D looks too; they were only drawn in 2D
    states.forEach(st => { const h = r.heads[st.ch.id]; if (st.emote && h && h.pt) { c.save(); c.setTransform(1, 0, 0, 1, 0, 0); drawEmote(c, st.emote, h.pt, t, clamp((st.lt - st.emoteAt) / .3)); c.restore(); } });
    if ((s.fx === 'sparkle' || s.fx === 'hearts') && LOOK !== 'toon') Object.values(r.heads).forEach((h, k) => { for (let j = 0; j < 5; j++) { const a = j / 5 * TAU + t * 1.5, q = clamp((lt - .3) / .4); if (q <= 0) continue; prop(c, s.fx === 'hearts' ? 'heart' : 'star', h.hx + Math.cos(a) * 190, h.hy + 120 + Math.sin(a) * 110, 35 * q, t); } });
    if (!window.NOCAP) {
      caption(c, s, lt);
      if (!r.noBig) bigText(c, s, lt);
      const sp = s.say && s.say.who ? r.heads[s.say.who] : null;
      bubble(c, s, lt, sp ? { hx: sp.hx, hy: clamp(sp.hy, 420, 1500) } : null);
      narrate(c, s, lt);
    }
    grade(c, f, t);
  }
  function desk(c, s, states, lt, t) {
    // the podcast desk and microphones, people sitting behind it
    states.forEach((st, k) => { st.y = 1240; st.s = 640; });
    c.beginPath(); c.roundRect(40, 1220, 1000, 70, 20); fs(c, '#3a2f2a', 0);
    c.fillStyle = '#2a211d'; c.fillRect(80, 1290, 920, 700);
    states.forEach(st => {
      const sx = st.x + (st.x < 540 ? 110 : -110);
      line(c, sx, 1225, sx, 1080, 12, '#555a66'); c.beginPath(); c.roundRect(sx - 34, 960, 68, 130, 34); fs(c, '#262a33', 6, '#555a66');
      const talking = s.say && s.say.who === st.ch.id && lt > LEAD && lt < LEAD + typeDur(s) + .4;
      const env = s.voice && Array.isArray(s.voice.env) ? s.voice.env : null, lv = env && env.length ? +env[clamp(Math.floor((lt - LEAD) * 12), 0, env.length - 1)] || 0 : 1;
      // name tag + level meter
      c.beginPath(); c.roundRect(st.x - 140, 1300, 280, 70, 14); fs(c, talking ? '#f2b52a' : '#30354a', 0);
      text(c, st.ch.name, st.x, 1335, 38, talking ? '#1d1a22' : '#e7e7ee', null, 0, 700);
      for (let b = 0; b < 9; b++) { const h = talking ? 10 + Math.abs(Math.sin(t * 13 + b * 1.7) * Math.sin(t * 5 + b)) * 60 * lv : 6; c.fillStyle = talking ? '#f2b52a' : '#3b405a'; c.fillRect(st.x - 100 + b * 24, 1430 - h / 2, 14, h); }
    });
  }
  function endCard(c, lt) {
    const k = backOut(clamp(lt / .35));
    c.fillStyle = LOOK === 'chalk' ? T.paper : LOOK === 'podcast' ? '#12141d' : T.accent === '#141414' ? '#141414' : '#1d1a22'; c.fillRect(0, 0, W, H);
    c.save(); c.translate(540, 900); c.scale(k, k); c.font = `800 86px ${FONT}`;
    wrap(c, String(S.cta), 900).slice(0, 3).forEach((l, i, a) => text(c, l, 0, (i - (a.length - 1) / 2) * 110, 86, '#ffffff', null, 0, 800));
    c.restore();
    c.save(); c.translate(540, 1250 + Math.sin(lt * 6) * 14); text(c, '👇', 0, 0, 120, '#fff'); c.restore();
  }
  function grade(c, f, t) {
    c.save(); c.setTransform(1, 0, 0, 1, 0, 0);
    if (LOOK === 'rubberhose') {
      // old film: grey, flicker, heavy grain, scratches, an iris closing at the end
      c.globalCompositeOperation = 'saturation'; c.fillStyle = '#808080'; c.fillRect(0, 0, W, H);
      c.globalCompositeOperation = 'source-over';
      c.fillStyle = `rgba(0,0,0,${.06 + .05 * Math.abs(Math.sin(f * 1.7))})`; c.fillRect(0, 0, W, H);
      const R = rng(f + 3); for (let i = 0; i < 2; i++) if (R() < .5) line(c, R() * W, 0, R() * W + 10, H, 2, 'rgba(255,255,255,.35)');
      const iris = clamp((t - (DUR - .9)) / .8);
      if (iris > 0) { c.beginPath(); c.rect(0, 0, W, H); c.arc(540, 900, Math.max(1, 1300 * (1 - easeIn(iris))), 0, TAU, true); c.fillStyle = '#000'; c.fill(); }
    }
    const g = c.createRadialGradient(540, 900, 500, 540, 960, 1250); g.addColorStop(0, 'rgba(0,0,0,0)'); g.addColorStop(1, LOOK === 'rubberhose' ? 'rgba(0,0,0,.6)' : 'rgba(10,5,20,.3)'); c.fillStyle = g; c.fillRect(0, 0, W, H);
    c.globalCompositeOperation = 'overlay'; c.globalAlpha = LOOK === 'rubberhose' ? .08 : .05;
    c.fillStyle = c.createPattern(grains[f % 4], 'repeat'); c.translate((f * 37) % 256, (f * 91) % 256); c.fillRect(-256, -256, W + 512, H + 512);
    c.restore();
    // fade in / out
    const fade = Math.min(clamp(t / .25), clamp((DUR - t) / .35));
    if (fade < 1 && LOOK !== 'rubberhose') { c.fillStyle = `rgba(0,0,0,${1 - fade})`; c.fillRect(0, 0, W, H); }
  }
  // ISSUE-260: motion blur: MB moments spread over half a frame, averaged (each new one weighs 1/k), so a quick move
  // is a smear and not a jump; the moments stay inside the shot so a cut is never blended with the next one
  const ACC = document.createElement('canvas'); ACC.width = W; ACC.height = H; const acc = ACC.getContext('2d');
  const BOUNDS = shots.map(s => s.start).concat(S.cta ? [t0] : [], [DUR]);
  // where the bodies are on the screen at two moments: how far the fastest one (or the camera) moves inside the shutter
  function movingAt(t1, t2) {
    if (LOOK === 'top' || (S.cta && t1 >= t0)) return 0;
    const at = t => { const s = shots[shotAt(t)], lt = t - s.start, ta = TWOS ? Math.max(s.start, Math.floor(t * 12 + 1e-6) / 12) : t; const st = s.actors.map((x, k) => actorState(s, x, ta - s.start, ta, k)); const cam = camera(s, lt, st); return st.map(q => ({ walk: q.walking || q.dash, x: (q.x - cam.cx) * cam.z, y: (q.y - q.s * .5 - cam.cy) * cam.z })); };
    const p = at(t1), q = at(t2);
    // how far the fastest body moves on screen inside the shutter
    return Math.max(0, ...p.map((u, k) => q[k] ? Math.hypot(u.x - q[k].x, u.y - q[k].y) : 0));
  }
  window.__frame = t => {
    t = Math.min(t, DUR - 1e-3);
    if (MB < 2) { frame(t); return true; }
    let a = 0, b = DUR; for (const x of BOUNDS) { if (x <= t) a = x; else { b = x; break; } }
    // only frames where something moves fast are worth the extra drawings (a still frame stays one drawing)
    // a still frame stays one drawing; a fast one gets more moments, about one per 18 px moved, so a dash is a smear
    // and not a row of copies
    const d = movingAt(clamp(t - SHUTTER / 2 / FPS, a, b - 1e-4), clamp(t + SHUTTER / 2 / FPS, a, b - 1e-4));
    if (d <= 6) { frame(t); return true; }
    const n = Math.min(MB * 3, Math.max(MB, Math.ceil(d / 18) + 1));
    acc.setTransform(1, 0, 0, 1, 0, 0); acc.filter = 'none'; acc.globalCompositeOperation = 'source-over';
    for (let k = 0; k < n; k++) {
      frame(clamp(t + SHUTTER * ((k + .5) / n - .5) / FPS, a, b - 1e-4));
      acc.globalAlpha = 1 / (k + 1); acc.drawImage(C, 0, 0);
    }
    out.setTransform(1, 0, 0, 1, 0, 0); out.globalAlpha = 1; out.filter = 'none'; out.globalCompositeOperation = 'source-over';
    out.drawImage(ACC, 0, 0);
    return true;
  };
  // the knowledge-pack bench (docs/animation_pack, ISSUE-273): what the picture is at one moment — the shot, its framing
  // and every body's state — so motion rules (foot slide R013, anticipation R002/R014, framing R021/R023) can be measured
  window.__probe = t => {
    t = Math.min(t, DUR - 1e-3);
    if (S.cta && t >= t0) return null;
    const i = shotAt(t), s = shots[i], lt = t - s.start;
    const states = s.actors.map((a, k) => actorState(s, a, lt, t, k));
    let cam = null; try { cam = LOOK === 'top' || W3 ? null : camera(s, lt, states); } catch (e) { cam = null; }
    return { i, lt, camK: s.camK, bg: s.bg || null, cam: cam && { z: cam.z, cx: cam.cx, cy: cam.cy },
      actors: states.map(st => ({ id: st.ch.id, beast: !!st.ch.species, x: st.x, y: st.y, s: st.s, flip: st.flip, rot: st.rot || 0, lean: st.lean || 0, bob: st.bob || 0, squash: st.squash || 1, legs: st.legs, walking: !!st.walking, pose: st.pose, face: st.faceName, then: s.actors.find(a => a.id === st.ch.id)?.then || null })) };
  };
  window.__info = () => ({ dur: DUR, cues, shots: shots.length, starts: shots.map(s => s.start), events: shots.flatMap(s => s._ev || []), lead: LEAD });
})();
