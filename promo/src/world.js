// The 3D picture. Everything is one instanced rounded cell; only its pose changes.
// World units: 1 = one heatmap pitch (17 pt). x = col - 26, z = row - 3, y is up.
import * as THREE from 'three';
import { COLS, ROWS, TODAY, days, rng, hex, ACCENTS, LEVEL0 } from './data.js';
import * as UI from './ui.js';
import { camAt, clamp, seg, mix, ease, REPOS, wx, wz, POP, LOGO_C, LOGO_SIZE, lockTime, popStage } from './moves.js';

const lin = v => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
const linHex = h => hex(h).map(lin);
const L0 = LEVEL0.map(lin);
const CELL = 14 / 17;
const N = COLS * ROWS;
const PER = REPOS.length;
const DUST = 260;
const MAXI = N * PER + DUST;

// ---------- geometry: rounded box whose top is raised in the vertex shader
function cellGeometry() {
  const r = 3 / 17, h = CELL / 2, b = 0.035, seg = 4, ring = [];
  for (let q = 0; q < 4; q++) for (let i = 0; i <= seg; i++) {
    const a = (q + i / seg) * Math.PI / 2, cx = q === 0 || q === 3 ? 1 : -1, cz = q < 2 ? 1 : -1;
    ring.push({ x: cx * (h - r), z: cz * (h - r), nx: Math.cos(a), nz: Math.sin(a), r });
  }
  const pos = [], nor = [], idx = [], n = ring.length;
  const loop = (inset, y, ny) => {
    const s = pos.length / 3, k = Math.sqrt(1 - ny * ny);
    for (const p of ring) { pos.push(p.x + p.nx * (p.r - inset), y, p.z + p.nz * (p.r - inset)); nor.push(p.nx * k, ny, p.nz * k); }
    return s;
  };
  const strip = (a, c) => { for (let i = 0; i < n; i++) { const j = (i + 1) % n; idx.push(a + i, c + i, a + j, a + j, c + i, c + j); } };
  const a = loop(0, 0, 0), c = loop(0, 1 - b, 0), d = loop(b * 0.35, 1 - b * 0.35, 0.707), e = loop(b, 1, 1);
  strip(a, c); strip(c, d); strip(d, e);
  const m = pos.length / 3; pos.push(0, 1, 0); nor.push(0, 1, 0);
  for (let i = 0; i < n; i++) idx.push(m, e + (i + 1) % n, e + i);
  const u = loop(0, 0, -1), v = pos.length / 3; pos.push(0, 0, 0); nor.push(0, -1, 0);
  for (let i = 0; i < n; i++) { nor[(u + i) * 3] = 0; nor[(u + i) * 3 + 2] = 0; idx.push(v, u + i, u + (i + 1) % n); }
  const g = new THREE.InstancedBufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('normal', new THREE.Float32BufferAttribute(nor, 3));
  g.setIndex(idx);
  return g;
}

const CELL_VS = /* glsl */`
attribute vec3 iPos; attribute vec4 iQuat; attribute vec3 iSize; attribute vec4 iCol;
uniform float uMirror, uFloorY; uniform vec2 uGloss;
varying vec3 vN, vW, vCol; varying float vEm, vY, vH;
vec3 rot(vec4 q, vec3 v){ return v + 2.0*cross(q.xyz, cross(q.xyz, v) + q.w*v); }
void main(){
  vec3 p = position;
  // y in [0,1]: keep the bevel's size, move it to the top of a box iSize.y high
  float hgt = max(iSize.y, 0.02), s = iSize.x;
  p.xz *= s;
  p.y = p.y < 0.5 ? 0.0 : hgt - (1.0 - p.y) * min(s, hgt*8.0);
  vY = p.y; vH = hgt;
  vec3 w = rot(iQuat, p) + iPos;
  vN = rot(iQuat, normal);
  if (uMirror > 0.5) { float d = max(w.y - uFloorY, 0.0); w.y = uFloorY - d; w.xz += uGloss * d; vN.y = -vN.y; }
  vW = w; vCol = iCol.rgb; vEm = iCol.a;
  gl_Position = projectionMatrix * viewMatrix * vec4(w, 1.0);
}`;
const CELL_FS = /* glsl */`
precision highp float;
uniform float uFlat, uFloorY, uMirror, uFog, uSheen; uniform vec3 uCam, uFogCol, uLogo;
varying vec3 vN, vW, vCol; varying float vEm, vY, vH;
void main(){
  vec3 n = normalize(vN), v = normalize(uCam - vW);
  if (uMirror > 0.5) { n.y = -n.y; }
  float top = smoothstep(0.4, 0.95, n.y);
  vec3 key = normalize(vec3(-0.45, 0.8, 0.35)), rim = normalize(vec3(0.7, 0.25, -0.65));
  float dif = max(dot(n, key), 0.0), rd = max(dot(n, rim), 0.0);
  float fres = pow(1.0 - max(dot(n, v), 0.0), 4.0);
  float spec = pow(max(dot(n, normalize(key + v)), 0.0), 60.0);
  // sides: lit from within, brightest under the roof, one fine line per commit
  float up = clamp(vY / max(vH, 0.001), 0.0, 1.0);
  float fw = fwidth(vY) * 1.2;
  float ln = 1.0 - smoothstep(0.05, 0.05 + fw, abs(fract(vY * 2.0) - 0.5) * 0.5);
  ln *= clamp(1.0 - fw * 5.0, 0.0, 1.0) * step(0.6, vH);
  float side = mix(0.035, 0.42, pow(up, 2.6)) + ln * 0.9 * (0.12 + up * up);
  vec3 c = vCol * mix(side, 1.0, top) * (0.35 + 0.75 * dif + 0.35 * rd);
  c += vec3(0.75, 0.88, 1.0) * (fres * 0.10 + spec * mix(0.03, 0.22, smoothstep(0.02, 0.2, max(vCol.r, max(vCol.g, vCol.b)))) + rd * (1.0 - top) * 0.012);
  c += vCol * vEm * mix(up * up, 1.0, top);
  vec3 f = vCol * mix(0.45, 1.0, top) * (1.0 + vEm);
  c = mix(c, f, uFlat);
  // sheen bar across the finished logo
  float sh = (vW.x - uLogo.x) * 0.8 + (vW.z - uLogo.z) * 0.6 - uSheen;
  c += (vCol * 1.6 + 0.10) * exp(-sh * sh * 1.6) * top * step(-90.0, uSheen);
  float fog = 1.0 - exp(-pow(length(uCam - vW) * uFog, 2.0));
  c = mix(c, uFogCol, fog);
  gl_FragColor = vec4(c, 1.0);
}`;

