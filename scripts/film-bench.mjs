// Motion/camera bench for the film engine (ISSUE-273, rules from docs/animation_pack).
// Runs anim/engine.js headless (a no-op canvas) on scene files and measures what the picture does:
//   R013 foot slide   — how far a planted foot of a walking stick figure moves on the ground (px per frame)
//   R002/R014 jump    — does a hop begin with a crouch (anticipation) and end with a landing squash
//   R021 framing      — does a new place open on a wide/low (orienting) framing
//   R016 reaction     — a startled face that comes on the same instant as the thing that startles (no lag)
//   R023/R037 reveal  — the declared twist reveal: push-in on the reveal and how long the reveal holds after its line
// usage: node scripts/film-bench.mjs <engine.js> <scene.json>... [--json]
import fs from 'node:fs';
import vm from 'node:vm';

const [enginePath, ...rest] = process.argv.slice(2);
const asJson = rest.includes('--json');
const scenes = rest.filter(a => a !== '--json');

function ctxStub() {
  const fn = () => undefined;
  const target = {
    getTransform: () => ({ a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 }),
    createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4), width: w, height: h }),
    measureText: s => ({ width: String(s).length * 30, actualBoundingBoxAscent: 30, actualBoundingBoxDescent: 8 }),
    createLinearGradient: () => ({ addColorStop: fn }), createRadialGradient: () => ({ addColorStop: fn }),
    createPattern: () => ({}), getImageData: (x, y, w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
  };
  return new Proxy(target, { get: (t, k) => (k in t ? t[k] : fn), set: (t, k, v) => { t[k] = v; return true; } });
}
function canvas() { return { width: 0, height: 0, getContext: () => ctxStub(), style: {} }; }

function load(engineSrc, scene) {
  const win = { SCENE: scene, NOCAP: true };
  win.window = win;
  win.document = { getElementById: () => canvas(), createElement: () => canvas(), fonts: { load: () => Promise.resolve() }, body: {} };
  win.DOMPoint = class { constructor(x = 0, y = 0) { this.x = x; this.y = y; } matrixTransform() { return this; } };
  win.Image = class { decode() { return Promise.resolve(); } };
  win.Intl = Intl; win.Math = Math; win.console = console;
  vm.createContext(win);
  vm.runInContext(engineSrc, win, { timeout: 20000 });
  return win;
}

// the drawn foot of a stick figure, in screen px (mirrors drawStick + limbPts)
function feet(a) {
  const out = [];
  const sq = a.squash, sx = a.s * a.flip * Math.min(1.6, Math.max(.6, Math.pow(sq, -.82))), sy = a.s * sq;
  for (const [k, side] of [['L', -1], ['R', 1]]) {
    const [a1, a2] = a.legs[k];
    const ox = side * .055, oy = -.3, ex = ox + side * Math.sin(a1) * .155, ey = oy + Math.cos(a1) * .155, b = a1 + a2;
    let fx = ex + side * Math.sin(b) * .155, fy = ey + Math.cos(b) * .155 + a.bob;
    // rotate by lean, scale, rotate by slope, translate
    let x = fx * Math.cos(a.lean) - fy * Math.sin(a.lean), y = fx * Math.sin(a.lean) + fy * Math.cos(a.lean);
    x *= sx; y *= sy;
    const X = x * Math.cos(a.rot) - y * Math.sin(a.rot), Y = x * Math.sin(a.rot) + y * Math.cos(a.rot);
    out.push([a.x + X, a.y + Y]);
  }
  return out;
}

