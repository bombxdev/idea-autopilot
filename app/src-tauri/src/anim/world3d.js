// Idea Autopilot 3D worlds (ISSUE-221), drawn under the 2D film engine (engine.js keeps the bubbles, captions,
// narration, sound cues and grading). Looks:
//   "block" — Blockfilm: a world of pixel-textured blocks, boxy people with pixel faces, soft sun shadows
//   "toon"  — Cartoon 3D: round toon-shaded people with outlines; props, big words and confetti fall and bounce
//             with real physics (matter.js)
//   "obby"  — Obby (ISSUE-261): R6-style blocky avatars of smooth plastic on a studded baseplate with an obby course
//   "retro" — Retro FPS: a low-resolution first-person corridor, fog and a status bar (no weapon on screen, ISSUE-224)
// Libraries: three.js (MIT, LICENSE-three.txt) and matter-js (MIT, LICENSE-matter.txt), loaded before this file.
// Everything is a pure function of time like engine.js; physics replays from the start of a shot when time goes back.
window.WORLD3D = function (api) {
  const { LOOK, W, H, prop, drawFace, who } = api;
  const THREE = window.THREE, M = window.Matter;
  const TAU = Math.PI * 2;
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const ease = t => t < .5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  const easeOut = t => 1 - Math.pow(1 - t, 3);
  const backOut = t => { const c1 = 1.9, c3 = c1 + 1; return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2); };
  function rng(seed) { let s = (seed >>> 0) || 1; return () => { s ^= s << 13; s ^= s >>> 17; s ^= s << 5; return ((s >>> 0) % 100000) / 100000; }; }
  function hash(str) { let h = 2166136261; for (const c of String(str)) { h ^= c.codePointAt(0); h = Math.imul(h, 16777619); } return h >>> 0; }

  const RETRO = LOOK === 'retro', TOON = LOOK === 'toon', BLOCK = LOOK === 'block', OBBY = LOOK === 'obby';
  const RW = RETRO ? 300 : BLOCK || OBBY ? 540 : 720, RH = RETRO ? 534 : BLOCK || OBBY ? 960 : 1280;
  const canvas = document.createElement('canvas'); canvas.width = RW; canvas.height = RH;
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: false, preserveDrawingBuffer: true });   // software GL: no MSAA, it costs more than it shows
  renderer.setPixelRatio(1); renderer.setSize(RW, RH, false);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.shadowMap.enabled = !RETRO; renderer.shadowMap.type = THREE.PCFShadowMap;
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(RETRO ? 68 : 38, RW / RH, .1, 300);
  const STAGE = 6;                                  // the 2D stage (0..1080) spans 6 world units
  const wx = x => (x / W - .5) * STAGE;
  // ISSUE-271: a hill is a slope the cast climbs (left low, right high, like the 2D groundAt), not a flat floor with a
  // hill painted behind: a turtle going up the hill goes up, and the tree and the flag on top stand on top
  const HILL_H = 1.3;
  let SLOPE = false;
  const rampY = xw => { const q = clamp(((xw / STAGE + .5) - .18) / .62); return HILL_H * q * q * (3 - 2 * q); };
  const gy = x2 => SLOPE ? rampY(wx(x2)) : 0;
  const gyW = xw => SLOPE ? rampY(xw) : 0;

  // ---------- textures ----------
  const hex = h => { const n = parseInt(String(h).replace('#', ''), 16); return [(n >> 16) & 255, (n >> 8) & 255, n & 255]; };
  const shadeCol = (h, k) => { const [r, g, b] = hex(h); return `rgb(${clamp(r * k, 0, 255) | 0},${clamp(g * k, 0, 255) | 0},${clamp(b * k, 0, 255) | 0})`; };
  function tex(n, draw, nearest = true) {
    const c = document.createElement('canvas'); c.width = c.height = n; const g = c.getContext('2d'); draw(g, n);
    const t = new THREE.CanvasTexture(c); t.colorSpace = THREE.SRGBColorSpace;
    if (nearest) { t.magFilter = THREE.NearestFilter; t.minFilter = THREE.NearestFilter; t.generateMipmaps = false; }
    return t;
  }
  function noisy(g, n, col, vary, seed, x0 = 0, y0 = 0, w = n, h = n) { const R = rng(seed); for (let y = y0; y < y0 + h; y++) for (let x = x0; x < x0 + w; x++) { g.fillStyle = shadeCol(col, 1 + (R() - .5) * vary); g.fillRect(x, y, 1, 1); } }
  const T16 = {
    grassTop: tex(16, (g, n) => noisy(g, n, '#5dab3e', .35, 1)),
    grassSide: tex(16, (g, n) => { noisy(g, n, '#8a5a36', .35, 2); noisy(g, n, '#5dab3e', .3, 3, 0, 0, n, 3); const R = rng(4); for (let x = 0; x < n; x++) if (R() < .5) { g.fillStyle = '#4f9a33'; g.fillRect(x, 3, 1, 1 + (R() * 2 | 0)); } }),
    dirt: tex(16, (g, n) => noisy(g, n, '#8a5a36', .35, 5)),
    stone: tex(16, (g, n) => { noisy(g, n, '#8d8f94', .25, 6); const R = rng(7); for (let i = 0; i < 9; i++) { g.fillStyle = '#6f7177'; g.fillRect(R() * n | 0, R() * n | 0, 2, 1); } }),
    cobble: tex(16, (g, n) => { noisy(g, n, '#7d7f84', .3, 8); g.fillStyle = '#55575c'; for (let y = 0; y < n; y += 4) { g.fillRect(0, y, n, 1); for (let x = (y / 4 % 2) * 3; x < n; x += 6) g.fillRect(x, y, 1, 4); } }),
    plank: tex(16, (g, n) => { noisy(g, n, '#b98a52', .18, 9); g.fillStyle = '#8c6236'; for (let y = 3; y < n; y += 4) g.fillRect(0, y, n, 1); g.fillRect(5, 0, 1, 4); g.fillRect(11, 4, 1, 4); g.fillRect(3, 8, 1, 4); g.fillRect(9, 12, 1, 4); }),
    logSide: tex(16, (g, n) => { noisy(g, n, '#6b4a2b', .3, 10); g.fillStyle = '#4e351e'; for (let x = 1; x < n; x += 3) g.fillRect(x, 0, 1, n); }),
    logTop: tex(16, (g, n) => { noisy(g, n, '#c09a62', .15, 11); g.strokeStyle = '#8c6a3c'; g.lineWidth = 1; g.strokeRect(3.5, 3.5, 9, 9); g.strokeRect(6.5, 6.5, 3, 3); g.strokeStyle = '#6b4a2b'; g.strokeRect(.5, .5, 15, 15); }),
    leaves: tex(16, (g, n) => { noisy(g, n, '#3f8a2c', .5, 12); const R = rng(13); for (let i = 0; i < 20; i++) { g.fillStyle = '#2d6b1f'; g.fillRect(R() * n | 0, R() * n | 0, 1, 1); } }),
    sand: tex(16, (g, n) => noisy(g, n, '#e3d4a0', .15, 14)),
    brick: tex(16, (g, n) => { noisy(g, n, '#a3503c', .2, 15); g.fillStyle = '#d8cfc4'; for (let y = 0; y < n; y += 4) { g.fillRect(0, y, n, 1); for (let x = (y / 4 % 2) * 4; x < n; x += 8) g.fillRect(x, y, 1, 4); } }),
    white: tex(16, (g, n) => { noisy(g, n, '#e9e7e1', .06, 16); g.fillStyle = '#d6d3cb'; g.fillRect(0, 0, n, 1); g.fillRect(0, 0, 1, n); }),
    glass: tex(16, (g, n) => { g.fillStyle = 'rgba(190,225,240,.55)'; g.fillRect(0, 0, n, n); g.fillStyle = '#e8f6fb'; g.fillRect(0, 0, n, 1); g.fillRect(0, n - 1, n, 1); g.fillRect(0, 0, 1, n); g.fillRect(n - 1, 0, 1, n); g.fillRect(3, 3, 1, 3); g.fillRect(4, 3, 2, 1); }),
    wool: tex(16, (g, n) => noisy(g, n, '#d8463a', .12, 17)),
    lamp: tex(16, (g, n) => { noisy(g, n, '#ffd86a', .2, 18); g.fillStyle = '#b8862a'; g.strokeStyle = '#8a6420'; g.strokeRect(.5, .5, 15, 15); g.fillRect(7, 0, 2, n); g.fillRect(0, 7, n, 2); }),
    water: tex(16, (g, n) => noisy(g, n, '#3d7fd6', .2, 19)),
    snow: tex(16, (g, n) => noisy(g, n, '#f4f7fb', .05, 20)),
    cloud: tex(16, (g, n) => { g.fillStyle = '#ffffff'; g.fillRect(0, 0, n, n); }),
    shelf: tex(16, (g, n) => { noisy(g, n, '#b98a52', .15, 21); const cols = ['#c0392b', '#2f63c9', '#3fa35b', '#f2b52a', '#7a4bc4']; for (const y of [1, 9]) for (let x = 1; x < 15; x += 2) { g.fillStyle = cols[(x + y) % 5]; g.fillRect(x, y, 2, 6); } }),
    // retro corridor
    tech: tex(32, (g, n) => { noisy(g, n, '#5d6470', .25, 22); g.fillStyle = '#3c424c'; g.fillRect(0, 0, n, 2); g.fillRect(0, n - 2, n, 2); g.fillRect(0, 15, n, 2); g.fillStyle = '#7d8592'; g.fillRect(3, 4, 10, 8); g.fillRect(18, 19, 11, 9); g.fillStyle = '#2b9a4a'; g.fillRect(24, 6, 3, 2); g.fillStyle = '#c0392b'; g.fillRect(5, 22, 2, 2); }),
    rbrick: tex(32, (g, n) => { noisy(g, n, '#6e3b26', .3, 23); g.fillStyle = '#2a1810'; for (let y = 0; y < n; y += 8) { g.fillRect(0, y, n, 1); for (let x = (y / 8 % 2) * 8; x < n; x += 16) g.fillRect(x, y, 1, 8); } }),
    floor: tex(32, (g, n) => { noisy(g, n, '#4a4a46', .3, 24); g.fillStyle = '#2f2f2c'; for (let i = 0; i < n; i += 16) { g.fillRect(i, 0, 1, n); g.fillRect(0, i, n, 1); } }),
    ceil: tex(32, (g, n) => { noisy(g, n, '#3a3d44', .2, 25); g.fillStyle = '#fff6c8'; g.fillRect(8, 8, 16, 16); g.fillStyle = '#cfc59a'; g.fillRect(8, 15, 16, 2); }),
    lava: tex(32, (g, n) => { noisy(g, n, '#d0461f', .5, 26); const R = rng(27); for (let i = 0; i < 30; i++) { g.fillStyle = '#ffb02e'; g.fillRect(R() * n | 0, R() * n | 0, 2, 1); } }),
  };
  T16.water.wrapS = T16.water.wrapT = THREE.RepeatWrapping;
  const lam = (map, extra = {}) => new THREE.MeshLambertMaterial({ map, ...extra });
  const MAT = BLOCK || RETRO ? {
    grass: [lam(T16.grassSide), lam(T16.grassSide), lam(T16.grassTop), lam(T16.dirt), lam(T16.grassSide), lam(T16.grassSide)],
    dirt: lam(T16.dirt), stone: lam(T16.stone), cobble: lam(T16.cobble), plank: lam(T16.plank), sand: lam(T16.sand), brick: lam(T16.brick), white: lam(T16.white),
    log: [lam(T16.logSide), lam(T16.logSide), lam(T16.logTop), lam(T16.logTop), lam(T16.logSide), lam(T16.logSide)],
    leaves: lam(T16.leaves), glass: lam(T16.glass, { transparent: true }), wool: lam(T16.wool), shelf: lam(T16.shelf),
    lamp: new THREE.MeshBasicMaterial({ map: T16.lamp }), water: lam(T16.water, { transparent: true, opacity: .85 }), snow: lam(T16.snow),
    cloud: new THREE.MeshBasicMaterial({ color: '#ffffff', transparent: true, opacity: .92 }),
    tech: lam(T16.tech), rbrick: lam(T16.rbrick), floor: lam(T16.floor), ceil: lam(T16.ceil), lava: new THREE.MeshBasicMaterial({ map: T16.lava }),
  } : {};
  const BOX = new THREE.BoxGeometry(1, 1, 1);

  // ---------- block worlds (Blockfilm) ----------
  function blockWorld(kind) {
    const g = new THREE.Group(), list = {};
    const put = (m, x, y, z) => { (list[m] = list[m] || []).push([x, y, z]); };
    const R = rng(hash(kind) + 5);
    const floor = { room: 'plank', office: 'white', street: 'cobble', night: 'grass', park: 'grass', plain: 'grass', snow: 'snow', cave: 'stone', beach: 'sand', mountain: 'grass' }[kind] || 'grass';
    for (let x = -14; x <= 14; x++) for (let z = -16; z <= 7; z++) {
      let m = floor;
      if (kind === 'street' && (z < -2 || z > 3)) m = 'stone';
      if ((kind === 'park' || kind === 'plain') && z <= -9 && x > 4 && x < 10) m = 'water';
      if (kind === 'plain' && z < -6 && R() < .08) m = 'sand';
      // places from the story (ISSUE-227)
      if (kind === 'river' && z <= -3 && z >= -6) m = 'water';
      if (kind === 'river' && (z === -2 || z === -7)) m = 'sand';
      if (kind === 'beach' && z <= -4) m = 'water';
      if (kind === 'field' && z < -1 && z > -12) m = (z % 2 === 0) ? 'dirt' : 'grass';
      if (kind === 'mountain' && R() < .25) m = 'stone';
      put(m, x, -.5, z);
    }
    const tree = (x, z, h = 4) => { for (let y = 0; y < h; y++) put('log', x, y + .5, z); for (let dx = -2; dx <= 2; dx++) for (let dz = -2; dz <= 2; dz++) for (let dy = 0; dy < 2; dy++) if (Math.abs(dx) + Math.abs(dz) < 4) put('leaves', x + dx, h + dy - .5, z + dz); put('leaves', x, h + 1.5, z); };
    const snowTree = (x, z, h = 4) => { for (let y = 0; y < h; y++) put('log', x, y + .5, z); for (let i = 0; i < 3; i++) { const r = 2 - i * .7 | 0; for (let dx = -r; dx <= r; dx++) for (let dz = -r; dz <= r; dz++) put('leaves', x + dx, h - 1 + i + .5, z + dz); } put('snow', x, h + 2.5, z); };
    if (kind === 'forest' || kind === 'snow') {
      for (let i = 0; i < 16; i++) { const x = (i % 2 ? 1 : -1) * (3 + R() * 10), z = -3 - R() * 13; (kind === 'snow' ? snowTree : tree)(x, z, 3 + (R() * 3 | 0)); }
      for (let i = 0; i < 5; i++) tree((R() - .5) * 26, -12 - R() * 3, 4);
      for (let x = -14; x <= 14; x++) { const h = Math.round(2 + Math.sin(x * .45) * 1.5); for (let y = 0; y < h; y++) put(kind === 'snow' ? 'snow' : 'grass', x, y + .5, -16); }
    } else if (kind === 'mountain') {
      for (let y = 0; y < 12; y++) { const r = 12 - y; for (let x = -r; x <= r; x++) for (const z of [-14 - (y % 2), -15]) put(y > 8 ? 'snow' : y > 5 ? 'stone' : 'cobble', x + ((y * 7) % 3) - 1, y + .5, z); }
      for (let i = 0; i < 6; i++) { const x = (R() - .5) * 20, z = -4 - R() * 8; put('stone', x, .5, z); if (R() < .5) put('stone', x + 1, .5, z); }
    } else if (kind === 'river') {
      [[-9, -11], [-4, -12], [6, -10], [11, -13]].forEach(([x, z]) => tree(x, z, 4));
      for (let i = 0; i < 5; i++) put('stone', (R() - .5) * 18, -.1, -4 - R() * 2);
    } else if (kind === 'cave') {
      for (let x = -8; x <= 8; x++) for (let y = 0; y < 7; y++) put('stone', x, y + .5, -5);
      for (let z = -5; z <= 6; z++) for (let y = 0; y < 7; y++) { put('stone', -8, y + .5, z); put('stone', 8, y + .5, z); }
      for (let x = -8; x <= 8; x++) for (let z = -5; z <= 6; z += 1) if (R() < .9) put('stone', x, 7.5, z);
      put('lamp', -7, 3.5, -2); put('lamp', 7, 3.5, -2); put('lamp', 0, 4.5, -4);
    } else if (kind === 'beach') {
      for (const [x, z] of [[7, -2], [-8, -3]]) { for (let y = 0; y < 5; y++) put('log', x + (y > 2 ? 1 : 0), y + .5, z); for (const [dx, dz] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1], [2, 0], [-2, 0]]) put('leaves', x + 1 + dx, 5.5, z + dz); }
    } else if (kind === 'hill') {
      // ISSUE-270: a grass hill rising behind the stage, each layer resting on the one below, a tree on the crest
      for (let y = 0; y < 7; y++) { const r = 13 - y * 1.7; for (let x = Math.ceil(3 - r); x <= Math.floor(3 + r); x++) for (let z = -16; z <= -9 - y; z++) put(y === 6 || z === -9 - y ? 'grass' : 'dirt', x, y + .5, z); }
      tree(3, -14, 10);                                   // the trunk rises out of the crest (y 7) to leaves at 10
      [[-11, -6], [11, -7]].forEach(([x, z]) => tree(x, z, 3));
    } else if (kind === 'field') {
      for (let x = 6; x < 11; x++) for (let y = 0; y < 3; y++) put(y === 1 && x === 8 ? 'glass' : 'plank', x, y + .5, -13); for (let x = 5; x < 12; x++) put('brick', x, 3.5, -13);
      [[-10, -14], [-5, -15]].forEach(([x, z]) => tree(x, z, 4));
    } else if (kind === 'room' || kind === 'office') {
      const wall = kind === 'room' ? 'plank' : 'white';
      for (let x = -14; x <= 14; x++) for (let y = 0; y < 7; y++) { const win = Math.abs(x) % 6 < 2 && Math.abs(x) > 1 && y > 1 && y < 5; put(win ? 'glass' : (y === 0 && kind === 'room' ? 'stone' : wall), x, y + .5, -4); }
      if (kind === 'room') { put('shelf', -3, .5, -3); put('shelf', -3, 1.5, -3); put('shelf', -2, .5, -3); put('shelf', -2, 1.5, -3); put('wool', 3, .5, -3); put('wool', 4, .5, -3); put('white', 2, .5, -3); put('lamp', 0, 6.5, -3); put('leaves', 5, .5, -3); }
      else { for (let x = -6; x <= -3; x++) put('plank', x, .9, -2.5); put('white', -6, .4, -2.5); put('white', -3, .4, -2.5); put('lamp', -3, 6.5, -3); put('lamp', 3, 6.5, -3); put('leaves', 5, .5, -3); put('leaves', 5, 1.5, -3); }
    } else if (kind === 'street') {
      for (const hx of [-10, -3, 4, 11]) { const hw = 5; for (let x = hx - 2; x < hx - 2 + hw; x++) for (let y = 0; y < 6; y++) put((y === 2 || y === 3) && (x - hx) % 2 === 0 ? 'glass' : 'brick', x, y + .5, -7); for (let x = hx - 3; x < hx + 4; x++) put('plank', x, 6.5, -7); }
      for (const lx of [-6, 1, 8]) { for (let y = 0; y < 4; y++) put('stone', lx, y + .5, -3); put('lamp', lx, 4.5, -3); }
    } else {
      [[-8, -6], [-3, -11], [9, -5], [-12, -9], [3, -14]].forEach(([x, z], i) => tree(x, z, 3 + (i % 2)));
      for (let x = -14; x <= 14; x++) { const h = Math.round(2 + Math.sin(x * .45) * 1.5 + Math.sin(x * 1.3) * .6); for (let y = 0; y < h; y++) put(y === h - 1 ? 'grass' : 'dirt', x, y + .5, -16); }
      if (kind === 'night') for (const lx of [-4, 4]) { put('log', lx, .5, -2); put('lamp', lx, 1.5, -2); }
    }
    for (const [m, ps] of Object.entries(list)) {
      const im = new THREE.InstancedMesh(BOX, MAT[m] || MAT.stone, ps.length); const o = new THREE.Object3D();
      ps.forEach((p, i) => { o.position.set(...p); o.updateMatrix(); im.setMatrixAt(i, o.matrix); });
      im.castShadow = m !== 'water' && m !== 'glass'; im.receiveShadow = true; g.add(im);
    }
    // clouds: flat white slabs drifting
    if (kind !== 'room' && kind !== 'office' && kind !== 'cave') for (let i = 0; i < 6; i++) { const c = new THREE.Mesh(BOX, MAT.cloud); c.scale.set(4 + R() * 6, .8, 2 + R() * 3); c.position.set(-20 + i * 8 + R() * 4, 13 + R() * 3, -30 - R() * 10); c.userData.drift = .3 + R() * .3; c.userData.bx = c.position.x + 25; g.add(c); }
    const night = kind === 'night';
    if (night) { const moon = new THREE.Mesh(BOX, new THREE.MeshBasicMaterial({ color: '#f4f1d2' })); moon.scale.set(3, 3, .2); moon.position.set(8, 16, -40); g.add(moon); }
    else if (kind !== 'room' && kind !== 'office' && kind !== 'cave') { const sun = new THREE.Mesh(BOX, new THREE.MeshBasicMaterial({ color: '#fff3a8' })); sun.scale.set(3.4, 3.4, .2); sun.position.set(-9, 18, -45); g.add(sun); }
    g.userData.sky = kind === 'cave' ? '#0d0d12' : night ? '#17203d' : kind === 'room' || kind === 'office' ? '#cfe6f5' : '#8ecbff';
    g.userData.dark = kind === 'cave';
    g.userData.night = night;
    return g;
  }

  // ---------- toon worlds (Cartoon 3D) ----------
  const toonGrad = (() => { const d = new Uint8Array([90, 90, 90, 255, 170, 170, 170, 255, 255, 255, 255, 255]); const t = new THREE.DataTexture(d, 3, 1); t.minFilter = t.magFilter = THREE.NearestFilter; t.needsUpdate = true; return t; })();
  const toonCache = {};
  const toonMat = col => toonCache[col] || (toonCache[col] = new THREE.MeshToonMaterial({ color: col, gradientMap: toonGrad }));
  const OUTLINE = new THREE.MeshBasicMaterial({ color: '#2a1f3a', side: THREE.BackSide });
  function outlined(geo, mat, k = 1.06) { const g = new THREE.Group(); const m = new THREE.Mesh(geo, mat); m.castShadow = true; m.receiveShadow = true; const o = new THREE.Mesh(geo, OUTLINE); o.scale.setScalar(k); g.add(m, o); g.userData.mesh = m; return g; }
  function toonWorld(kind) {
    const g = new THREE.Group(); const R = rng(hash(kind) + 9);
    const P = { room: ['#ffd9c2', '#ff9f80', '#fff4ea'], office: ['#d8e6ff', '#7d9cf0', '#f4f7ff'], street: ['#ffe3a3', '#9ad4ff', '#f6f1e6'], park: ['#c8f2b4', '#7fd27a', '#e9fbe2'], night: ['#2b2d5c', '#3a3f7a', '#4a4f8c'], plain: ['#ffd6e7', '#ff8fb8', '#fff0f6'],
      forest: ['#bfe3c0', '#3f9a58', '#d8f0d0'], hill: ['#cfeeff', '#7fd27a', '#e9fbe2'], snow: ['#dfeaf6', '#9fbfd8', '#ffffff'], mountain: ['#cfe0f2', '#8a9bb8', '#e8eef5'], river: ['#cdeefa', '#58b0e8', '#d8f3d0'], cave: ['#2a2433', '#4a3f5c', '#3a3346'], beach: ['#bfe8ff', '#3fa7e0', '#ffeec4'], field: ['#e4f6c8', '#8cc95a', '#f3fbe0'] }[kind] || ['#ffd6e7', '#ff8fb8', '#fff0f6'];
    P[3] = { room: '#f2b48f', office: '#a9bde8', street: '#c9c2b4', park: '#8fd47e', night: '#3d4280', plain: '#ffb3cf', forest: '#6fbf6a', hill: '#8fd47e', snow: '#f4f8fc', mountain: '#9aa7a0', river: '#8fd47e', cave: '#4a4252', beach: '#f3dc9e', field: '#9ed46a' }[kind] || '#ffb3cf';
    // a floor ring and a few soft rugs so the ground is not one flat colour
    for (let i = 0; i < 3; i++) { const rug = new THREE.Mesh(new THREE.CircleGeometry(2.4 - i * .5, 48), toonMat(i % 2 ? P[2] : P[1])); rug.rotation.x = -Math.PI / 2; rug.position.set(-4 + i * 4.2, .005 + i * .001, -2.5 + (i % 2) * 1.5); rug.receiveShadow = true; g.add(rug); }
    const floor = new THREE.Mesh(new THREE.CylinderGeometry(14, 14, 1, 64), toonMat(P[3])); floor.position.y = -.5; floor.receiveShadow = true; g.add(floor);
    const back = new THREE.Mesh(new THREE.PlaneGeometry(80, 40), new THREE.MeshBasicMaterial({ color: P[0] })); back.position.set(0, 10, -14); g.add(back);
    const blob = (geo, col, x, y, z, s = 1) => { const o = outlined(geo, toonMat(col)); o.position.set(x, y, z); o.scale.setScalar(s); g.add(o); return o; };
    if (kind === 'forest' || kind === 'snow') {
      for (let i = 0; i < 12; i++) { const x = (i % 2 ? 1 : -1) * (2.8 + R() * 6), z = -3 - R() * 8, h = 2.2 + R() * 1.6; blob(new THREE.CylinderGeometry(.14, .2, 1.2, 10), '#8a5a3a', x, .6, z); blob(new THREE.ConeGeometry(.9, h, 14), kind === 'snow' ? '#7fb8a0' : P[1], x, 1.2 + h / 2, z); if (kind === 'snow') blob(new THREE.ConeGeometry(.42, h * .38, 14), '#ffffff', x, 1.2 + h * .82, z); }
    } else if (kind === 'mountain') {
      [[-6, 7, -12], [1, 10, -13], [8, 6, -11]].forEach(([x, h, z]) => { blob(new THREE.ConeGeometry(h * .55, h, 6), P[1], x, h / 2, z); blob(new THREE.ConeGeometry(h * .18, h * .32, 6), '#ffffff', x, h * .85, z); });
      for (let i = 0; i < 5; i++) blob(new THREE.DodecahedronGeometry(.5 + R() * .4), '#8f8a86', (R() - .5) * 10, .3, -3 - R() * 5);
    } else if (kind === 'river') {
      const water = new THREE.Mesh(new THREE.PlaneGeometry(40, 3.2), toonMat(P[1])); water.rotation.x = -Math.PI / 2; water.position.set(0, .02, -5); g.add(water);
      [[-5, -9], [4, -10], [8, -8]].forEach(([x, z]) => { blob(new THREE.CylinderGeometry(.18, .24, 2, 12), '#a8714a', x, 1, z); blob(new THREE.SphereGeometry(1.2, 24, 16), '#5cc46a', x, 2.6, z); });
    } else if (kind === 'cave') {
      const dome = new THREE.Mesh(new THREE.SphereGeometry(13, 32, 16, 0, TAU, 0, Math.PI / 2), new THREE.MeshToonMaterial({ color: P[1], gradientMap: toonGrad, side: THREE.BackSide })); g.add(dome);
      for (let i = 0; i < 10; i++) blob(new THREE.ConeGeometry(.35, 1.4 + R(), 8), P[2], (R() - .5) * 16, 6.5 - R(), -4 - R() * 6).rotation.x = Math.PI;
    } else if (kind === 'beach') {
      const sea = new THREE.Mesh(new THREE.PlaneGeometry(80, 30), toonMat(P[1])); sea.rotation.x = -Math.PI / 2; sea.position.set(0, .03, -20); g.add(sea);
      blob(new THREE.CylinderGeometry(.16, .24, 4, 10), '#a8714a', 5, 2, -4); for (let i = 0; i < 5; i++) { const leaf = blob(new THREE.SphereGeometry(1, 12, 8), '#4cb860', 5 + Math.cos(i * 1.25) * .9, 4.1, -4 + Math.sin(i * 1.25) * .9); leaf.scale.set(1.1, .25, .45); leaf.rotation.y = i * 1.25; }
    } else if (kind === 'hill') {
      // ISSUE-270: a round green hill behind the stage, half sunk in the ground, a tree standing on its top
      blob(new THREE.SphereGeometry(9, 40, 20), P[1], 4, -4.5, -13);
      blob(new THREE.SphereGeometry(6, 32, 16), '#9be38f', -8, -3.2, -11);
      blob(new THREE.CylinderGeometry(.22, .3, 2.2, 12), '#a8714a', 4, 5.4, -12); blob(new THREE.SphereGeometry(1.4, 24, 16), '#5cc46a', 4, 7.2, -12);
    } else if (kind === 'field') {
      for (let r = 0; r < 6; r++) { const row = new THREE.Mesh(new THREE.PlaneGeometry(30, .5), toonMat(r % 2 ? '#7fb84f' : '#b6dc7a')); row.rotation.x = -Math.PI / 2; row.position.set(0, .015, -3 - r * .9); g.add(row); }
      blob(new THREE.BoxGeometry(2, 1.4, 1.6), '#e8b98c', 6, .7, -9); blob(new THREE.ConeGeometry(1.6, 1.1, 4), '#c0533a', 6, 1.95, -9).rotation.y = Math.PI / 4;
    } else if (kind === 'park' || kind === 'plain') {
      [[-4.6, -5], [4.2, -6], [-1.8, -9], [6.5, -9], [-6.8, -8]].forEach(([x, z], i) => { blob(new THREE.CylinderGeometry(.18, .24, 2, 12), '#a8714a', x, 1, z); blob(new THREE.SphereGeometry(1.2, 24, 16), i % 2 ? P[1] : '#5cc46a', x, 2.6, z, 1 + (i % 3) * .15); });
      for (let i = 0; i < 4; i++) blob(new THREE.SphereGeometry(4, 32, 16), i % 2 ? P[1] : '#9be38f', -12 + i * 8, -2.2, -12);
    } else if (kind === 'room' || kind === 'office') {
      const wall = new THREE.Mesh(new THREE.BoxGeometry(30, 12, .5), toonMat(P[0])); wall.position.set(0, 6, -5); wall.receiveShadow = true; g.add(wall);
      const win = new THREE.Mesh(new THREE.PlaneGeometry(3.2, 2.6), new THREE.MeshBasicMaterial({ color: '#bfe8ff' })); win.position.set(-3.2, 4, -4.7); g.add(win);
      blob(new THREE.BoxGeometry(2.6, 1.2, 1.2), P[1], 3.8, .6, -3.6);
      blob(new THREE.CylinderGeometry(.35, .28, .8, 16), '#e98a5c', -5.2, .4, -3.5); blob(new THREE.SphereGeometry(.7, 16, 12), '#5cc46a', -5.2, 1.3, -3.5);
      if (kind === 'office') { blob(new THREE.BoxGeometry(1.3, .9, .12), '#2b2f3a', 3.8, 1.75, -3.6); }
    } else if (kind === 'street') {
      for (let i = 0; i < 6; i++) { const h = 4 + R() * 4; blob(new THREE.BoxGeometry(2.6, h, 2.6), ['#ff9f80', '#9ad4ff', '#ffd36e', '#b9a3ff'][i % 4], -9 + i * 3.6, h / 2, -7); }
    } else if (kind === 'night') {
      const moon = new THREE.Mesh(new THREE.CircleGeometry(1.6, 32), new THREE.MeshBasicMaterial({ color: '#fff4c2' })); moon.position.set(4, 11, -13); g.add(moon);
      for (let i = 0; i < 40; i++) { const st = new THREE.Mesh(new THREE.CircleGeometry(.08 + R() * .08, 6), new THREE.MeshBasicMaterial({ color: '#ffffff' })); st.position.set(-20 + R() * 40, 4 + R() * 18, -13.5); g.add(st); }
    }
    g.userData.sky = P[0]; g.userData.night = kind === 'night'; g.userData.dark = kind === 'cave';
    return g;
  }

  // ---------- retro corridor ----------
  function retroWorld(kind) {
    const g = new THREE.Group(); const R = rng(hash(kind) + 3);
    const wallM = kind === 'cave' ? MAT.stone : kind === 'room' || kind === 'night' ? MAT.rbrick : MAT.tech;
    const add = (m, sx, sy, sz, x, y, z) => { const b = new THREE.Mesh(BOX, m); b.scale.set(sx, sy, sz); b.position.set(x, y, z); g.add(b); return b; };
    const rep = (m, rx, ry) => { const c = m.clone(); c.map = m.map.clone(); c.map.wrapS = c.map.wrapT = THREE.RepeatWrapping; c.map.repeat.set(rx, ry); c.map.needsUpdate = true; return c; };
    // outdoors (ISSUE-225): park / plain / night are a snowy pine forest at night with rocks — a story can leave the corridor
    if (['park', 'plain', 'night', 'forest', 'snow', 'mountain', 'river', 'beach', 'field'].includes(kind)) {
      const grassM = lam(T16.grassTop);
      const groundM = { beach: MAT.sand, mountain: MAT.stone, field: grassM, river: grassM, forest: grassM }[kind] || MAT.snow;
      add(rep(groundM, 12, 20), 40, .2, 60, 0, -.1, -10);
      if (kind === 'river') add(MAT.water, 40, .1, 3.5, 0, .01, -5);
      if (kind === 'beach') add(MAT.water, 60, .1, 30, 0, .01, -22);
      if (kind === 'field') for (let r = 0; r < 8; r++) add(MAT.dirt, 40, .05, .5, 0, .02, -2 - r * 1.2);
      // stepped peaks with snow on top, not one flat wall
      if (kind === 'mountain') for (let i = 0; i < 4; i++) { const cx = -12 + i * 8 + R() * 2, cz = -18 - R() * 4, h = 8 + R() * 5; for (let k = 0; k < 5; k++) { const w = (5 - k) * 1.6; add(k > 3 ? MAT.snow : MAT.stone, w, h / 5, w, cx, h / 10 + k * h / 5, cz); } }
      const snowy = ['park', 'plain', 'night', 'snow'].includes(kind);
      const pine = (x, z, h) => { add(MAT.log, .35, h * .4, .35, x, h * .2, z); for (let i = 0; i < 3; i++) { const w = (1.6 - i * .45) * (h / 3); add(MAT.leaves, w, h * .25, w, x, h * (.42 + i * .2), z); if (snowy) add(MAT.snow, w * .7, .08, w * .7, x, h * (.42 + i * .2) + h * .125, z); } };
      const trees = { beach: 0, field: 4, mountain: 6, river: 12 }[kind] ?? 26;
      for (let i = 0; i < trees; i++) { const side = i % 2 ? 1 : -1, x = side * (3.6 + R() * 7), z = 8 - i * 1.6 - R() * 2; pine(x, z, 3 + R() * 3); }
      for (let i = 0; i < 6; i++) { const r = add(MAT.stone, .6 + R() * .9, .4 + R() * .7, .6 + R(), (R() - .5) * 9, .2, -4 - R() * 18); r.rotation.y = R() * 3; }
      // a cliff and a cave mouth at the far end
      add(MAT.stone, 16, 7, 2, 0, 3.4, -26); add(new THREE.MeshBasicMaterial({ color: '#050507' }), 2.6, 2.4, .1, 0, 1.2, -24.95);
      const moon = add(new THREE.MeshBasicMaterial({ color: '#e8eefc' }), 2.4, 2.4, .1, 6, 11, -30);
      g.userData.sky = '#7fb6e6'; g.userData.night = kind === 'night'; g.userData.outdoor = true;
      return g;
    }
    // a cave is rough stone all round, lit only by the flicker; the others are built corridors
    add(rep(kind === 'cave' ? MAT.stone : MAT.floor, 6, 20), 12, .2, 40, 0, -.1, -6);
    add(rep(kind === 'cave' ? MAT.stone : MAT.ceil, 6, 20), 12, .2, 40, 0, 4.1, -6);
    if (kind === 'cave') for (let i = 0; i < 14; i++) { const st = add(MAT.stone, .4 + R() * .5, .6 + R() * 1.2, .4 + R() * .5, (R() - .5) * 7, 3.6 - R() * .4, -R() * 30 + 5); st.rotation.y = R() * 3; }
    add(rep(wallM, 20, 2), .2, 4.2, 40, -4.4, 2, -6); add(rep(wallM, 20, 2), .2, 4.2, 40, 4.4, 2, -6);
    add(rep(wallM, 5, 2), 9, 4.2, .2, 0, 2, -24);
    // pillars, a lava pit, crates
    for (let z = -20; z < 8; z += 7) { add(rep(kind === 'cave' ? MAT.stone : MAT.rbrick, 1, 2), .8, 4, .8, -3.7, 2, z); add(rep(kind === 'cave' ? MAT.stone : MAT.rbrick, 1, 2), .8, 4, .8, 3.7, 2, z); }
    add(rep(MAT.lava, 2, 2), 3, .05, 3, 1.8, .02, -12);
    for (let i = 0; i < 3; i++) add(MAT.plank, .9, .9, .9, -3 + R() * .6, .45, -5 - i * 5);
    g.userData.sky = '#0b0b0d'; g.userData.night = true;
    return g;
  }

  // ---------- obby worlds (ISSUE-261): a game-like place of smooth plastic parts ----------
  // a grey studded baseplate, bright floating platforms (an obby course), ball-top trees; generic, no game's logo or face
  const plasticCache = {};
  const plastic = col => plasticCache[col] || (plasticCache[col] = new THREE.MeshPhongMaterial({ color: col, shininess: 70, specular: '#4a4a4a' }));
  const studTex = col => { const t = tex(32, (g, n) => { g.fillStyle = col; g.fillRect(0, 0, n, n); g.fillStyle = 'rgba(0,0,0,.16)'; g.beginPath(); g.arc(n / 2 + 1.5, n / 2 + 1.5, n * .3, 0, TAU); g.fill(); g.fillStyle = 'rgba(255,255,255,.22)'; g.beginPath(); g.arc(n / 2, n / 2, n * .3, 0, TAU); g.fill(); g.strokeStyle = 'rgba(0,0,0,.08)'; g.strokeRect(.5, .5, n - 1, n - 1); }, false); t.wrapS = t.wrapT = THREE.RepeatWrapping; return t; };
  function obbyWorld(kind) {
    const g = new THREE.Group(); const R = rng(hash(kind) + 5);
    const P = { room: ['#d9e4ef', '#a3a2a5'], office: ['#e6eef7', '#c7c9cf'], street: ['#9fd3ff', '#6b6e73'], park: ['#9fd3ff', '#4b974b'], plain: ['#9fd3ff', '#a3a2a5'], night: ['#1b2142', '#55585e'],
      forest: ['#a9dcff', '#3f8a3f'], hill: ['#a9dcff', '#4b974b'], snow: ['#dfeefc', '#f2f5f8'], mountain: ['#b8d9f5', '#8a8d91'], river: ['#a9dcff', '#4b974b'], cave: ['#1d1a22', '#4d4a52'], beach: ['#9fe0ff', '#e8d59a'], field: ['#b5e3ff', '#7fbf4a'] }[kind] || ['#9fd3ff', '#a3a2a5'];
    const add = (col, sx, sy, sz, x, y, z, m) => { const b = new THREE.Mesh(BOX, m || plastic(col)); b.scale.set(sx, sy, sz); b.position.set(x, y, z); b.castShadow = true; b.receiveShadow = true; g.add(b); return b; };
    // the baseplate: one stud a world unit
    const st = studTex(P[1]); st.repeat.set(40, 40);
    const base = new THREE.Mesh(new THREE.BoxGeometry(40, .4, 40), new THREE.MeshLambertMaterial({ map: st })); base.position.set(0, -.2, -8); base.receiveShadow = true; g.add(base);
    const bright = ['#e8402a', '#2f8cff', '#f5cd30', '#3fbf5a', '#b35cff', '#ff8a1f'];
    if (kind === 'room' || kind === 'office' || kind === 'cave') {
      const wall = kind === 'cave' ? '#3a3640' : P[0];
      add(wall, 30, 10, .4, 0, 5, -6); add(wall, .4, 10, 14, -9, 5, 0); add(wall, .4, 10, 14, 9, 5, 0);
      if (kind !== 'cave') { add('#bfe8ff', 3, 2.2, .1, -3.4, 3.6, -5.75, new THREE.MeshBasicMaterial({ color: '#bfe8ff' })); add('#8a5a3a', 2.8, .3, 1.2, 3.6, 1, -4.4); add('#8a5a3a', .25, 1, .25, 2.4, .5, -4.4); add('#8a5a3a', .25, 1, .25, 4.8, .5, -4.4); }
      if (kind === 'office') add('#1d232b', 1.3, .85, .1, 3.6, 1.62, -4.6);
      if (kind === 'cave') for (let i = 0; i < 8; i++) add('#5a5560', .5 + R() * .6, 1 + R() * 1.5, .5 + R() * .6, (R() - .5) * 14, 7.5 - R(), -2 - R() * 3);
    } else {
      // ISSUE-270: nothing floats unless the scene asks — the floating obby course (bright steps in the sky) only
      // where the place IS an obby course; elsewhere the parts stand on the ground
      if (kind === 'obby' || kind === 'course') {
        for (let i = 0; i < 7; i++) { const x = -7 + i * 2.3, y = .5 + i * .55 + Math.sin(i) * .2; add(bright[i % 6], 1.4, .35, 1.4, x, y, -7.5 - (i % 2) * 1.2); }
        add('#ffffff', 2.2, .3, 2.2, 8.6, 4.3, -8); add('#3fbf5a', 1.6, .08, 1.6, 8.6, 4.5, -8, new THREE.MeshBasicMaterial({ color: '#57e07a' }));
      }
      // a hill (ISSUE-270, the brief's "เนิน"): stacked green plates rising behind the stage to a crest on the right,
      // a big ball-top tree on top, all resting on what is under it
      if (kind === 'hill') {
        for (let k = 0; k < 7; k++) { const w = 44 - k * 5.6, d = 18 - k * 2.4; add(k % 2 ? '#4b974b' : '#57a957', w, .8, d, 3 + k * .9, .4 + k * .8, -24 + k * .2); }
        const tx = 3 + 6 * .9, ty = 7 * .8, tz = -23.8; add('#7a4a2a', .7, 2.6, .7, tx, ty + 1.3, tz);
        const crown = new THREE.Mesh(new THREE.SphereGeometry(2, 20, 14), plastic('#3f9a48')); crown.position.set(tx, ty + 3.6, tz); crown.castShadow = true; g.add(crown);
      }
      add('#e8402a', 6, .3, .3, 0, .15, -4.2);           // a red strip at the course's edge
      // ball-top trees and a few parts lying about
      const nTree = kind === 'beach' ? 2 : kind === 'field' ? 3 : 6;
      for (let i = 0; i < nTree; i++) { const x = (i % 2 ? 1 : -1) * (4.6 + R() * 5), z = -3 - R() * 7, h = 1.4 + R(); add('#7a4a2a', .45, h, .45, x, h / 2, z); const ball = new THREE.Mesh(new THREE.SphereGeometry(1.05, 20, 14), plastic(kind === 'snow' ? '#e9f1f7' : '#3f9a48')); ball.position.set(x, h + .7, z); ball.castShadow = true; g.add(ball); }
      for (let i = 0; i < 4; i++) { const b = add(bright[(i + 2) % 6], .6 + R() * .5, .6 + R() * .5, .6 + R() * .5, (R() - .5) * 12, .3, -2.5 - R() * 3); b.rotation.y = R() * 3; }
      if (kind === 'river' || kind === 'beach') add('#2f8cff', 40, .1, kind === 'beach' ? 14 : 3, 0, .02, kind === 'beach' ? -16 : -5.6, new THREE.MeshPhongMaterial({ color: '#2f8cff', transparent: true, opacity: .8, shininess: 90 }));
      if (kind === 'mountain') for (let i = 0; i < 3; i++) for (let k = 0; k < 4; k++) add(k === 3 ? '#f2f5f8' : '#8a8d91', 6 - k * 1.4, 1.6, 6 - k * 1.4, -9 + i * 9, .8 + k * 1.6, -16);
      if (kind === 'street') for (let i = 0; i < 5; i++) { const h = 3 + R() * 4; add(bright[i % 6], 2.6, h, 2.6, -8 + i * 4, h / 2, -12); }
      // clouds drift high and far: soft white puffs, not grey planks
      const cm = new THREE.MeshLambertMaterial({ color: '#ffffff', emissive: '#bbbbbb', transparent: true, opacity: .92 });
      for (let i = 0; i < 5; i++) {
        const c = new THREE.Group(), n = 3 + (R() * 2 | 0);
        for (let j = 0; j < n; j++) { const b = new THREE.Mesh(new THREE.SphereGeometry(1, 14, 10), cm); b.scale.set(1.4 + R() * .8, .8 + R() * .4, 1); b.position.set((j - n / 2) * 1.5, j % 2 ? .4 : 0, 0); c.add(b); }
        c.position.set(0, 14 + R() * 4, -30 - R() * 8); c.userData.bx = R() * 50; c.userData.drift = .3 + R() * .3; g.add(c);
      }
    }
    g.userData.sky = P[0]; g.userData.night = kind === 'night'; g.userData.dark = kind === 'cave';
    return g;
  }

  const worlds = {};
  function world(kind) {
    if (!worlds[kind]) {
      const g = worlds[kind] = (TOON ? toonWorld : RETRO ? retroWorld : OBBY ? obbyWorld : blockWorld)(kind); scene.add(g);
      // ISSUE-272: on a hill the trees and bits near the stage stand ON the slope (they were buried in it, or showed
      // through it as a green block over the start flag); the far hill and the big floor plate stay where they are
      if (kind === 'hill' && !RETRO) {
        const bb = new THREE.Box3(), sz = new THREE.Vector3();
        g.children.slice().forEach(o => {
          if (o.userData.drift || o.position.z < -14) return;
          bb.setFromObject(o).getSize(sz); if (sz.x > 12 || sz.z > 12) return;
          // the loose toy parts and the course strip have no place on a grassy hill
          if (OBBY && o.isMesh && o.position.y < 1 && sz.y < 1.3 && sz.x < 7) { g.remove(o); return; }
          o.position.y += rampY(o.position.x);
        });
      }
    }
    for (const k in worlds) worlds[k].visible = k === kind;
    return worlds[kind];
  }

  // ---------- light ----------
  const hemi = new THREE.HemisphereLight('#ffffff', '#8a7a66', TOON ? 1.6 : 1.3); scene.add(hemi);
  const sun = new THREE.DirectionalLight('#fff6e0', TOON ? 2.2 : 2.4); sun.position.set(-6, 14, 9); sun.castShadow = !RETRO;
  sun.shadow.mapSize.set(1024, 1024); Object.assign(sun.shadow.camera, { left: -12, right: 12, top: 12, bottom: -6, near: 1, far: 40 }); sun.shadow.bias = -.0015; sun.shadow.normalBias = .02;
  scene.add(sun);
  const lamp = new THREE.PointLight('#ffcf7a', 0, 14, 1.6); lamp.position.set(0, 3.6, 2); scene.add(lamp);

  // ---------- people ----------
  const SKIN = ['#f1c27d', '#e0ac69', '#ffdbac', '#c68642', '#f6d0b1', '#8d5524'];
  const HAIR = ['#3a2a22', '#1e1b1a', '#7a4a22', '#d9a441', '#3a2a22', '#111111'];
  const faceCache = {};
  function pixelFace(ch, f) {
    const key = ch.idx + '|' + [f.eyes, f.mouth, f.blink > .5 ? 1 : 0, f.browAng || 0, f.browUp || 0, f.blush ? 1 : 0, f.tear ? 1 : 0, (f.look || [0, 0]).join(','), f.mouth === 'o' ? Math.round((f.open || 1) * 2) : 0].join('|');
    if (faceCache[key]) return faceCache[key];
    const sp = ch.species && window.SPECIES ? window.SPECIES[ch.species] : null;
    const skin = sp ? sp.fur : SKIN[ch.idx % 6], hair = sp ? sp.dark : HAIR[ch.idx % 6];
    const t = tex(16, (g) => {
      const px = (x, y, col, w = 1, h = 1) => { g.fillStyle = col; g.fillRect(x, y, w, h); };
      if (sp) return animalFace(g, px, sp, ch, f);
      noisy(g, 16, skin, .08, 30 + ch.idx);
      px(0, 0, hair, 16, 3); px(0, 3, hair, 2, 3); px(14, 3, hair, 2, 3); if (ch.hair === 'long') { px(0, 6, hair, 1, 8); px(15, 6, hair, 1, 8); }
      const dark = '#2a1d1a', eyes = f.eyes || 'normal', blink = f.blink > .5;
      const lx = (f.look && f.look[0] > .2) ? 1 : (f.look && f.look[0] < -.2) ? -1 : 0, ly = (f.look && f.look[1] > .3) ? 1 : 0;
      const brow = f.browAng || 0;
      for (const [x0, sd] of [[3, -1], [10, 1]]) {
        // brows: tilted for angry (+) or sad (−)
        const yb = 5 - (f.browUp ? 1 : 0);
        if (brow > .1) { px(x0, yb + (sd < 0 ? 0 : 1), dark, 1, 1); px(x0 + 1, yb, dark, 1, 1); px(x0 + 2, yb + (sd < 0 ? 1 : 0), dark, 1, 1); }
        else if (brow < -.1) { px(x0, yb + (sd < 0 ? 1 : 0), dark, 1, 1); px(x0 + 1, yb, dark, 1, 1); px(x0 + 2, yb + (sd < 0 ? 0 : 1), dark, 1, 1); }
        else px(x0, yb, dark, 3, 1);
        if (blink || eyes === 'half') { px(x0, 8, dark, 3, 1); if (eyes === 'half' && !blink) px(x0 + 1 + (sd < 0 ? 1 : 0), 7, '#ffffff', 1, 1); continue; }
        if (eyes === 'happy') { px(x0, 8, dark); px(x0 + 1, 7, dark); px(x0 + 2, 8, dark); continue; }
        if (eyes === 'spiral') { px(x0, 6, dark); px(x0 + 2, 6, dark); px(x0 + 1, 7, dark); px(x0, 8, dark); px(x0 + 2, 8, dark); continue; }
        if (eyes === 'wide') { px(x0, 6, '#ffffff', 3, 3); px(x0 + 1, 7, dark); continue; }
        px(x0, 7, '#ffffff', 3, 2); px(x0 + 1 + lx, 7 + ly, '#3b6fd1', 1, 2 - ly); px(x0 + 1 + lx, 7 + ly, dark, 1, 1);
      }
      if (f.blush) { px(2, 10, '#f08a8a', 2, 1); px(12, 10, '#f08a8a', 2, 1); }
      if (f.tear) { px(3, 9, '#5ab0ff', 1, 3); }
      const m = f.mouth || 'smile', mouth = '#6b2b2b';
      if (m === 'smile') { px(5, 11, mouth); px(10, 11, mouth); px(6, 12, mouth, 4, 1); }
      else if (m === 'grin' || m === 'teeth') { px(5, 11, mouth, 6, 3); px(6, 11, '#ffffff', 4, 1); }
      else if (m === 'frown') { px(6, 11, mouth, 4, 1); px(5, 12, mouth); px(10, 12, mouth); }
      else if (m === 'flat') px(6, 12, mouth, 4, 1);
      else if (m === 'smirk') { px(6, 12, mouth, 4, 1); px(10, 11, mouth); }
      else if (m === 'o') { const h = clamp(Math.round(f.open || 1), 1, 3); px(7, 11, mouth, 2, h); }
    });
    faceCache[key] = t; return t;
  }
  // ISSUE-267: an animal's face is its own, not the human face with fur colours (a turtle read as a green person with
  // hair): round eyes with a shine, and per species a beak (shell), a pink nose with teeth and whiskers (rabbit), a snout
  function animalFace(g, px, sp, ch, f) {
    if (OBBY) { g.fillStyle = sp.fur; g.fillRect(0, 0, 16, 16); } else noisy(g, 16, sp.fur, .07, 31 + ch.idx);
    const dark = '#1d1a1e', eyes = f.eyes || 'normal', blink = f.blink > .5, turtle = !!sp.shell, rabbit = ch.species === 'rabbit';
    // a lighter muzzle (a turtle only has a pale chin)
    if (turtle) px(0, 13, sp.light, 16, 3); else px(3, 9, sp.light, 10, 5);
    const ey = turtle ? 5 : 5, xs = turtle ? [1, 12] : [3, 10];
    for (const x0 of xs) {
      if (blink || eyes === 'half') { px(x0, ey + 2, dark, 3, 1); continue; }
      if (eyes === 'happy') { px(x0, ey + 2, dark); px(x0 + 1, ey + 1, dark); px(x0 + 2, ey + 2, dark); continue; }
      if (eyes === 'spiral') { px(x0, ey, dark); px(x0 + 2, ey, dark); px(x0 + 1, ey + 1, dark); px(x0, ey + 2, dark); px(x0 + 2, ey + 2, dark); continue; }
      const big = eyes === 'wide' ? 1 : 0;
      px(x0 - big, ey - big, dark, 3 + big, 3 + big); px(x0 + 1, ey, '#ffffff');
    }
    const brow = f.browAng || 0;
    if (Math.abs(brow) > .1) for (const [x0, sd] of [[xs[0], -1], [xs[1], 1]]) { const up = brow > 0 ? (sd < 0 ? 0 : 1) : (sd < 0 ? 1 : 0); px(x0, ey - 2 + up, sp.dark, 1, 1); px(x0 + 1, ey - 2, sp.dark, 1, 1); px(x0 + 2, ey - 2 + 1 - up, sp.dark, 1, 1); }
    if (f.blush) { px(1, 10, '#f08a8a', 2, 1); px(13, 10, '#f08a8a', 2, 1); }
    if (f.tear) { px(xs[0], ey + 3, '#5ab0ff', 1, 3); }
    const m = f.mouth || 'smile';
    if (turtle) {
      // nostrils and a beak line that curves with the mood
      px(7, 8, sp.dark); px(9, 8, sp.dark);
      if (m === 'o') { px(6, 11, '#3a2a22', 4, clamp(Math.round(f.open || 1), 1, 2)); }
      else if (m === 'frown') { px(3, 11, sp.dark, 10, 1); px(2, 12, sp.dark); px(13, 12, sp.dark); }
      else { px(3, 11, sp.dark, 10, 1); px(2, 10, sp.dark); px(13, 10, sp.dark); }
      return;
    }
    // nose, mouth, teeth, whiskers
    px(7, 8, sp.nose || '#1d1a1e', 2, 2);
    if (m === 'o') px(7, 11, '#6b2b2b', 2, clamp(Math.round(f.open || 1), 1, 3));
    else if (m === 'frown') { px(6, 12, '#6b2b2b', 4, 1); px(5, 13, '#6b2b2b'); px(10, 13, '#6b2b2b'); }
    else { px(7, 10, '#6b2b2b', 2, 1); px(6, 11, '#6b2b2b'); px(9, 11, '#6b2b2b'); }
    if (sp.teeth && m !== 'o') px(7, 11, '#ffffff', 2, 2);
    if (sp.whisk || rabbit) { px(0, 9, '#8a8078', 4, 1); px(0, 11, '#8a8078', 4, 1); px(12, 9, '#8a8078', 4, 1); px(12, 11, '#8a8078', 4, 1); }
  }
  const toonFaceCache = {};
  function toonFace(ch, f, st) {
    const key = ch.idx + '|' + JSON.stringify([f.eyes, f.mouth, f.blink > .5, f.browAng, f.browUp, f.blush, f.tear, f.look, f.mouth === 'o' ? Math.round((f.open || 1) * 3) : 0, f.browOne]);
    if (toonFaceCache[key]) return toonFaceCache[key];
    const t = tex(256, (g, n) => { g.translate(n / 2, n / 2); g.scale(n / .44, n / .44); drawFace(g, 0, 0, .19, f, st); }, false);
    toonFaceCache[key] = t; return t;
  }
  const rigs = {};
  function limbBox(w, h, mat, y0) { const m = new THREE.Mesh(BOX, mat); m.scale.set(w, h, w); m.position.y = -h / 2 + (y0 || 0); m.castShadow = true; return m; }
  function rigFor(ch) {
    if (rigs[ch.id]) return rigs[ch.id];
    if (ch.species && window.SPECIES && window.SPECIES[ch.species]) return beastRig(ch);
    const r = { root: new THREE.Group(), body: new THREE.Group(), head: new THREE.Group(), arms: {}, legs: {}, hands: {} };
    r.root.add(r.body);
    if (TOON) {
      const shirt = toonMat(ch.col), skin = toonMat('#ffe0c7'), pants = toonMat('#3a3f6b'), shoe = toonMat('#2a2433');
      const torso = outlined(new THREE.CapsuleGeometry(.34, .42, 8, 20), shirt); torso.position.y = 1.05; r.body.add(torso);
      r.head.position.y = 1.62; r.body.add(r.head);
      const hd = outlined(new THREE.SphereGeometry(.42, 32, 24), skin, 1.05); hd.position.y = .22; r.head.add(hd);
      if (ch.hair !== 'none' || ch.idx % 2 === 0) { const hair = outlined(new THREE.SphereGeometry(.43, 24, 16, 0, TAU, 0, 1.2), toonMat(HAIR[ch.idx % 6]), 1.04); hair.position.y = .24; r.head.add(hair); }
      if (ch.hat === 'cap' || ch.hat === 'beret' || ch.hat === 'bowler' || ch.hat === 'top') { const hat = outlined(new THREE.CylinderGeometry(.3, .36, ch.hat === 'top' ? .5 : .2, 20), toonMat(ch.hat === 'cap' ? ch.col : '#2a2a3a')); hat.position.y = .66; r.head.add(hat); }
      // the face is painted on a curved patch of the head, so it turns with it instead of floating
      const face = new THREE.Mesh(new THREE.SphereGeometry(.428, 32, 24, Math.PI / 2 - 1.05, 2.1, Math.PI / 2 - 1.05, 2.1), new THREE.MeshBasicMaterial({ transparent: true, depthWrite: false }));
      face.position.set(0, .22, 0); r.head.add(face); r.face = face;
      for (const side of [-1, 1]) {
        const sh = new THREE.Group(); sh.position.set(side * .36, 1.36, 0); r.body.add(sh);
        const up = outlined(new THREE.CapsuleGeometry(.075, .2, 4, 10), shirt); up.position.y = -.14; sh.add(up);
        const el = new THREE.Group(); el.position.y = -.28; sh.add(el);
        const lo = outlined(new THREE.CapsuleGeometry(.07, .18, 4, 10), skin); lo.position.y = -.12; el.add(lo);
        const hand = outlined(new THREE.SphereGeometry(.1, 14, 10), toonMat('#ffffff')); hand.position.y = -.28; el.add(hand);
        r.arms[side] = [sh, el]; r.hands[side] = hand;
        const hip = new THREE.Group(); hip.position.set(side * .15, .66, 0); r.body.add(hip);
        const th = outlined(new THREE.CapsuleGeometry(.09, .2, 4, 10), pants); th.position.y = -.15; hip.add(th);
        const kn = new THREE.Group(); kn.position.y = -.3; hip.add(kn);
        const sn = outlined(new THREE.CapsuleGeometry(.085, .18, 4, 10), pants); sn.position.y = -.13; kn.add(sn);
        const ft = outlined(new THREE.SphereGeometry(.14, 14, 10), shoe); ft.scale.set(1, .6, 1.4); ft.position.set(0, -.3, .06); kn.add(ft);
        r.legs[side] = [hip, kn];
      }
    } else if (OBBY) {
      // ISSUE-261: an R6-style avatar: six rigid parts (head, torso, two arms, two legs) that swing from the shoulder
      // and hip, no elbows or knees; smooth plastic colours; an expressive drawn face (not any game's default face)
      const u = .37, skin = plastic(SKIN[ch.idx % 6]), shirt = plastic(ch.col), pants = plastic(['#2b3a67', '#3a3a40', '#4a3326', '#1f5a44', '#5a2b4a', '#2a2a2a'][ch.idx % 6]);
      const torso = new THREE.Mesh(BOX, shirt); torso.scale.set(2 * u, 2 * u, u); torso.position.y = 3 * u; torso.castShadow = true; r.body.add(torso);
      if (ch.tie) { const tie = new THREE.Mesh(BOX, plastic('#1e1e2a')); tie.scale.set(.08, 1.2 * u, .02); tie.position.set(0, 3.2 * u, u / 2 + .01); r.body.add(tie); }
      r.head.position.y = 4 * u; r.body.add(r.head);
      const hd = new THREE.Mesh(new THREE.CylinderGeometry(.6 * u, .6 * u, u, 28), skin); hd.position.y = u * .55; hd.castShadow = true; r.head.add(hd);
      for (const yy of [0, 1]) { const cap = new THREE.Mesh(new THREE.SphereGeometry(.6 * u, 28, 8, 0, TAU, yy ? Math.PI / 2 : 0, Math.PI / 2), skin); cap.scale.y = .28; cap.position.y = u * .55 + (yy ? -u / 2 : u / 2); r.head.add(cap); }
      if (ch.hair !== 'none' && !(ch.hat && ch.hat !== 'none')) { const hair = new THREE.Mesh(new THREE.CylinderGeometry(.63 * u, .63 * u, u * .38, 28, 1, false, Math.PI * .25, Math.PI * 1.5), plastic(HAIR[ch.idx % 6])); hair.rotation.y = Math.PI; hair.position.y = u * .9; r.head.add(hair); const top = new THREE.Mesh(new THREE.CylinderGeometry(.63 * u, .63 * u, u * .14, 28), hair.material); top.position.y = u * 1.12; r.head.add(top); }
      if (ch.hat && ch.hat !== 'none') { const hat = new THREE.Mesh(new THREE.CylinderGeometry(.66 * u, .66 * u, ch.hat === 'top' ? u * .8 : u * .3, 28), plastic(ch.hat === 'cap' ? ch.col : '#2a2a3a')); hat.position.y = u * (ch.hat === 'top' ? 1.4 : 1.15); hat.castShadow = true; r.head.add(hat); if (ch.hat === 'cap') { const bill = new THREE.Mesh(BOX, hat.material); bill.scale.set(u * .9, .04, u * .6); bill.position.set(0, u * 1.02, u * .7); r.head.add(bill); } }
      const face = new THREE.Mesh(new THREE.PlaneGeometry(1.25 * u, 1.25 * u), new THREE.MeshBasicMaterial({ transparent: true, depthWrite: false }));
      face.position.set(0, u * .55, .6 * u + .004); r.head.add(face); r.face = face;
      for (const side of [-1, 1]) {
        const sh = new THREE.Group(); sh.position.set(side * 1.5 * u, 3.85 * u, 0); r.body.add(sh);
        const arm = new THREE.Mesh(BOX, skin); arm.scale.set(u * .98, 2 * u, u * .98); arm.position.y = -.85 * u; arm.castShadow = true; sh.add(arm);
        const sleeve = new THREE.Mesh(BOX, shirt); sleeve.scale.set(u, .7 * u, u); sleeve.position.y = -.2 * u; sh.add(sleeve);
        const el = new THREE.Group(); el.position.y = -1.85 * u; sh.add(el);
        const hand = new THREE.Object3D(); el.add(hand);
        r.arms[side] = [sh, el]; r.hands[side] = hand;
        const hip = new THREE.Group(); hip.position.set(side * .5 * u, 2 * u, 0); r.body.add(hip);
        const leg = new THREE.Mesh(BOX, pants); leg.scale.set(u * .98, 2 * u, u); leg.position.y = -u; leg.castShadow = true; hip.add(leg);
        const kn = new THREE.Group(); kn.position.y = -2 * u; hip.add(kn);
        r.legs[side] = [hip, kn];
      }
      // dust puffs for the footsteps (a marker on each contact, like an animation event)
      r.dust = [];
      for (let i = 0; i < 6; i++) { const d = new THREE.Mesh(BOX, new THREE.MeshLambertMaterial({ color: '#e4e0d8', transparent: true, opacity: .8, depthWrite: false })); d.visible = false; scene.add(d); r.dust.push(d); }
      r.obby = true;
    } else {
      const skinCol = SKIN[ch.idx % 6];
      const shirt = new THREE.MeshLambertMaterial({ map: tex(8, (g, n) => noisy(g, n, ch.col, .12, 40 + ch.idx)) });
      const skin = new THREE.MeshLambertMaterial({ map: tex(8, (g, n) => noisy(g, n, skinCol, .06, 50 + ch.idx)) });
      const pants = new THREE.MeshLambertMaterial({ map: tex(8, (g, n) => { noisy(g, n, RETRO ? '#3a3a40' : '#34478f', .12, 60 + ch.idx); g.fillStyle = '#3a3030'; g.fillRect(0, n - 2, n, 2); }) });
      const hairM = new THREE.MeshLambertMaterial({ map: tex(8, (g, n) => noisy(g, n, HAIR[ch.idx % 6], .15, 70 + ch.idx)) });
      const sideM = new THREE.MeshLambertMaterial({ map: tex(16, (g, n) => { noisy(g, n, skinCol, .06, 80 + ch.idx); noisy(g, n, HAIR[ch.idx % 6], .15, 81, 0, 0, n, 5); }) });
      const faceM = new THREE.MeshLambertMaterial({ map: pixelFace(ch, { eyes: 'normal', mouth: 'smile' }) });
      const torso = new THREE.Mesh(BOX, shirt); torso.scale.set(.5, .72, .27); torso.position.y = 1.11; torso.castShadow = true; r.body.add(torso);
      if (ch.tie) { const tie = new THREE.Mesh(BOX, new THREE.MeshLambertMaterial({ color: '#1e1e2a' })); tie.scale.set(.08, .45, .02); tie.position.set(0, 1.22, .14); r.body.add(tie); }
      r.head.position.y = 1.47; r.body.add(r.head);
      const hd = new THREE.Mesh(BOX, [sideM, sideM, hairM, skin, faceM, hairM]); hd.scale.set(.52, .52, .52); hd.position.y = .26; hd.castShadow = true; r.head.add(hd); r.faceM = faceM;
      if (ch.hat && ch.hat !== 'none') { const hat = new THREE.Mesh(BOX, new THREE.MeshLambertMaterial({ color: ch.hat === 'cap' ? ch.col : '#2a2a3a' })); hat.scale.set(.56, ch.hat === 'top' ? .4 : .14, .56); hat.position.y = .58 + (ch.hat === 'top' ? .13 : 0); hat.castShadow = true; r.head.add(hat); if (ch.hat === 'cap') { const bill = new THREE.Mesh(BOX, hat.material); bill.scale.set(.5, .05, .22); bill.position.set(0, .53, .34); r.head.add(bill); } }
      for (const side of [-1, 1]) {
        const sh = new THREE.Group(); sh.position.set(side * .37, 1.43, 0); r.body.add(sh);
        sh.add(limbBox(.23, .36, shirt));
        const el = new THREE.Group(); el.position.y = -.36; sh.add(el);
        el.add(limbBox(.23, .36, skin));
        const hand = new THREE.Object3D(); hand.position.y = -.36; el.add(hand);
        r.arms[side] = [sh, el]; r.hands[side] = hand;
        const hip = new THREE.Group(); hip.position.set(side * .125, .75, 0); r.body.add(hip);
        hip.add(limbBox(.25, .38, pants));
        const kn = new THREE.Group(); kn.position.y = -.38; hip.add(kn);
        kn.add(limbBox(.25, .37, pants));
        r.legs[side] = [hip, kn];
      }
    }
    scene.add(r.root); rigs[ch.id] = r; return r;
  }
  // ---------- animals on four legs (ISSUE-224) ----------
  // the same species as the 2D engine (window.SPECIES): body along the way it faces, the head turned to the camera
  function beastRig(ch) {
    const sp = window.SPECIES[ch.species], k = sp.bulk, Lg = .3 * sp.leg * (ch.species === 'rabbit' && !TOON ? .7 : 1), H = 2 * Lg;
    const r = { root: new THREE.Group(), body: new THREE.Group(), head: new THREE.Group(), tail: new THREE.Group(), beast: true, legs4: [], arms: {}, legs: {}, hands: {} };
    r.root.add(r.body);
    const mat = (col, seed) => TOON ? toonMat(col) : OBBY ? plastic(col) : new THREE.MeshLambertMaterial({ map: tex(8, (g, n) => noisy(g, n, col, .14, seed)) });
    const fur = mat(sp.fur, 90 + ch.idx), light = mat(sp.light, 91 + ch.idx), dark = mat(sp.dark, 92 + ch.idx), nose = mat('#1d1a1e', 93);
    // a box in the block looks, a rounded shape with an outline in the toon look
    const part = (w, h, d, m, round) => {
      if (!TOON) { const b = new THREE.Mesh(BOX, m); b.scale.set(w, h, d); b.castShadow = true; return b; }
      let geo;
      if (round === 'ball') geo = new THREE.SphereGeometry(.5, 20, 14);
      else { const rad = Math.min(w, h) / 2, len = Math.max(.001, Math.max(w, h, d) - rad * 2); geo = new THREE.CapsuleGeometry(rad, len, 6, 14); }
      const o = outlined(geo, m, 1.06);
      if (round === 'ball') o.scale.set(w, h, d);
      else if (d >= w && d >= h) o.rotation.x = Math.PI / 2;
      else if (w > h) o.rotation.z = Math.PI / 2;
      return o;
    };
    const bunny = ch.species === 'rabbit' && !TOON;
    const body = part(.4 * k, .36 * k, (bunny ? .72 : 1.0) * k, fur); body.position.y = H + .16 * k; r.body.add(body);
    if (bunny) { const rump = part(.5 * k, .46 * k, .42 * k, fur); rump.position.set(0, H + .22 * k, -.24 * k); r.body.add(rump); }
    // ISSUE-233: a turtle's shell over the body, a cow's spots
    if (sp.shell && TOON) {
      const sh = part(.78 * k, .5 * k, 1.12 * k, mat(sp.shell, 95 + ch.idx), 'ball'); sh.position.y = H + .24 * k; r.body.add(sh);
      const rim = part(.82 * k, .08 * k, 1.16 * k, light, 'ball'); rim.position.y = H + .04 * k; r.body.add(rim);
    } else if (sp.shell) {
      // ISSUE-267: a dome of plates, not a box: a hemisphere (Obby) or three stepped tiers (Blockfilm/Retro)
      const plates = tex(OBBY ? 64 : 16, (g, n) => {
        g.fillStyle = sp.shell; g.fillRect(0, 0, n, n); if (!OBBY) noisy(g, n, sp.shell, .12, 96 + ch.idx);
        g.strokeStyle = sp.dark; g.lineWidth = Math.max(1, n / 24);
        const c = n / 4; for (let row = 0; row < 4; row++) for (let col = 0; col < 3; col++) { const x = (col + (row % 2 ? .5 : 0)) * n / 3, y = row * c; g.beginPath(); for (let a = 0; a < 6; a++) { const ang = a * Math.PI / 3; g.lineTo(x + Math.cos(ang) * c * .55, y + Math.sin(ang) * c * .55); } g.closePath(); g.stroke(); }
      }, !OBBY);
      const shM = OBBY ? new THREE.MeshPhongMaterial({ map: plates, shininess: 40 }) : new THREE.MeshLambertMaterial({ map: plates });
      if (OBBY) {
        const dome = new THREE.Mesh(new THREE.SphereGeometry(.5, 28, 14, 0, TAU, 0, Math.PI / 2), shM); dome.scale.set(.9 * k, .7 * k, 1.2 * k); dome.position.y = H + .06 * k; dome.castShadow = true; r.body.add(dome);
      } else {
        [[.9, .14, 1.2, 0], [.72, .14, .98, .14], [.48, .12, .68, .28]].forEach(([w, h, d, y]) => { const b = part(w * k, h * k, d * k, shM); b.position.y = H + .06 * k + y * k + h * k / 2; r.body.add(b); });
      }
      const rim = part(.94 * k, .07 * k, 1.24 * k, mat(sp.dark, 97)); rim.position.y = H + .05 * k; r.body.add(rim);
    }
    if (sp.spots) for (const [sx, sz] of [[.21, -.2], [-.21, .15], [.21, .25]]) { const sp2 = part(.03, .16 * k, .2 * k, dark); sp2.position.set(sx * k, H + .2 * k, sz * k); r.body.add(sp2); }
    const belly = part(.34 * k, .12 * k, .8 * k, light); belly.position.set(0, H + .02 * k, 0); r.body.add(belly);
    if (sp.saddle) { const sd = part(.3 * k, .08 * k, .55 * k, dark); sd.position.set(0, H + .34 * k, -.05); r.body.add(sd); }
    if (sp.stripes) for (let i = 0; i < 4; i++) { const st = part(.42 * k, .05, .05, dark); st.position.set(0, H + .3 * k, -.3 * k + i * .18 * k); r.body.add(st); }
    // head on a short neck at the front
    r.head.position.set(0, H + .36 * k, .5 * k); r.body.add(r.head);
    let hs = .38 * Math.sqrt(k);
    if (ch.species === 'rabbit' && !TOON) hs *= .85;
    if (sp.shell && !TOON) {
      hs *= .78; r.head.position.set(0, H + .16 * k, .74 * k);
      const neck = part(hs * .55, hs * .5, .3 * k, fur); neck.position.set(0, H + .12 * k, .6 * k); r.body.add(neck);
    }
    const faceMat = OBBY ? new THREE.MeshPhongMaterial({ shininess: 40 }) : mat(sp.fur, 94);   // ISSUE-267: never a shared plastic
    const hd = TOON ? part(hs, hs, hs, fur, 'ball') : new THREE.Mesh(BOX, [fur, fur, fur, light, faceMat, fur]);
    if (!TOON) { hd.scale.set(hs, sp.shell ? hs * .82 : hs, sp.shell ? hs * 1.2 : hs); hd.castShadow = true; }
    hd.position.y = hs * .3; r.head.add(hd); r.headMesh = hd;
    if (TOON) {
      const face = new THREE.Mesh(new THREE.SphereGeometry(hs * .51, 32, 24, Math.PI / 2 - 1.05, 2.1, Math.PI / 2 - 1.05, 2.1), new THREE.MeshBasicMaterial({ transparent: true, depthWrite: false }));
      face.position.y = hs * .3; r.head.add(face); r.face = face;
    } else r.faceM = hd.material[4];
    const ml = .08 + .2 * sp.snout;
    if (sp.trunk) {
      const tr = part(hs * .22, hs * 1.1, hs * .22, fur); tr.position.set(0, -hs * .35, hs * .6); tr.rotation.x = .25; r.head.add(tr);
    } else if (sp.pignose) {
      const pn = part(hs * .38, hs * .3, .1, mat('#e98a9a', 96), 'ball'); pn.position.set(0, hs * .14, hs * .55); r.head.add(pn);
    } else if (!TOON && (sp.shell || ch.species === 'rabbit')) {
      // ISSUE-267: no snout box: on a turtle it made a bear, on a rabbit a dog; the face carries the beak or the nose
    } else {
      const muzzle = part(hs * .5, hs * .36, ml, light); muzzle.position.set(0, hs * .14, hs * .5 + ml * .4); r.head.add(muzzle);
      const nz = part(hs * .2, hs * .14, .06, nose, 'ball'); nz.position.set(0, hs * .25, hs * .5 + ml * .9); r.head.add(nz);
    }
    if (sp.mane) { const mn = part(hs * 1.6, hs * 1.6, hs * .5, mat(sp.mane, 97), 'ball'); mn.position.set(0, hs * .3, -hs * .2); r.head.add(mn); }
    if (sp.horns || sp.antlers) for (const sx of [-1, 1]) {
      const hn = part(.05, hs * (sp.antlers ? .8 : .4), .05, mat(sp.horns || '#c8a77a', 98)); hn.position.set(sx * hs * .25, hs * (sp.antlers ? 1.0 : .8), 0); hn.rotation.z = -sx * .35; r.head.add(hn);
      if (sp.antlers) { const br = part(.04, hs * .4, .04, hn.material || mat('#c8a77a', 98)); br.position.set(sx * hs * .45, hs * 1.05, 0); br.rotation.z = -sx * 1.0; r.head.add(br); }
    }
    const mouth = new THREE.Object3D(); mouth.position.set(0, hs * .02, hs * .5 + ml); r.head.add(mouth);
    r.hands[1] = r.hands[-1] = mouth;
    for (const sx of [-1, 1]) {
      if (sp.ear === 'none') break;
      let e;
      if (sp.ear === 'side') { e = part(hs * .3, hs * .3, hs * .1, fur, 'ball'); e.position.set(sx * hs * .58, hs * .3, 0); r.head.add(e); continue; }
      if (sp.ear === 'big') { e = part(hs * .1, hs * .9, hs * .75, fur, 'ball'); e.position.set(sx * hs * .55, hs * .3, -hs * .1); r.head.add(e); continue; }
      if (sp.ear === 'point') { e = part(hs * .22, hs * .42, hs * .1, fur); e.position.set(sx * hs * .3, hs * .85, 0); e.rotation.z = -sx * .25; }
      else if (sp.ear === 'long') {
        e = part(hs * .26, hs * 1.6, hs * .1, fur); e.position.set(sx * hs * .22, hs * 1.4, -hs * .05); e.rotation.set(-.15, 0, -sx * .1);
        if (!TOON) { const inner = part(hs * .13, hs * 1.3, .01, mat('#f2a7b5', 99)); inner.position.set(sx * hs * .22, hs * 1.38, hs * .01); inner.rotation.set(-.15, 0, -sx * .1); r.head.add(inner); }
      }
      else if (sp.ear === 'flop') { e = part(hs * .14, hs * .45, hs * .3, dark); e.position.set(sx * hs * .55, hs * .3, 0); }
      else { e = part(hs * .26, hs * .26, hs * .1, fur, 'ball'); e.position.set(sx * hs * .36, hs * .72, 0); }
      r.head.add(e);
    }
    // tail at the back
    r.tail.position.set(0, H + .3 * k, -.5 * k); r.body.add(r.tail);
    const tl = sp.tail === 'bush' ? part(.16 * k, .16 * k, .5 * k, fur) : sp.tail === 'thin' ? part(.06, .06, .45 * k, fur) : part(.14, .14, .14, sp.tail === 'puff' ? light : fur, 'ball');
    tl.position.z = sp.tail === 'bush' || sp.tail === 'thin' ? -.22 * k : -.04; r.tail.add(tl);
    if (sp.tip) { const tp = part(.17 * k, .17 * k, .14, light, 'ball'); tp.position.z = -.48 * k; r.tail.add(tp); }
    // four legs, two parts each
    for (const [lx, lz] of [[-1, 1], [1, 1], [-1, -1], [1, -1]]) {
      const turtleLeg = sp.shell && !TOON;
      const hip = new THREE.Group(); hip.position.set(lx * (turtleLeg ? .32 : bunny && lz < 0 ? .2 : .13) * k, H + .05, lz * (turtleLeg ? .4 : bunny ? .26 : .34) * k); r.body.add(hip);
      const up = part(.13 * Math.sqrt(k), Lg, .13 * Math.sqrt(k), lz > 0 ? fur : fur); up.position.y = -Lg / 2; hip.add(up);
      const kn = new THREE.Group(); kn.position.y = -Lg; hip.add(kn);
      const lo = part(.11 * Math.sqrt(k), Lg, .11 * Math.sqrt(k), lz > 0 ? fur : dark); lo.position.y = -Lg / 2; kn.add(lo);
      const longFoot = ch.species === 'rabbit' && lz < 0;
      const paw = part(.14 * Math.sqrt(k), .07, longFoot ? .32 : .18, dark); paw.position.set(0, -Lg + .03, longFoot ? .1 : .03); kn.add(paw);
      r.legs4.push({ hip, kn, front: lz > 0, side: lx, splay: turtleLeg ? -lx * .35 : 0 });
    }
    r.H = H; r.k = k; r.headY = r.head.position.y; r.bunny = ch.species === 'rabbit'; r.shell = ch.species === 'turtle' || ch.species === 'tortoise';
    scene.add(r.root); rigs[ch.id] = r; return r;
  }
  function poseBeast(r, st, a, lt, s) {
    const walking = a.to != null && Math.abs(a.to - a.x) > .01 && lt / s.dur > .1 && lt / s.dur < .85;
    const flip = st.flip || 1, t = st.t, pose = a.pose || 'idle';
    const fn = st.faceName || a.face || '';
    const happy = ['happy', 'laugh', 'love', 'smug'].includes(fn) || pose === 'cheer', sad = ['sad', 'cry', 'tired'].includes(fn) || pose === 'sad';
    // ISSUE-270: a turtle cannot sit up like a dog: its "sit" is resting low, legs drawn in under the shell
    const rest = r.shell && pose === 'sit';
    // ISSUE-271: an animal eating sits up (a rabbit on its haunches, the food at its mouth) and chews
    const eating = pose === 'eat' && !(a.then && a.then.at != null && lt > +a.then.at);
    const sit = (pose === 'sit' || (eating && !r.shell)) && !rest, jump = pose === 'jump' || pose === 'cheer';
    // ISSUE-267: a rabbit hops (both hind feet together, an arc through the air); it never trots on four straight legs
    const hopUp = r.bunny && walking ? Math.max(0, Math.sin(t * 7.5)) : 0;
    const lift = jump ? Math.abs(Math.sin(t * 6)) * .3 : pose === 'shock' && lt < .5 ? Math.sin(lt / .5 * Math.PI) * .25 : hopUp * .22;
    r.root.visible = true; r.flip = flip;
    r.root.position.set(wx(st.x), lift, 0);
    // side-on toward the other one (or the way it walks), the head turned to the camera
    r.root.rotation.y = walking ? Math.sign(a.to - a.x) * Math.PI / 2 : flip * 1.05;
    // ISSUE-267: the head looks along the body with only a small turn to the camera (turned hard, the face sat on the side)
    r.head.rotation.set(sad ? .35 : (pose === 'think' ? -.3 : 0), walking ? -Math.sign(a.to - a.x) * .25 : -flip * .35, -(st.tilt || 0) * flip * .6);
    if (eating) r.head.rotation.x += .12 + Math.abs(Math.sin(t * 14)) * .1;
    r.head.position.y = r.headY + Math.sin(t * 2.2 + st.ch.idx) * .01 + (pose === 'talk' || (s.say && s.say.who === st.ch.id) ? Math.abs(Math.sin(t * 8)) * .02 : 0);
    // a rabbit at rest crouches: hind legs folded under a low rump, short front legs, the back sloping up to the rump
    const crouch = r.bunny && !walking && !sit && !(jump && lift > .05);
    r.body.rotation.x = sit ? -.5 : crouch ? .12 : r.bunny && walking ? -.25 * hopUp : 0;
    r.body.position.y = sit ? -.18 : crouch ? -.1 * r.H / .23 : rest ? -.08 * r.H / .23 : 0;
    const ph = t * 9;
    r.legs4.forEach((L, i) => {
      let a1 = 0, a2 = 0;
      if (r.bunny && walking) { a1 = L.front ? -.7 * hopUp + .2 : .9 * hopUp - .5 * (1 - hopUp); a2 = L.front ? 0 : .8 * (1 - hopUp); }
      else if (crouch) { if (L.front) { a1 = .15; } else { a1 = -1.4; a2 = 1.4; } }
      else if (walking) { const off = (L.front ? 0 : Math.PI) + (L.side > 0 ? Math.PI : 0); a1 = Math.sin(ph + off) * .55; a2 = Math.max(0, Math.sin(ph + off + 1)) * (L.front ? -.6 : .6); }
      else if (sit) { if (L.front) { a1 = .5; } else { a1 = -1.3; a2 = 1.6; } }
      else if (rest) { a1 = L.front ? -.5 : .5; a2 = L.front ? .9 : -.9; }
      else if (jump && lift > .05) { a1 = L.front ? -.6 : .6; a2 = L.front ? .9 : -.9; }
      L.hip.rotation.set(a1, 0, L.splay || 0); L.kn.rotation.set(a2, 0, 0);
    });
    const wag = happy ? Math.sin(t * 15) * .6 : Math.sin(t * 2) * .1;
    r.tail.rotation.set(sad ? .7 : happy ? -.5 : .15, wag, 0);
    if (r.face) { const tx = toonFace(st.ch, st.face, st); if (r.face.material.map !== tx) { r.face.material.map = tx; r.face.material.needsUpdate = true; } }
    else { const tx = pixelFace(st.ch, st.face); if (r.faceM.map !== tx) { r.faceM.map = tx; r.faceM.needsUpdate = true; } }
  }
  // ISSUE-261: how an R6-style avatar moves (from open animation guides, MIT): limbs swing as rigid parts from the
  // shoulder and hip; the walk keeps its key poses (contact low, passing high), the arms swing against the legs a little
  // late, the torso twists against the hips, the head drags behind; a hit snaps first and then settles elastically; a
  // footstep throws a puff of dust
  const elastic = x => x <= 0 ? 0 : x >= 1 ? 1 : Math.pow(2, -10 * x) * Math.sin((x * 10 - .75) * TAU / 3) + 1;
  function poseObby(r, st, a, lt, s) {
    const walking = a.to != null && Math.abs(a.to - a.x) > .01 && lt / s.dur > .1 && lt / s.dur < .85;
    const flip = st.flip || 1, t = st.t, pz = a.pose || 'idle', dir = walking ? Math.sign(a.to - a.x) : flip;
    const ph = t * TAU * 1.6, sw = Math.sin(ph), shaped = Math.sign(sw) * Math.pow(Math.abs(sw), .7);
    const swA = Math.sin(ph - .35), shapedA = Math.sign(swA) * Math.pow(Math.abs(swA), .7);
    let y = Math.max(-.3, -(st.bob || 0) * 2.2);
    if (walking) y += .07 * (1 - Math.abs(sw)) - .02;
    r.root.visible = true; r.flip = flip;
    r.root.position.set(wx(st.x), y, 0);
    r.root.rotation.y = walking ? dir * 1.25 : flip * .38 + Math.sin(t * .7 + st.ch.idx) * .04;
    r.body.rotation.set(walking ? .1 : 0, walking ? sw * .12 : 0, -(st.lean || 0) * flip);
    if (pz === 'shock') r.body.rotation.x -= .35 * (1 - elastic(clamp(lt / .7)));
    const sq = st.squash || 1, wide = clamp(Math.pow(sq, -.82), .6, 1.6);
    r.body.scale.set(wide, sq, wide);
    r.body.position.y = walking ? 0 : Math.sin(t * 2 + st.ch.idx) * .008;
    const lookUp = st.face && st.face.look && st.face.look[1] > .3;
    r.head.rotation.set((lookUp ? .2 : 0) + (walking ? -.06 * Math.cos(2 * ph - .6) : Math.sin(t * 1.3 + st.ch.idx) * .03), walking ? -sw * .1 : 0, -(st.tilt || 0) * flip * .8);
    const sitting = pz === 'sit';
    for (const [k, side0] of [['L', -1], ['R', 1]]) {
      const side = side0 * flip;
      const [sh, el] = r.arms[side]; const [hip, kn] = r.legs[side];
      const arm = st.armA[k], leg = st.legs[k];
      el.rotation.set(0, 0, 0); kn.rotation.set(0, 0, 0);
      if (walking) {
        hip.rotation.set(.75 * shaped * side0, 0, 0);
        sh.rotation.set(-.7 * shapedA * side0, 0, side * .06);
      } else {
        sh.rotation.set(0, 0, side * (arm[0] + arm[1] * .45));
        if (sitting) hip.rotation.set(-1.45, 0, side * .05);
        else hip.rotation.set(0, 0, side * leg[0] * .8);
      }
    }
    if (sitting) r.root.position.y -= .3;
    if (walking && r.dust) {
      const since = (((t * 3.2 - .5) % 1) + 1) % 1 / 3.2;
      r.dust.forEach((d, i) => {
        if (i > 2 || since > .32) return;
        const q = since / .32;
        d.visible = true; d.position.set(wx(st.x) + dir * .22 + (i - 1) * .16, .04 + q * .35, (i - 1) * .12);
        d.scale.setScalar(.07 + q * .2); d.rotation.set(q * 2 + i, q * 3, 0); d.material.opacity = .75 * (1 - q);
      });
    }
    const tx = toonFace(st.ch, st.face, st); if (r.face.material.map !== tx) { r.face.material.map = tx; r.face.material.needsUpdate = true; }
  }
  function pose(r, st, a, lt, s) {
    if (r.obby) return poseObby(r, st, a, lt, s);
    const walking = a.to != null && Math.abs(a.to - a.x) > .01 && lt / s.dur > .1 && lt / s.dur < .85;
    const flip = st.flip || 1;
    r.root.visible = true;
    r.root.position.set(wx(st.x), Math.max(-.3, -(st.bob || 0) * 2.2), 0);
    r.flip = flip;
    r.root.rotation.y = walking ? Math.sign(a.to - a.x) * 1.25 : flip * .38 + Math.sin(st.t * .7 + st.ch.idx) * .04;
    r.body.rotation.z = -(st.lean || 0) * flip;
    r.body.scale.y = st.squash || 1;
    r.head.rotation.z = -(st.tilt || 0) * flip * .8;
    r.head.rotation.x = (st.face && st.face.look && st.face.look[1] > .3) ? .2 : 0;
    const sitting = a.pose === 'sit';
    for (const [k, side0] of [['L', -1], ['R', 1]]) {
      const side = side0 * flip;   // mirror like the 2D figure: the "right" arm is on the side the person faces
      const [sh, el] = r.arms[side]; const [hip, kn] = r.legs[side];
      const arm = st.armA[k], leg = st.legs[k];
      if (walking) {
        sh.rotation.set(-(arm[0] - .2) * .9, 0, side * .06); el.rotation.set(-.4, 0, 0);
        hip.rotation.set(-leg[0], 0, 0); kn.rotation.set(-leg[1], 0, 0);
      } else {
        sh.rotation.set(0, 0, side * arm[0]); el.rotation.set(0, 0, side * arm[1]);
        if (sitting || Math.abs(leg[1]) > .5) { hip.rotation.set(-leg[0], 0, side * .05); kn.rotation.set(-leg[1], 0, 0); }
        else { hip.rotation.set(0, 0, side * leg[0] * .8); kn.rotation.set(0, 0, side * leg[1] * .5); }
      }
    }
    if (sitting) r.root.position.y -= .32;
    if (r.face) { const tx = toonFace(st.ch, st.face, st); if (r.face.material.map !== tx) { r.face.material.map = tx; r.face.material.needsUpdate = true; } }
    else { const tx = pixelFace(st.ch, st.face); if (r.faceM.map !== tx) { r.faceM.map = tx; r.faceM.needsUpdate = true; } }
  }

  // ---------- props as sprites ----------
  const propTex = {};
  function propSprite(name) {
    if (!propTex[name]) propTex[name] = tex(256, (g, n) => prop(g, name, n / 2, n / 2, 88, .5), false);
    const sp = new THREE.Sprite(new THREE.SpriteMaterial({ map: propTex[name], transparent: true, depthWrite: false }));
    if (RETRO) { sp.material.map = propTex[name]; }
    return sp;
  }
  const sprites = [];
  const GROUNDED_BIG = ['tree', 'house', 'flag', 'start', 'mountain', 'home', 'temple', 'castle', 'tent', 'car', 'boat'];
  let spriteN = 0;
  function sprite(name) { let sp = sprites[spriteN]; if (!sp) { sp = propSprite(name); scene.add(sp); sprites.push(sp); } if (sp.userData.name !== name) { if (!propTex[name]) propSprite(name); sp.material.map = propTex[name]; sp.material.needsUpdate = true; sp.userData.name = name; } sp.visible = true; spriteN++; return sp; }

  // ---------- physics (Cartoon 3D) ----------
  const SCALE = 100;                                   // 1 world unit = 100 physics units; physics y goes down
  const phys = { shot: -1, time: 0, engine: null, items: [] };
  const meshPool = { box: [], ball: [], coin: [], letter: [] };
  const letterTex = {};
  function letterMat(chr, col) {
    const k = chr + col; if (!letterTex[k]) letterTex[k] = new THREE.MeshToonMaterial({ gradientMap: toonGrad, map: tex(128, (g, n) => { g.fillStyle = col; g.fillRect(0, 0, n, n); g.font = `900 92px ${api.FONT}`; g.textAlign = 'center'; g.textBaseline = 'middle'; g.lineWidth = 10; g.strokeStyle = '#2a1f3a'; g.strokeText(chr, n / 2, n / 2 + 6); g.fillStyle = '#ffffff'; g.fillText(chr, n / 2, n / 2 + 6); }, false) });
    return letterTex[k];
  }
  const CONF = ['#ff5d8f', '#ffd23a', '#4fc3f7', '#7ed957', '#b28dff', '#ff9f43'];
  const SHELF = 2.75;
  let shelf = null;
  function buildPhysics(s, states) {
    phys.shelfW = 0;
    const e = M.Engine.create({ gravity: { x: 0, y: 1.6 } });
    const ground = M.Bodies.rectangle(0, 50, 4000, 100, { isStatic: true, friction: .8 });
    const wl = M.Bodies.rectangle(-STAGE / 2 * SCALE - 140, -600, 100, 2000, { isStatic: true }), wr = M.Bodies.rectangle(STAGE / 2 * SCALE + 140, -600, 100, 2000, { isStatic: true });
    M.Composite.add(e.world, [ground, wl, wr]);
    const items = [], R = rng(s.i * 77 + 3);
    // people are solid: things land on their heads and roll off
    const people = states.map(st => { const b = M.Bodies.rectangle(wx(st.x) * SCALE, -95, 70, 190, { isStatic: true, chamfer: { radius: 30 }, collisionFilter: { category: 2 } }); M.Composite.add(e.world, b); return { b, id: st.ch.id }; });
    (Array.isArray(s.props) ? s.props.slice(0, 6) : []).forEach((p, k) => {
      if (p.hold) return;
      const x = wx((+p.x || .5) * W) * SCALE, r = 34 * (+p.size || 1);
      const b = M.Bodies.circle(x + (R() - .5) * 40, -700 - k * 120, r, { restitution: .55, friction: .3, density: .002 });
      M.Body.setAngularVelocity(b, (R() - .5) * .2);
      items.push({ kind: 'prop', name: p.icon, b, r, at: .25 + k * .15 });
    });
    if (s.big) {
      const g = [...new Intl.Segmenter('th', { granularity: 'grapheme' }).segment(String(s.big))].map(x => x.segment).filter(x => x.trim()).slice(0, 10);
      // the word lands upright in a row in front of the people (it passes through them), so it stays readable
      const n = g.length, size = clamp(300 / Math.max(1, n), 40, 95);
      // a shelf above the heads catches the word (the bottom of the screen belongs to the narration)
      const shelfW = n * size * 1.08 + 60;
      M.Composite.add(e.world, M.Bodies.rectangle(0, -SHELF * SCALE + 15, shelfW, 30, { isStatic: true, friction: .9, collisionFilter: { category: 8, mask: 4 } }));
      phys.shelfW = shelfW / SCALE;
      g.forEach((chr, k) => { const b = M.Bodies.rectangle((k - (n - 1) / 2) * size * 1.08, -700 - k * 60, size, size, { restitution: .45, friction: .9, inertia: Infinity, chamfer: { radius: 8 }, collisionFilter: { category: 4, mask: 1 | 4 | 8 } }); items.push({ kind: 'letter', chr, col: CONF[k % CONF.length], b, size, at: .1 + k * .07 }); });
    }
    if (s.fx === 'burst' || s.fx === 'sparkle' || s.fx === 'hearts' || s.fx === 'puff') {
      for (let k = 0; k < 26; k++) { const ball = k % 3 !== 0, sz = 12 + R() * 14; const b = ball ? M.Bodies.circle((R() - .5) * 500, -900 - R() * 500, sz, { restitution: .7, density: .0008 }) : M.Bodies.rectangle((R() - .5) * 500, -900 - R() * 500, sz * 2, sz * 1.2, { restitution: .5, density: .0008 }); M.Body.setVelocity(b, { x: (R() - .5) * 6, y: 0 }); items.push({ kind: ball ? 'ball' : 'box', b, sz, col: s.fx === 'hearts' ? (k % 2 ? '#ff5d8f' : '#ff9fbf') : CONF[k % CONF.length], at: .2 + R() * .4 }); }
    }
    items.forEach(it => { it.added = false; });
    return { e, items, people };
  }
  function stepPhysics(s, lt, states) {
    if (phys.shot !== s.i || lt < phys.time - 1e-6) { phys.engine = buildPhysics(s, states); phys.shot = s.i; phys.time = 0; }
    const P = phys.engine, dt = 1 / 60;
    while (phys.time + dt <= lt + 1e-9) {
      phys.time += dt;
      P.items.forEach(it => { if (!it.added && phys.time >= it.at) { M.Composite.add(P.e.world, it.b); it.added = true; } });
      P.people.forEach(pp => { const st = states.find(x => x.ch.id === pp.id); if (st) M.Body.setPosition(pp.b, { x: wx(st.x) * SCALE, y: -95 }); });
      M.Engine.update(P.e, 1000 / 60);
    }
    return P;
  }
  const poolGet = (kind, make) => { const p = meshPool[kind]; const n = p.used = (p.used || 0) + 1; if (!p[n - 1]) { const m = make(); scene.add(m); p.push(m); } const m = p[n - 1]; m.visible = true; return m; };
  function drawPhysics(P) {
    if (!shelf) { shelf = outlined(new THREE.BoxGeometry(1, .3, .9), toonMat('#ffffff'), 1.04); scene.add(shelf); }
    shelf.visible = phys.shelfW > 0; shelf.scale.x = phys.shelfW || 1; shelf.position.set(0, SHELF - .15, 1.1);
    for (const k in meshPool) { meshPool[k].forEach(m => { m.visible = false; }); meshPool[k].used = 0; }
    P.items.forEach(it => {
      if (!it.added) return;
      const { x, y } = it.b.position, ang = it.b.angle;
      let m;
      if (it.kind === 'letter') {
        m = poolGet('letter', () => { const o = outlined(new THREE.BoxGeometry(1, 1, .6), toonMat('#fff'), 1.04); return o; });
        const mat = letterMat(it.chr, it.col); const mesh = m.userData.mesh; mesh.material = [toonMat(it.col), toonMat(it.col), toonMat(it.col), toonMat(it.col), mat, toonMat(it.col)];
        m.scale.set(it.size / SCALE, it.size / SCALE, it.size / SCALE);
      } else if (it.kind === 'prop') {
        m = poolGet('coin', () => { const g = new THREE.Group(); const disc = new THREE.Mesh(new THREE.CylinderGeometry(1, 1, .3, 32), toonMat('#ffe27a')); disc.rotation.x = Math.PI / 2; disc.castShadow = true; const ring = new THREE.Mesh(new THREE.CylinderGeometry(1.06, 1.06, .26, 32), OUTLINE); ring.rotation.x = Math.PI / 2; const face = new THREE.Mesh(new THREE.CircleGeometry(.92, 32), new THREE.MeshBasicMaterial({ transparent: true })); face.position.z = .16; g.add(disc, ring, face); g.userData.face = face; return g; });
        if (!propTex[it.name]) propSprite(it.name);
        if (m.userData.face.material.map !== propTex[it.name]) { m.userData.face.material.map = propTex[it.name]; m.userData.face.material.needsUpdate = true; }
        m.scale.setScalar(it.r / SCALE * 1.25);
      } else {
        m = poolGet(it.kind, () => outlined(it.kind === 'ball' ? new THREE.SphereGeometry(1, 16, 12) : new THREE.BoxGeometry(1, .6, .6), toonMat('#fff'), 1.08));
        m.userData.mesh.material = toonMat(it.col);
        m.scale.setScalar(it.sz / SCALE);
      }
      // letters fall in front of the people; props and confetti behind them, so no face is ever covered
      m.position.set(x / SCALE, -y / SCALE, it.kind === 'letter' ? 1.1 : -.9);
      m.rotation.set(0, 0, -ang);
    });
  }

  // ---------- camera ----------
  function shotCamera(s, lt, states, kind) {
    if (TOON && s.big) kind = 'wide';                     // the falling word needs the whole stage
    const sp = states.find(x => s.say && x.ch.id === s.say.who) || states[0];
    const mid = states.length ? states.reduce((a, b) => a + wx(b.x), 0) / states.length : 0;
    const q = clamp(lt / s.dur);
    let pos, look, fov = RETRO ? 68 : 38;
    // ISSUE-234: the new framings, in the 3D world (retro is first-person, so it maps to its nearest)
    const li = states.find(x => x !== sp);
    if (RETRO) kind = { two: 'med', ots: 'close', prop: 'close', low: 'wide' }[kind] || kind;
    // ISSUE-271: over the shoulder of an animal is a view blocked by its back (the turtle's shell filled the frame)
    if (kind === 'ots' && li && rigs[li.ch.id] && rigs[li.ch.id].beast) kind = 'two';
    if (RETRO) {
      const eye = 1.6 + Math.abs(Math.sin(lt * 5)) * .05;
      if (kind === 'close' && sp) { pos = [wx(sp.x) * .6, eye, 3.4 - q * .3]; look = [wx(sp.x), 1.6, 0]; }
      else if (kind === 'med') { pos = [mid * .4, eye, 5.6 - q * .6]; look = [mid, 1.3, 0]; }
      else { pos = [Math.sin(s.i) * .6, eye, 8.5 - q * 1.6]; look = [mid * .7, 1.2, -2]; }
    } else {
      // ISSUE-272: a slow drift through the shot (a long line over a fixed camera read as a still picture)
      const orbit = Math.sin(s.i * 1.7) * .35 + (q - .5) * .45;
      // people sit in the lower half; the bubble and caption get the sky above them
      // ISSUE-271: a close camera stands on the side away from the others, so nobody stands between it and the face
      const away = st0 => { const o = states.filter(x => x !== st0).sort((a, b) => Math.abs(a.x - st0.x) - Math.abs(b.x - st0.x))[0]; return o ? (Math.sign(st0.x - o.x) || 1) : (st0.flip || 1); };
      if (kind === 'close' && sp) { const x = wx(sp.x), f = away(sp); pos = [x + f * 1.1, 1.9, 4.4 - q * .3]; look = [x, 2.05, 0]; }
      else if (kind === 'two' && sp && li) { const m2 = (wx(sp.x) + wx(li.x)) / 2, span = Math.abs(wx(sp.x) - wx(li.x)); pos = [m2 + Math.sin(orbit) * 1.5, 1.8, 4.2 + span * .9 - q * .3]; look = [m2, 1.7, 0]; }
      else if (kind === 'ots' && sp && li) { const sx = wx(sp.x), lx = wx(li.x), d = Math.sign(lx - sx) || 1; pos = [lx + d * .9, 2.2, 2.7 - q * .2]; look = [sx, 1.85, 0]; }
      else if (kind === 'prop' && sp) { const x = wx(sp.x) + (sp.flip || 1) * .5, f = away(sp); pos = [x + f * .5, 1.35, 2.5 - q * .2]; look = [x, 1.05, 0]; }
      else if (kind === 'low') { pos = [mid * .6 + Math.sin(orbit) * 2, .45, 7.2 - q * .6]; look = [mid, 2.5, 0]; }
      else if (kind === 'med') { pos = [mid + Math.sin(orbit) * 3.5, 1.9, 8.2 - q * .5]; look = [mid, 2.25, 0]; }
      else if (kind === 'push') { const k = ease(q); pos = [lerp(0, mid, k), lerp(2.6, 1.9, k), lerp(13, 6.8, k)]; look = [lerp(0, mid, k), lerp(2.9, 2.2, k), 0]; }
      else { pos = [Math.sin(orbit) * 8, 2.6, 12.5 - q * .8]; look = [mid * .5, 2.9, 0]; }
    }
    // ISSUE-267: animals stand about half as tall as people; a shot of animals only brings the camera down to their
    // height and closer, so they fill the frame instead of the sky
    const tall = states.some(x => rigs[x.ch.id] && !rigs[x.ch.id].beast) ? 1 : .5;
    if (!RETRO && tall < 1 && states.length) {
      const kd = .58 + .42 * tall;
      look[1] = look[1] * tall + .05; pos[1] = pos[1] * tall + .15;
      for (const i of [0, 2]) pos[i] = look[i] + (pos[i] - look[i]) * kd;
    }
    // ISSUE-271: a framing of more than one (two, med, low, wide, push) backs off until everyone fits the narrow
    // portrait frame, so nobody is half out of the picture
    if (!RETRO && states.length > 1 && !['close', 'ots', 'prop'].includes(kind)) {
      const xs = states.map(x => wx(x.x)), lo = Math.min(...xs), hi = Math.max(...xs), tanH = Math.tan(fov / 2 * Math.PI / 180) * W / H;
      const need = (hi - lo + 1.6) / (2 * tanH), dz = pos[2] - look[2];
      look[0] += ((lo + hi) / 2 - look[0]) * .7;
      if (dz < need) { const k = need / dz; for (const i of [0, 1, 2]) pos[i] = look[i] + (pos[i] - look[i]) * k; }
    }
    // ISSUE-271: on a slope the camera rises with the ground under the cast
    if (SLOPE && states.length) { const g0 = states.reduce((a, b) => a + gy(b.x), 0) / states.length; pos[1] += g0; look[1] += g0; }
    // ISSUE-272: whoever the shot is about is inside the picture: the camera aims at their bodies and backs off until
    // they fit (animals were cut by the frame's edge or bottom in many shots); a dash leaving the frame is left to go,
    // and a person's close-up keeps its face framing
    if (!RETRO && states.length) {
      const subj = ['close', 'prop', 'ots'].includes(kind) && sp ? [sp] : states, box = new THREE.Box3();
      let any = false;
      subj.forEach(st => { const r = rigs[st.ch.id]; if (st.camX != null || !r || !r.root.visible || (!r.beast && subj.length === 1)) return; box.expandByObject(r.root); any = true; });
      if (any) {
        const c = box.getCenter(new THREE.Vector3()), sz = box.getSize(new THREE.Vector3());
        const L = new THREE.Vector3(look[0], look[1], look[2]), dir = new THREE.Vector3(pos[0], pos[1], pos[2]).sub(L);
        let d = dir.length(); dir.normalize();
        const tv = Math.tan(fov / 2 * Math.PI / 180), th = tv * W / H;
        const need = Math.max((sz.y / 2 + .12) / (tv * .5), (Math.max(sz.x, sz.z * .5) / 2 + .2) / (th * .82));
        d = Math.max(d, need);
        const nl = new THREE.Vector3(lerp(L.x, c.x, .85), c.y + tv * d * .12, lerp(L.z, c.z, .5));
        look = [nl.x, nl.y, nl.z]; pos = [nl.x + dir.x * d, nl.y + dir.y * d, nl.z + dir.z * d];
      }
    }
    // ISSUE-272: the camera never goes under the hill (a close camera uphill of the turtle sat inside the slope and
    // the picture was the slope's underside)
    if (SLOPE) { const g0 = states.length ? states.reduce((a, b) => a + gy(b.x), 0) / states.length : 0; pos[1] = Math.max(pos[1], rampY(pos[0]) + .45, g0 + .3); }
    fov *= 1 - .05 * (1 - easeOut(clamp(lt / .3)));          // the punch on the cut
    camera.fov = fov; camera.updateProjectionMatrix();
    let sx = 0, sy = 0;
    if (s.fx === 'shake' || s.fx === 'burst' || s.big) { const k = Math.exp(-12 * Math.max(0, lt - .15)) * .12; sx = Math.sin(lt * 61) * k; sy = Math.cos(lt * 47) * k; }
    camera.position.set(pos[0] + sx, pos[1] + sy, pos[2]); camera.lookAt(look[0], look[1], look[2]);
  }
  const v3 = new THREE.Vector3();
  function toScreen(obj, dy) { obj.getWorldPosition(v3); v3.y += dy; v3.project(camera); return { hx: (v3.x * .5 + .5) * W, hy: (-v3.y * .5 + .5) * H }; }

  // ---------- retro HUD ----------
  function hud(c, s, lt, t, states) {
    // no status bar (ISSUE-227): health/ammo or stand-in numbers did not belong to the stories
    // scanlines
    c.fillStyle = 'rgba(0,0,0,.18)'; for (let y = 0; y < H; y += 6) c.fillRect(0, y, W, 2);
    if (s.fx === 'burst' && lt < .5) { c.fillStyle = `rgba(255,40,20,${.35 * (1 - lt / .5)})`; c.fillRect(0, 0, W, H); }
  }

  let ramp = null;
  function slopeMesh() {
    if (ramp) return ramp;
    // ISSUE-272: a slope wide and deep past every camera (no edge to see under, no gap where the runner floated) and
    // solid from both sides (seen from below its back face showed the world through it)
    const g = new THREE.PlaneGeometry(90, 90, 180, 1); g.rotateX(-Math.PI / 2);
    const pos = g.attributes.position;
    for (let i = 0; i < pos.count; i++) pos.setY(i, rampY(pos.getX(i)) + .006);
    g.computeVertexNormals();
    const m = (TOON || OBBY || BLOCK ? toonMat(BLOCK ? '#5da84a' : '#4b974b') : new THREE.MeshLambertMaterial({ color: '#5da84a' })).clone(); m.side = THREE.DoubleSide;
    ramp = new THREE.Mesh(g, m);
    ramp.receiveShadow = true; ramp.position.z = -4; scene.add(ramp); return ramp;
  }
  // ---------- one frame ----------
  function render(c, t, s, lt, states, kind) {
    spriteN = 0;
    const bg = s.bg === 'hill' && RETRO ? 'field' : s.bg || (RETRO ? 'street' : ['plain', 'room', 'park', 'street'][Math.floor(s.i / 2) % 4]);
    SLOPE = bg === 'hill' && !RETRO;
    if (SLOPE || ramp) { const m = SLOPE ? slopeMesh() : ramp; m.visible = SLOPE; }
    const w = world(bg);
    // the time of day the shot asks for (ISSUE-227): day, sunset or night, over any outdoor place
    const tm = s.time || (bg === 'night' ? 'night' : 'day'), indoor = ['room', 'office', 'cave'].includes(bg);
    const skyCol = indoor ? w.userData.sky : tm === 'night' ? (RETRO ? '#0c1328' : '#17203d') : tm === 'sunset' ? '#f3a06a' : w.userData.sky;
    scene.background = new THREE.Color(skyCol);
    scene.fog = RETRO ? (w.userData.outdoor ? new THREE.Fog(skyCol, 12, 60) : new THREE.Fog('#0b0b0d', 4, 22)) : new THREE.Fog(skyCol, 30, 70);
    const night = (w.userData.night && tm !== 'day') || tm === 'night' || w.userData.dark;
    sun.color.set(tm === 'sunset' ? '#ffb27a' : '#fff6e0');
    hemi.intensity = RETRO ? (w.userData.outdoor ? (night ? .7 : 1.3) : .55) : night ? .45 : TOON ? 1.6 : 1.3; sun.intensity = RETRO ? (w.userData.outdoor && !night ? 1.4 : .2) : night ? .35 : TOON ? 2.2 : 2.4;
    lamp.intensity = RETRO ? 5 + Math.sin(t * 23) * .8 * (Math.sin(t * 3.1) > .7 ? 1 : 0) : night ? 6 : 0;
    w.children.forEach(o => { if (o.userData.drift) o.position.x = ((o.userData.bx + t * o.userData.drift) % 50) - 25; });
    for (const id in rigs) { rigs[id].root.visible = false; if (rigs[id].dust) rigs[id].dust.forEach(d => d.visible = false); }
    states.forEach((st, k) => { const r = rigFor(st.ch); if (r.beast) poseBeast(r, st, s.actors[k], lt, s); else pose(r, st, s.actors[k], lt, s); });
    // ISSUE-271: everyone stands on the ground where they are (up the slope on a hill); one walking past another who
    // stands still steps a lane back for the pass, so the two are never drawn inside each other
    states.forEach((st, k) => {
      const r = rigs[st.ch.id], a = s.actors[k]; r.root.position.y += gy(st.x);
      // ISSUE-272: an animal on a slope lies along it (it looked sunk into the hill: front feet in, back feet in air);
      // a person stands upright on the uphill foot
      const slope = SLOPE ? Math.atan2(gy(st.x + 30) - gy(st.x - 30), wx(st.x + 30) - wx(st.x - 30)) : 0;
      r.root.rotation.order = 'ZYX';
      if (r.beast) r.root.rotation.z = slope; else { r.root.rotation.z = 0; r.root.position.y += Math.abs(Math.tan(slope)) * .18; }
      const moving = a.to != null && Math.abs(a.to - a.x) > .01;
      if (!moving) return;
      let z = 0;
      states.forEach((o, j) => { if (j === k) return; const b = s.actors[j]; if (b.to != null && Math.abs(b.to - b.x) > .01) return; if ((o.x - a.x * W) * (a.to * W - o.x) <= 0) return; const d = Math.abs(wx(st.x) - wx(o.x)), need = (r.beast ? 1.5 : .9); z = Math.min(z, -1.6 * clamp(1 - (d - need) / .5)); });
      r.root.position.z = z;
    });
    shotCamera(s, lt, states, kind);
    // props
    let P = null;
    if (TOON) { P = stepPhysics(s, lt, states); drawPhysics(P); }
    const props = Array.isArray(s.props) ? s.props.slice(0, 6) : [];
    // ISSUE-271: two things on the ground at the same spot (the tree and the flag both at .88) stand side by side
    const spotX = props.map(p => (+p.x || .5));
    props.forEach((p, k) => { for (let j = 0; j < k; j++) if (!p.air && !p.hold && !props[j].air && !props[j].hold && Math.abs(spotX[k] - spotX[j]) < .07) spotX[k] = clamp(spotX[j] + (spotX[j] > .5 ? -.09 : .09), .05, .95); });
    props.forEach((p, k) => {
      if (TOON && !p.hold) return;
      // ISSUE-271: a thing already gone is not there, a thing that goes on a word shrinks away (the carrots eaten up)
      if (p.state === 'gone') return;
      const th = p.then || {}, after = th._at != null ? clamp((lt - th._at) / .45) : 0;
      let q = backOut(clamp((lt - .3 - k * .12) / .3)) * (th.state === 'gone' ? 1 - after : 1); if (q <= .02) return;
      const sp = sprite(p.icon);
      if (p.hold) {
        const r = rigs[p.hold]; if (!r || !r.root.visible) { sp.visible = false; return; }
        // food in the paws gets smaller bite by bite and is gone when the eating stops
        const a = s.actors.find(x => x.id === p.hold) || {};
        let drop = 0;
        if (a.pose === 'eat' || (a.then && a.then.pose === 'eat')) {
          const t0 = a.pose === 'eat' ? 0 : (+a.then.at || s.dur / 2), t1 = a.then && a.then.at != null && (a.then.pose && a.then.pose !== 'eat' || a.then.body === 'full') ? +a.then.at : s.dur;
          // ISSUE-272: gnawed down bite by bite, then the stub slips from the mouth and drops to the ground by the
          // eater's feet (it used to just vanish), fading once it lies there
          if (lt < t0 || lt > t1 + 1.1) { sp.visible = false; return; }
          q *= 1 - .6 * clamp((lt - t0) / Math.max(.3, t1 - t0)) - .15 * Math.floor(clamp((lt - t0) / Math.max(.3, t1 - t0)) * 4) / 4;
          drop = clamp((lt - t1) / .45);
          if (lt > t1 + .6) q *= 1 - clamp((lt - t1 - .6) / .5);
        }
        (r.hands ? r.hands[r.flip || 1] : r.head).getWorldPosition(v3);
        // in front of the mouth or hand, toward the camera, so the head never hides it
        const toCam = camera.position.clone().sub(v3).normalize();
        sp.position.copy(v3).addScaledVector(toCam, r.beast ? .4 : .3); sp.position.y -= r.beast ? .04 : .1;
        if (drop > 0) { const g0 = r.root.position.y - (r.beast ? 0 : 0) + .08; sp.position.y = lerp(sp.position.y, g0, drop * drop); sp.position.x += (r.flip || 1) * .15 * drop; }
        sp.scale.setScalar((r.beast ? .5 : .6) * (+p.size || 1) * Math.max(0, q)); sp.material.rotation = (r.beast ? -.5 * (r.flip || 1) : 0) + drop * 1.4 * (r.flip || 1);
      }
      else if (p.air) {
        // ISSUE-272: in the air at the cast's height (animals are half a person, so a pebble hung far above the frame),
        // and a thing that moves on a word (then x/y) flies there in an arc and, into a jar, drops in and is gone
        const small = states.length && states.every(x => rigs[x.ch.id] && rigs[x.ch.id].beast) ? .45 : 1;
        const hAt = y => (2.9 + (.42 - y) * 6) * small;
        let x0 = wx((+p.x || .5) * W), y0 = gy((+p.x || .5) * W) + hAt(+p.y || .42), bob = Math.sin(t * 2.2 + k) * .06;
        if (th.x != null || th.y != null) {
          const tx2 = th.x != null ? +th.x : (+p.x || .5), into = props.find((o, j) => j !== k && !o.air && !o.hold && Math.abs((+o.x || .5) - tx2) < .05);
          const x1 = wx(tx2 * W), y1 = into ? gy(tx2 * W) + (GROUNDED_BIG.includes(into.icon) ? 2.2 : 1.5) * (+into.size || 1) * .62 : gy(tx2 * W) + hAt(th.y != null ? +th.y : .42);
          const m = ease(after), ar = Math.sin(m * Math.PI) * .5;
          x0 = lerp(x0, x1, m); y0 = lerp(y0, y1, m * m) + ar; bob *= 1 - m;
          if (into && after >= 1) { sp.visible = false; return; }
          sp.material.rotation = m * 4;
        } else if (RETRO || BLOCK || OBBY) sp.material.rotation = Math.sin(t * 2 + k) * .15;
        sp.position.set(x0, y0 + bob, RETRO ? 1 : .7); sp.scale.setScalar((small < 1 ? .55 : 1) * (+p.size || 1) * (q > 0 ? Math.max(q, .3) : q));
      }
      // ISSUE-270: things stand on the ground (a flag, a tree, a house no longer float in the sky); only a prop the
      // scene marks "air": true (a pebble falling, a bird) hangs in the air. Big things stand big, behind the cast
      else {
        const big = GROUNDED_BIG.includes(p.icon), sc = (big ? 2.2 : 1.5) * (+p.size || 1);
        let px = spotX[k] * W;
        // ISSUE-272: the food someone eats lies right in front of their mouth, on the side they face (the rabbit ate on
        // its right while the carrot bed sat on its left and shrank away there)
        const eater = th.state === 'gone' && states.find((x, j) => { const b = s.actors[j]; return b && (b.pose === 'eat' || (b.then && b.then.pose === 'eat')); });
        if (eater && rigs[eater.ch.id]) px = eater.x + (rigs[eater.ch.id].flip || 1) * W * .07; sp.position.set(wx(px), gy(px) + sc * .34 * q, big ? -1.2 - (spotX[k] !== (+p.x || .5) ? .4 : 0) : RETRO ? 1 : .5); sp.scale.setScalar(sc * q); sp.material.rotation = 0; }
    });
    for (let i = spriteN; i < sprites.length; i++) sprites[i].visible = false;
    renderer.render(scene, camera);
    c.save(); c.setTransform(1, 0, 0, 1, 0, 0); c.imageSmoothingEnabled = !RETRO; c.drawImage(canvas, 0, 0, W, H); c.imageSmoothingEnabled = true; c.restore();
    const heads = {};
    states.forEach(st => {
      const r = rigs[st.ch.id]; heads[st.ch.id] = toScreen(r.head, r.beast ? .6 : TOON ? 1.0 : .9);
      // ISSUE-271: where the head is on screen and how big, for the signs over it (zzz, sweat, !) as in the 2D looks
      const c0 = toScreen(r.head, 0), c1 = toScreen(r.head, r.beast ? .14 : .28);
      heads[st.ch.id].pt = [c0.hx, c0.hy, Math.max(30, Math.abs(c1.hy - c0.hy)), r.flip || 1];
    });
    // with a word on the shelf, the bubble goes above it
    if (TOON && phys.shelfW > 0 && shelf) { const top = toScreen(shelf, 1.25).hy; for (const id in heads) heads[id].hy = Math.min(heads[id].hy, top); }
    if (RETRO) hud(c, s, lt, t, states);
    return { heads, noBig: TOON && !!s.big };
  }
  return { render, canvas };
};