const FLOOR_FS = /* glsl */`
precision highp float;
uniform sampler2D uGrid; uniform vec3 uCam, uFogCol, uAccent; uniform vec4 uRing[4];
uniform float uFog, uField, uGlow, uAlpha, uSeed, uFloorY; uniform vec3 uPop, uPrev, uWipe, uLogo; uniform float uDim;
varying vec3 vW;
float h21(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
vec3 grid(vec2 w, float lod){ return textureLod(uGrid, (w + vec2(32.0, 16.0)) / vec2(64.0, 32.0), lod).rgb; }
void main(){
  vec2 w = vW.xz; vec3 v = normalize(uCam - vW);
  vec2 c = floor(w + 0.5), f = abs(w - c);
  float row = mod(c.y + 3.0, 9.0);
  vec2 q = f - (0.4118 - 0.1765); float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 0.1765;
  float aa = fwidth(w.x) + fwidth(w.y);
  float cell = (1.0 - smoothstep(-aa * 0.5, aa * 0.5, d)) * step(row, 6.5);
  float n = h21(c);
  vec3 base = vec3(0.0022, 0.0030, 0.0042);
  vec3 col = base + cell * uField * (vec3(0.0042, 0.0058, 0.0085) + mix(uPrev, uAccent, smoothstep(-1.0, 1.0, uWipe.z - length(w - uWipe.xy))) * 0.05 * smoothstep(0.80, 1.0, n));
  for (int i = 0; i < 4; i++) {
    vec4 r = uRing[i]; if (r.w <= 0.0) continue;
    float e = length(w - r.xy) - r.z;
    float g = exp(-e * e * 0.35) + 0.22 * exp(-max(-e, 0.0) * 0.28) * step(e, 0.0);
    col += uAccent * g * r.w * (0.05 + cell * (0.35 + n * 0.9));
  }
  vec3 gl = grid(w, 1.0) * 0.25 + grid(w, 2.5) * 0.45 + grid(w, 3.8) * 0.5;
  col += gl * uGlow * (0.10 + 0.55 * cell);
  // soft contact shadow of the floating app window
  vec2 sq = abs(w - uPop.xy - vec2(0.0, 0.9)) - vec2(11.2, 9.6);
  float sd = length(max(sq, 0.0)) + min(max(sq.x, sq.y), 0.0);
  col *= 1.0 - uPop.z * 0.85 * (1.0 - smoothstep(-1.5, 5.0, sd));
  col *= 1.0 - 0.92 * uDim * (1.0 - smoothstep(4.2, 6.5, max(abs(w.x - uLogo.x), abs(w.y - uLogo.z))));
  float fres = pow(1.0 - max(v.y, 0.0), 3.0);
  float fog = 1.0 - exp(-pow(length(uCam - vW) * uFog, 2.0));
  col = mix(col, uFogCol, fog);
  gl_FragColor = vec4(col, mix(uAlpha, 1.0, max(fog, 1.0 - clamp(0.25 + fres, 0.0, 1.0) * (1.0 - uAlpha) * 4.0)));
}`;