function bench(engineSrc, file) {
  const scene = JSON.parse(fs.readFileSync(file, 'utf8'));
  const w = load(engineSrc, scene);
  if (typeof w.__probe !== 'function') throw new Error('engine has no __probe');
  const FPS = 30, info = w.__info(), dur = info.dur;
  const frames = [];
  for (let f = 0; f < Math.floor(dur * FPS); f++) { const p = w.__probe(f / FPS); if (p) frames.push(p); }
  const m = { file, look: scene.look, shots: info.shots, dur: +dur.toFixed(2) };
  // R013: planted foot slide while walking — the lower foot, frame to frame, same shot and same figure
  let slide = 0, n = 0;
  for (let k = 1; k < frames.length; k++) {
    const p = frames[k - 1], q = frames[k];
    if (p.i !== q.i) continue;
    for (const a of q.actors) {
      const b = p.actors.find(x => x.id === a.id);
      if (!b || a.beast || !a.walking || !b.walking) continue;
      const fa = feet(a), fb = feet(b);
      const low = fa[0][1] > fa[1][1] ? 0 : 1;
      if (Math.abs(fa[0][1] - fa[1][1]) < 2) continue;   // both down: not a clear stance
      slide += Math.abs(fa[low][0] - fb[low][0]); n++;
    }
  }
  m.footSlidePx = n ? +(slide / n).toFixed(2) : null;
  m.walkFrames = n;
  // R002/R014: every take-off (lift starts) — was it preceded by a crouch (squash < .97) within 0.3 s?
  let lifts = 0, prepared = 0, landed = 0;
  const lift = a => -a.bob;
  for (let k = 1; k < frames.length; k++) {
    const p = frames[k - 1], q = frames[k];
    if (p.i !== q.i) continue;
    for (const a of q.actors) {
      if (a.beast || !['jump', 'cheer'].includes(a.pose)) continue;
      const b = p.actors.find(x => x.id === a.id);
      if (!b) continue;
      if (lift(b) < .02 && lift(a) >= .02) {
        lifts++;
        const back = frames.slice(Math.max(0, k - 9), k).filter(x => x.i === q.i).map(x => x.actors.find(y => y.id === a.id)).filter(Boolean);
        if (back.some(x => x.squash < .97)) prepared++;
        const fwd = frames.slice(k, k + 30).filter(x => x.i === q.i).map(x => x.actors.find(y => y.id === a.id)).filter(Boolean);
        const down = fwd.findIndex((x, j) => j > 3 && lift(x) < .02);
        if (down >= 0 && fwd.slice(down, down + 6).some(x => x.squash < .97)) landed++;
      }
    }
  }
  m.takeoffs = lifts; m.anticipated = lifts ? +(prepared / lifts).toFixed(2) : null; m.landSquash = lifts ? +(landed / lifts).toFixed(2) : null;
  // R021: shots where the place changes (no cam given) — framed to orient (wide/low)?
  const firsts = []; let last = -1;
  for (const p of frames) if (p.i !== last) { firsts.push(p); last = p.i; }
  let changes = 0, oriented = 0;
  firsts.forEach((p, k) => {
    if (!k) return;
    const given = scene.shots[p.i] && scene.shots[p.i].cam;
    if (given || !p.bg || p.bg === firsts[k - 1].bg) return;
    changes++; if (['wide', 'low'].includes(p.camK)) oriented++;
  });
  m.placeChanges = changes; m.oriented = changes ? +(oriented / changes).toFixed(2) : null;
  // R016: a startled face (shock/scared) switched on at the same instant as its stimulus (fx_on / a prop's then)
  let reactions = 0, noLag = 0;
  scene.shots.forEach((s, i) => {
    const f0 = firsts.find(p => p.i === i); if (!f0) return;
    for (const a of f0.actors) {
      const th = a.then; if (!th || !['shock', 'scared'].includes(th.face)) continue;
      reactions++;
      const stim = [s.fx_on, ...(s.props || []).map(p => p.then && p.then.on)].filter(Boolean);
      if (stim.includes(th.on)) {
        // when does the face change in the picture vs. when is the word said
        const at = frames.filter(p => p.i === i).find(p => p.actors.find(x => x.id === a.id)?.face === th.face);
        const ev = info.events.find(e => e[0] === i && e[1] === th.on && e[2] != null && e[1] !== undefined);
        if (at && ev && at.lt - ev[2] < .06) noLag++;
      }
    }
  });
  m.reactions = reactions; m.reactNoLag = noLag;
  // R023/R037: the declared reveal
  const tw = scene.twist;
  if (tw && tw.reveal) {
    const ri = tw.reveal - 1, rf = frames.filter(p => p.i === ri && p.cam);
    if (rf.length) {
      m.revealPush = +(rf[rf.length - 1].cam.z / rf[0].cam.z - 1).toFixed(3);
      const sh = scene.shots[ri], start = info.starts[ri], end = info.starts[ri + 1] ?? dur;
      const words = [sh.say && sh.say.text, sh.narrate].filter(Boolean).join('');
      const said = sh.voice && sh.voice.dur ? +sh.voice.dur : Math.max(1, [...words].length / 11);
      m.revealHold = +(end - start - said).toFixed(2);
    }
    m.hushAtReveal = info.cues.some(c => c[1] === 'hush');
  }
  return m;
}

const src = fs.readFileSync(enginePath, 'utf8');
const rows = scenes.map(f => { try { return bench(src, f); } catch (e) { return { file: f, error: String(e.message || e) }; } });
if (asJson) console.log(JSON.stringify(rows, null, 1));
else for (const r of rows) console.log(JSON.stringify(r));