const TEX_FS = /* glsl */`
precision highp float; uniform sampler2D map; uniform float uOp, uGain; varying vec2 vUv;
vec3 toLin(vec3 c){ return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c)); }
void main(){ vec4 t = texture2D(map, vUv); gl_FragColor = vec4(toLin(t.rgb) * uGain, t.a * uOp); if (gl_FragColor.a < 0.002) discard; }`;
const UV_VS = `varying vec2 vUv; void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`;

const BEAM_VS = /* glsl */`
attribute vec4 iBeam; attribute float iAmp; uniform vec3 uCam; varying vec2 vQ; varying float vA;
void main(){
  vec3 b = iBeam.xyz; vec2 to = normalize(uCam.xz - b.xz); vec3 r = vec3(to.y, 0.0, -to.x);
  vec3 w = b + r * position.x * iBeam.w + vec3(0.0, position.y, 0.0);
  vQ = vec2(position.x * 2.0, uv.y); vA = iAmp; gl_Position = projectionMatrix * viewMatrix * vec4(w, 1.0);
}`;
const BEAM_FS = /* glsl */`
precision highp float; uniform vec3 uAccent; varying vec2 vQ; varying float vA;
void main(){ float x = abs(vQ.x); float core = exp(-x*x*60.0), halo = exp(-x*x*7.0)*0.16;
  float y = pow(1.0 - vQ.y, 2.2); gl_FragColor = vec4((uAccent * (halo + core) + vec3(0.6) * core * core) * y * vA, 1.0); }`;

// 5x7 letters for SHIP IT, laid straight into the grid
const FONT = {
  S: ['.####', '#....', '#....', '.###.', '....#', '....#', '####.'], H: ['#...#', '#...#', '#...#', '#####', '#...#', '#...#', '#...#'],
  I: ['###', '.#.', '.#.', '.#.', '.#.', '.#.', '###'], P: ['####.', '#...#', '#...#', '####.', '#....', '#....', '#....'],
  T: ['#####', '..#..', '..#..', '..#..', '..#..', '..#..', '..#..'], ' ': ['..', '..', '..', '..', '..', '..', '..'],
};
const word = new Set();
{ let x = 10; for (const ch of 'SHIP IT') { const g = FONT[ch]; for (let r = 0; r < 7; r++) for (let c = 0; c < g[0].length; c++) if (g[r][c] === '#') word.add((x + c) * 7 + r); x += g[0].length + 1; } }

// per-cell constants, one set per repo grid
const R = rng(77);
const cells = [];
REPOS.forEach((rp, k) => {
  for (let i = 0; i < N; i++) {
    const d = days[i];
    let lv = d.level, hgt = d.commits * 0.42;
    if (k) { const j = (i * 31 + k * 97) % N, e = days[(i + k * 53) % N]; const on = R() < rp.density; lv = on ? e.level : 0; hgt = on ? e.commits * 0.38 * (0.6 + R() * 0.6) : 0; }
    cells.push({ k, i, col: d.col, row: d.row, lv, hgt, word: !k && word.has(i), a: R(), b: R(), c: R(), tint: ['green', 'blue', 'purple', 'orange', 'pink'][Math.floor(R() * 5)], today: !k && d.col === TODAY.col && d.row === TODAY.row });
  }
});
export const LAND = Array.from({ length: 8 }, (_, n) => 4 + n * 0.25);
const beams = [];
{
  const q = rng(5);
  LAND.forEach((t, n) => beams.push({ t, k: 0, col: Math.round(14 + n * 5), row: [2, 4, 1, 5, 3, 1, 4, 2][n], w: 1.5, amp: 5 }));
  for (let n = 0; n < 90; n++) beams.push({ t: 4.2 + q() * 1.6, k: Math.floor(q() * PER), col: Math.floor(6 + q() * 46), row: Math.floor(q() * 7), w: 0.55, amp: 1.7 });
  for (const b of beams) b.id = b.k * N + b.col * 7 + b.row;
}
const landed = new Map(); for (const b of beams) if (!landed.has(b.id)) landed.set(b.id, b);

const dust = Array.from({ length: DUST }, () => ({ x: (R() - 0.5) * 80, y: 0.5 + R() * 14, z: (R() - 0.5) * 46, s: 0.03 + R() * R() * 0.13, a: R() * 6.28, b: R(), c: R() }));

export async function createWorld(renderer) {
  const scene = new THREE.Scene();
  const cam = new THREE.PerspectiveCamera(30, 1, 0.3, 400);
  const U = {
    uFlat: { value: 0 }, uFloorY: { value: 0 }, uFog: { value: 0.01 }, uCam: { value: new THREE.Vector3() }, uGloss: { value: new THREE.Vector2() },
    uFogCol: { value: new THREE.Vector3(0.0016, 0.0024, 0.0036) }, uSheen: { value: -99 }, uLogo: { value: new THREE.Vector3(LOGO_C[0], 0, LOGO_C[1]) },
    uAccent: { value: new THREE.Vector3() }, uRing: { value: [0, 1, 2, 3].map(() => new THREE.Vector4()) }, uField: { value: 0 }, uDim: { value: 0 }, uPrev: { value: new THREE.Vector3() }, uWipe: { value: new THREE.Vector3() }, uGlow: { value: 0 }, uAlpha: { value: 0.9 }, uPop: { value: new THREE.Vector3() }, uGrid: { value: null },
  };
  const geo = cellGeometry();
  const A = { iPos: new Float32Array(MAXI * 3), iQuat: new Float32Array(MAXI * 4), iSize: new Float32Array(MAXI * 3), iCol: new Float32Array(MAXI * 4) };
  const attrs = Object.entries(A).map(([k, a]) => { const at = new THREE.InstancedBufferAttribute(a, a.length / MAXI); at.setUsage(THREE.DynamicDrawUsage); geo.setAttribute(k, at); return at; });
  const mat = m => new THREE.ShaderMaterial({ vertexShader: CELL_VS, fragmentShader: CELL_FS, uniforms: { ...U, uMirror: { value: m } }, side: m ? THREE.DoubleSide : THREE.FrontSide });
  const solid = new THREE.Mesh(geo, mat(0)), mirror = new THREE.Mesh(geo, mat(1));
  for (const m of [solid, mirror]) { m.frustumCulled = false; scene.add(m); }
  mirror.renderOrder = 0; solid.renderOrder = 2;

  const gridTex = new THREE.DataTexture(new Float32Array(64 * 32 * 4), 64, 32, THREE.RGBAFormat, THREE.FloatType);
  gridTex.minFilter = THREE.LinearMipmapLinearFilter; gridTex.magFilter = THREE.LinearFilter; gridTex.generateMipmaps = true; U.uGrid.value = gridTex;
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(500, 500).rotateX(-Math.PI / 2), new THREE.ShaderMaterial({
    vertexShader: `varying vec3 vW; void main(){ vec4 w = modelMatrix * vec4(position,1.0); vW = w.xyz; gl_Position = projectionMatrix * viewMatrix * w; }`,
    fragmentShader: FLOOR_FS, uniforms: U, transparent: true }));
  floor.renderOrder = 1; scene.add(floor);

  // UI planes, all in points then scaled to world
  const plane = (w, h, px, order) => {
    const cv = document.createElement('canvas'); cv.width = Math.round(w * px); cv.height = Math.round(h * px);
    const tex = new THREE.CanvasTexture(cv); tex.anisotropy = 8; tex.colorSpace = THREE.NoColorSpace; tex.premultiplyAlpha = false;
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w / 17, h / 17).rotateX(-Math.PI / 2), new THREE.ShaderMaterial({ vertexShader: UV_VS, fragmentShader: TEX_FS, transparent: true, depthWrite: false, uniforms: { map: { value: tex }, uOp: { value: 1 }, uGain: { value: 1 } } }));
    m.renderOrder = order; scene.add(m); let last = '';
    return { m, draw(key, fn) { if (key === last) return; last = key; const c = cv.getContext('2d'); c.setTransform(1, 0, 0, 1, 0, 0); c.clearRect(0, 0, cv.width, cv.height); c.setTransform(px, 0, 0, px, 0, 0); fn(c); tex.needsUpdate = true; } };
  };
  const BAR_W = 1500;
  const pop = plane(UI.POPOVER.w, UI.POPOVER.h, 4, 1.5), bar = plane(BAR_W, 28, 2.7, 1.4);
  const over = plane(UI.POPOVER.w, UI.POPOVER.h, 4, 5), ptr = plane(40, 40, 10, 6);
  over.m.material.depthTest = false; ptr.m.material.depthTest = false;

  const bgeo = new THREE.InstancedBufferGeometry(); const pl = new THREE.PlaneGeometry(1, 1); pl.translate(0, 0.5, 0);
  bgeo.index = pl.index; bgeo.setAttribute('position', pl.attributes.position); bgeo.setAttribute('uv', pl.attributes.uv);
  const bA = new THREE.InstancedBufferAttribute(new Float32Array(beams.length * 4), 4), bB = new THREE.InstancedBufferAttribute(new Float32Array(beams.length), 1);
  bgeo.setAttribute('iBeam', bA); bgeo.setAttribute('iAmp', bB);
  const beam = new THREE.Mesh(bgeo, new THREE.ShaderMaterial({ vertexShader: BEAM_VS.replace('position.y, 0.0)', 'position.y * 16.0, 0.0)'), fragmentShader: BEAM_FS, uniforms: U, transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, side: THREE.DoubleSide }));
  beam.frustumCulled = false; beam.renderOrder = 4; scene.add(beam);

  const LG = UI.LOGO.cells, Q = new THREE.Quaternion(), E = new THREE.Euler(), Vtmp = new THREE.Vector3();
  const accs = Object.fromEntries(Object.entries(ACCENTS).map(([k, h]) => [k, linHex(h)]));
  const lvl = (acc, l) => l === 0 ? L0 : hex(ACCENTS[acc]).map(v => lin(Math.floor(v * l / 4)));
  const ramps = Object.fromEntries(Object.keys(ACCENTS).map(k => [k, [0, 1, 2, 3, 4].map(l => lvl(k, l))]));
  const HITS = [[0, 'green'], [8, 'blue'], [8.5, 'purple'], [9, 'orange'], [9.5, 'pink'], [10, 'green']];
  const TX = wx(TODAY.col), TZ = wz(TODAY.row);
  const pairs = [...landed.values()];

  function update(t, W, H, o) {
    // ----- which accent, and the wipe that carries it outward from today's cell
    let hi = 0; for (let i = 0; i < HITS.length; i++) if (t >= HITS[i][0]) hi = i;
    const ht = HITS[hi][0], now = HITS[hi][1], was = HITS[Math.max(0, hi - 1)][1], wipe = hi ? (t - ht) * 280 : 1e9;

    const s1 = 1 - seg(t, 2.0, 2.01);
    const rise = ease.outBack(seg(t, 3.86, 4.45)), crush = ease.in3(seg(t, 5.84, 6.0));
    const ui = popStage(t);
    const burst = seg(t, 10.0, 10.05);
    let z = 0; gridTex.image.data.fill(0);
    const G = gridTex.image.data;
    const put = (n, x, y, zz, q, s, h, c, e) => {
      A.iPos.set([x, y, zz], n * 3); A.iQuat.set(q ? [q.x, q.y, q.z, q.w] : [0, 0, 0, 1], n * 4); A.iSize.set([s, h, s], n * 3); A.iCol.set([c[0], c[1], c[2], e], n * 4);
    };
    const others = seg(t, 3.7, 4.0) * (1 - seg(t, 5.98, 6.0));
    for (const c of cells) {
      if (c.k && others <= 0) continue;
      const rp = REPOS[c.k]; let x = wx(c.col), zz = wz(c.row) + rp.z, y = 0, s = 1, h = 0.09, q = null, e = 0;
      const dT = Math.hypot(x - TX, zz - TZ);
      let col = ramps[now][c.lv], show = 1;

      if (c.k) {                                   // neighbouring repos, merging at the slam
        const up = ease.out3(seg(t, 3.75 + Math.abs(rp.z) * 0.006, 4.4 + Math.abs(rp.z) * 0.006));
        const m = ease.in3(seg(t, 5.55, 6.0)); zz = mix(zz, wz(c.row), m);
        h = mix(0.09, 0.09 + c.hgt, up * (1 - crush)); s = up * (1 - 0.7 * m);
      } else if (t < 4) {
        const arr = 2.0 + dT / 190;               // drop front, leaving today's cell
        const on = seg(t, arr, arr + 0.05);
        const flipT = 3.0 + (c.col / COLS) * 0.32 + c.a * 0.06, fl = ease.io3(seg(t, flipT, flipT + 0.32));
        show = c.today ? 1 : on;
        const wv = Math.exp(-(((t - arr) * 9 - 0.6) ** 2) * 2.2) * on;
        const wl = c.word ? ramps.green[4] : L0;
        const spark = c.word ? Math.exp(-Math.max(0, t - arr) * 7) * 3 : wv * 0.9;
        col = fl < 0.5 ? (c.word ? wl : wv > 0.02 ? [0, 1, 2].map(j => L0[j] + ramps.green[4][j] * wv * 0.5) : L0) : ramps.green[c.lv];
        e = (fl < 0.5 ? spark + (c.word ? 0.45 : 0) : (1 - fl) * 1.5);
        y = wv * 1.6 + Math.sin(fl * Math.PI) * 1.3; h = 0.09 + (c.word ? 0.75 * ease.outBack(seg(t, arr, arr + 0.28)) * (1 - fl) : 0);
        if (fl > 0 && fl < 1) { E.set(fl * Math.PI, 0, 0); q = Q.setFromEuler(E); if (fl > 0.5) { E.set((fl - 1) * Math.PI, 0, 0); q = Q.setFromEuler(E); } }
        s = show;
        if (c.today && t < 2.05) { const ch = ease.in3(seg(t, 1.5, 1.98)); const k = Math.exp(-Math.max(0, t - 1.5) * 14) * seg(t, 1.5, 1.501); col = ramps.green[4]; e = mix(0.0, 2.6, ch) + k * 1.2; s = 1 + k * 0.18 - ch * 0.12 + ch * 0.03 * Math.sin(t * 190); h = 0.09 + ch * 0.3; y = 0; q = null; }
        if (t > 3.86) h = 0.09 + c.hgt * rise * ease.out3(seg(t, 3.86 + c.a * 0.1, 4.3 + c.a * 0.1));
      } else if (t < 6) {
        h = 0.09 + c.hgt * rise * ease.out3(seg(t, 3.86 + c.a * 0.1, 4.3 + c.a * 0.1)) * (1 - crush);
        e = 0.25 * (1 - crush);
      }
      if (t > 3.8 && t < 6) {                      // commits landing: tower jumps, lights
        const b = landed.get(c.k * N + c.i);
        if (b) { const dt = t - b.t; if (dt >= 0) { const k = Math.exp(-dt * 6); e += k * (b.w > 1 ? 5 : 2.2); h += (b.w > 1 ? 1.5 : 0.7) * ease.outBack(seg(dt, 0, 0.18)) * (1 - crush); if (c.lv < 3) col = ramps.green[3]; } }
        for (let n = 0; n < 8; n++) { const dt = t - LAND[n]; if (dt < 0 || dt > 0.7) continue; const bm = beams[n]; const r = Math.hypot(x - wx(bm.col), zz - wz(bm.row)); const g = Math.exp(-((r - dt * 34) ** 2) * 0.12) * (1 - dt / 0.7); e += g * 1.3; h += g * 0.35 * (1 - crush); }
        e += crush * 0.8;
      }
      if (!c.k && t >= 6 && t < 10) {
        const k = Math.exp(-(t - 6) * 7); e = k * 1.6; h = 0.09;
        const wv = Math.exp(-((dT - (t - 6) * 60) ** 2) * 0.05) * Math.exp(-(t - 6) * 3); y += wv * 0.8;
        if (!ui.vis(c.col)) { const f = ease.in3(seg(t, 6.0 + c.a * 0.08, 6.38 + c.a * 0.2)); y -= f * 9; s = 1 - f; }
      }
      if (t >= 8 && t < 10.6 && !c.k) {             // accent wipe
        const front = wipe - dT * 1.0, past = front > 0; col = ramps[past ? now : was][c.lv];
        const g = Math.exp(-(front * front) * 0.02); e += g * (c.lv ? 1.7 : 0.4); y += g * 0.4 * (t < 10 ? 1 : 2.5);
        const lift = Math.exp(-(t - ht) * 5) * (c.lv * 0.2); h += lift; if (!ui.vis(c.col)) s = 0;
      }
      if (t >= 10 && !c.k) {                        // vortex into the logo
        const vis = ui.vis(c.col), slot = (c.i * 7) % 16, lk = lockTime(slot), first = c.master;
        const go = 10.02 + dT * 0.006 + c.a * 0.12, land = first ? lk : mix(10.95, lk, 0.35 + 0.65 * c.b);
        const L = LG[slot], S = LOGO_SIZE, lx = LOGO_C[0] + (L.x + L.size / 2 - 0.5) * S, lz = LOGO_C[1] + (L.y + L.size / 2 - 0.5) * S;
        const out = ease.out3(seg(t, go, go + 0.55)), inn = ease.in3(seg(t, land - 0.62, land));
        const rad = 3.5 + c.b * 9.5, ang0 = Math.floor(c.a * 3) / 3 * 6.283 + c.c * 0.7 - rad * 0.32, spin = (t - 10) * (3.4 + 3 * (1 - c.b)) + ease.in2(seg(t, 10.6, 12)) * 5;
        const ang = ang0 + spin, ox = LOGO_C[0] + Math.cos(ang) * rad, oz = LOGO_C[1] + Math.sin(ang) * rad, oy = 0.5 + c.c * 3.2;
        const bx = vis ? x : ox * 1.25 - LOGO_C[0] * 0.25;
        x = mix(mix(bx, ox, out), lx, inn); zz = mix(mix(zz, oz, out), lz, inn); y = mix(mix(y, oy, out), first ? 0 : 0.3, inn);
        const tum = out * (1 - inn); E.set((c.a * 9 + t * 5) * tum, (c.b * 9 + t * 4) * tum, c.c * 8 * tum); q = Q.setFromEuler(E);
        const done = seg(t, land, land + 0.001); { const ac = ramps[c.tint][Math.max(2, c.lv + 1 > 4 ? 4 : c.lv + 1)], g = out * (1 - 0.85 * inn); col = col.map((v, j) => mix(mix(v, ramps.green[Math.max(2, c.lv)][j], out), ac[j], g)); } e = Math.max(e, out * (1 - done) * 1.1); h = mix(h, 0.6, out); s = vis ? 1 : out;
        if (first) {
          const p = t - lk, full = L.size * S / CELL, k = Math.exp(-Math.max(0, p) * 9) * done;
          s = mix(1, full, ease.in3(seg(t, lk - 0.16, lk))) * (1 + k * 0.10); h = mix(h, 0.9, seg(t, lk - 0.2, lk));
          const tc = L.rgb.map(lin), mm = seg(t, lk - 0.2, lk); col = col.map((v, j) => mix(v, tc[j], mm));
          const fin = Math.exp(-Math.max(0, t - 12) * 5) * seg(t, 12, 12.001); e = mix(e, 0, done) + k * 2.6 + fin * 1.4 * (L.rgb[1] / 211) + done * 0.12;
        } else if (done) s = 0;
      }
      if (s <= 0.001) continue;
      put(z++, x, y, zz, q, s, h, col, e);
      if (t < 10.4 && y > -0.5) { const gx = Math.round(x + 32), gz = Math.round(zz + 16); if (gx >= 0 && gx < 64 && gz >= 0 && gz < 32) { const p = (gz * 64 + gx) * 4, k = (c.lv || c.word || e > 0.3) ? 0.6 + e * 0.8 : 0; G[p] += col[0] * k; G[p + 1] += col[1] * k; G[p + 2] += col[2] * k; } }
    }
    if (t > 10.8) for (let sl = 0; sl < 16; sl++) { const L = LG[sl], dn = seg(t, lockTime(sl), lockTime(sl) + 0.05); const p0 = Math.round((LOGO_C[0] + (L.x - 0.39) * LOGO_SIZE) + 32), p1 = Math.round((LOGO_C[1] + (L.y - 0.39) * LOGO_SIZE) + 16); const c = L.rgb.map(lin); for (let a = 0; a < 2; a++) for (let b = 0; b < 2; b++) { const p = ((p1 + b) * 64 + p0 + a) * 4; for (let j = 0; j < 3; j++) G[p + j] += c[j] * dn * (0.9 + 1.5 * Math.exp(-Math.abs(t - 12) * 4)); } }
    // drifting motes: tiny cells that give the air some depth
    const dv = seg(t, 2.02, 2.4) * (1 - seg(t, 3.6, 3.85)) + seg(t, 10, 10.4) * 0.9;
    if (dv > 0) for (const d of dust) {
      E.set(d.a + t * d.b, t * d.c * 2, d.a); const push = t < 3.4 ? ease.out3(seg(t, 2, 3.2)) : 1;
      put(z++, TX + (d.x - TX) * push, d.y + Math.sin(t * 0.8 + d.a) * 0.4, d.z * push, Q.setFromEuler(E), d.s * dv, d.s * dv * 0.8, ramps[now][d.b > 0.5 ? 4 : 2], 1.2);
    }
    geo.instanceCount = z; for (const a of attrs) { a.clearUpdateRanges(); a.addUpdateRange(0, z * a.itemSize); a.needsUpdate = true; }
    gridTex.needsUpdate = true;

    // ----- beams
    for (let n = 0; n < beams.length; n++) {
      const b = beams[n], dt = t - b.t, k = dt < 0 ? seg(dt, -0.22, 0) : Math.exp(-dt * 7);
      const top = 0.09 + cells[b.id].hgt; const zz = wz(b.row) + REPOS[b.k].z;
      bA.array.set([wx(b.col), dt < 0 ? top + (-dt / 0.22) * 22 : top, zz, b.w], n * 4);
      bB.array[n] = (t < 3.7 || t > 6 ? 0 : 1) * k * b.amp * (dt > 0.7 ? 0 : 1);
    }
    beam.visible = t > 3.7 && t < 6; bA.needsUpdate = bB.needsUpdate = true;

    // ----- UI planes
    const P = pop.m, up = ui.amt;
    const [cx, cz] = [POP.x + 210 / 17, POP.z + 185 / 17];
    pop.m.visible = bar.m.visible = up > 0; over.m.visible = up > 0 && t > 6.7 && t < 10;
    ptr.m.visible = t >= 6 && t < 7.95;
    if (up > 0) {
      const acc = ACCENTS[now], pr = ease.out3(seg(t, 6.2, 7.0)), hv = ui.hover, prk = Math.round(pr * 400) / 400;
      pop.draw(`${prk}${acc}`, c => { UI.drawPopover(c, { accent: acc, progress: prk, hover: null, hoverAmt: 0, cells: false }); c.strokeStyle = 'rgba(255,255,255,0.20)'; c.lineWidth = 1; c.beginPath(); c.roundRect(0.5, 0.5, UI.POPOVER.w - 1, UI.POPOVER.h - 1, 11.5); c.stroke(); });
      if (over.m.visible) over.draw(`h${hv.amt.toFixed(2)}`, c => { if (hv.amt > 0) UI.drawPopover(c, { accent: ACCENTS.green, progress: 1, hover: hv, hoverAmt: hv.amt, cells: false, only: 'hover' }); });
      bar.draw(`${ui.tray.toFixed(2)}`, c => UI.drawMenuBar(c, BAR_W, { accent: acc, trayActive: ui.tray }));
      const fall = ui.fall;
      P.position.set(cx, -0.02 + ui.drop - fall * 16, cz); P.rotation.set(fall * 0.9, 0, fall * 0.25); P.scale.setScalar(ui.scale); P.material.uniforms.uOp.value = up;
      over.m.position.set(cx, 0.12, cz);
      bar.m.position.set(cx, -0.02 - fall * 12, POP.z - (14 + 5) / 17 - (1 - up) * 3); bar.m.rotation.set(-fall * 0.7, 0, 0); bar.m.material.uniforms.uOp.value = up;
    }
    if (ptr.m.visible) {
      const p = ui.pointer; ptr.draw(`${p.press.toFixed(2)}`, c => { c.translate(6, 6); UI.drawPointer(c, { press: p.press }); });
      ptr.m.position.set(p.x + 14 / 17 * 1.35, 0.4, p.z + 14 / 17 * 1.35); ptr.m.scale.setScalar(1.35); ptr.m.material.uniforms.uOp.value = p.op;
    }

    // ----- uniforms
    U.uFlat.value = seg(t, 6, 6.35) * (1 - seg(t, 10, 10.5) * 0.75);
    const fy = -0.02 - 2.4 * ease.out3(seg(t, 6, 6.5)) - 1.6 * ease.io3(seg(t, 10, 11));
    floor.position.y = fy; U.uFloorY.value = fy;
    U.uField.value = seg(t, 2, 2.05) * mix(1, 1.15, up) * (1 - 0.82 * seg(t, 11.2, 12.4));
    U.uGlow.value = t < 2 ? 0.5 + seg(t, 1.5, 2) * 1.2 : mix(1, 0.45, up);
    const a = accs[now]; U.uAccent.value.set(a[0], a[1], a[2]); U.uPrev.value.fromArray(accs[was]); U.uWipe.value.set(TX, TZ, wipe); U.uDim.value = seg(t, 11.6, 12);
    const ring = (i, x, zz, r, amp) => U.uRing.value[i].set(x, zz, r, Math.max(0, amp));
    ring(0, TX, TZ, (t - 2) * 95, t >= 2 && t < 3.2 ? 1.5 * Math.exp(-(t - 2) * 2.4) : 0);
    ring(1, cx, cz, (t - 6) * 55, t >= 6 && t < 7 ? 1.1 * Math.exp(-(t - 6) * 3.2) : 0);
    ring(2, TX, TZ, (t - ht) * 280, hi && t < ht + 0.9 ? 1.3 * Math.exp(-(t - ht) * 4.5) : 0);
    ring(3, LOGO_C[0], LOGO_C[1], 3 + (t - 12) * 30, t >= 12 ? 0.9 * Math.exp(-(t - 12) * 2.2) : 0);
    U.uPop.value.set(cx, cz, up * (1 - ui.fall));
    U.uSheen.value = t > 12.35 && t < 13.6 ? mix(-9, 9, ease.io3(seg(t, 12.4, 13.4))) : -99;
    U.uFog.value = mix(0.011, 0.022, seg(t, 3.8, 4.4) * (1 - seg(t, 5.6, 6)));

    // ----- camera, with lens shift and sub-frame jitter for AA, focus and motion blur
    const C = camAt(t, W, H), vh = Math.max(C.h, C.w / (W / H)), f = Math.tan(C.fov * Math.PI / 360), dist = vh / 2 / f;
    const ce = Math.cos(C.el), dir = Vtmp.set(ce * Math.sin(C.az), Math.sin(C.el), ce * Math.cos(C.az));
    cam.fov = C.fov; cam.aspect = W / H; cam.near = Math.max(0.2, dist * 0.02); cam.far = dist + 400;
    const T = new THREE.Vector3(C.x, C.y, C.z);
    cam.position.copy(T).addScaledVector(dir, dist);
    cam.up.set(-Math.sin(C.az) * Math.sin(C.el), Math.cos(C.el), -Math.cos(C.az) * Math.sin(C.el)).applyAxisAngle(dir, C.roll);
    cam.lookAt(T); cam.updateMatrixWorld();
    const right = new THREE.Vector3().setFromMatrixColumn(cam.matrixWorld, 0), upv = new THREE.Vector3().setFromMatrixColumn(cam.matrixWorld, 1);
    const lx = o.lens[0] * C.ap, ly = o.lens[1] * C.ap;
    cam.position.addScaledVector(right, lx).addScaledVector(upv, ly); cam.updateMatrixWorld();
    cam.updateProjectionMatrix();
    const pm = cam.projectionMatrix.elements;
    // off-axis frustum: keep the focal plane still while the lens moves, plus composition shift
    pm[8] += -lx * pm[0] / dist - C.sx * 2 - o.px[0] * 2 / W; pm[9] += -ly * pm[5] / dist - C.sy * 2 - o.px[1] * 2 / H;
    cam.projectionMatrixInverse.copy(cam.projectionMatrix).invert();
    U.uCam.value.copy(cam.position);
    U.uGloss.value.set(o.lens[0] * 0.10, o.lens[1] * 0.10);
    mirror.visible = t > 2.02 && t < 6; U.uAlpha.value = mirror.visible ? 0.80 : 1;
  }
  { const seen = new Set(); for (const c of cells) if (!c.k && c.lv >= 1 && popStage(9).vis(c.col)) { const s = (c.i * 7) % 16; if (!seen.has(s)) { seen.add(s); c.master = true; } } if (seen.size !== 16) throw new Error('logo slots ' + seen.size); }
  return { scene, cam, update };
}
