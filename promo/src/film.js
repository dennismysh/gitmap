// Film engine: many jittered sub-frames per frame give true motion blur, depth of
// field and anti-aliasing; then bloom and grade in HDR; then the type layer on top.
import * as THREE from 'three';
import { FPS, DUR, rng } from './data.js';
import { createWorld } from './world.js';
import { drawOverlay } from './overlay.js';
import { seg } from './moves.js';
import * as UI from './ui.js';

const VS = `varying vec2 v; void main(){ v = uv; gl_Position = vec4(position.xy, 0.0, 1.0); }`;
const COPY = `precision highp float; varying vec2 v; uniform sampler2D a; uniform float k; void main(){ gl_FragColor = vec4(min(texture2D(a, v).rgb, vec3(24.0)) * k, 1.0); }`;
const DOWN = `precision highp float; varying vec2 v; uniform sampler2D a; uniform vec2 px; uniform float first;
vec3 s(vec2 o){ return texture2D(a, v + o * px).rgb; }
void main(){ vec3 c = s(vec2(0.0))*0.125 + (s(vec2(-1,-1))+s(vec2(1,-1))+s(vec2(-1,1))+s(vec2(1,1)))*0.125
  + (s(vec2(-2,-2))+s(vec2(2,-2))+s(vec2(-2,2))+s(vec2(2,2)))*0.03125 + (s(vec2(0,-2))+s(vec2(0,2))+s(vec2(-2,0))+s(vec2(2,0)))*0.0625;
  if (first > 0.5) { float l = max(c.r, max(c.g, c.b)); c *= smoothstep(0.45, 1.5, l); } gl_FragColor = vec4(c, 1.0); }`;
const UP = `precision highp float; varying vec2 v; uniform sampler2D a, b; uniform vec2 px; uniform float r;
vec3 s(vec2 o){ return texture2D(a, v + o * px).rgb; }
void main(){ vec3 c = s(vec2(0.0))*4.0 + (s(vec2(-1,0))+s(vec2(1,0))+s(vec2(0,-1))+s(vec2(0,1)))*2.0 + s(vec2(-1,-1))+s(vec2(1,-1))+s(vec2(-1,1))+s(vec2(1,1));
  gl_FragColor = vec4(texture2D(b, v).rgb + c / 16.0 * r, 1.0); }`;
const GRADE = `precision highp float; varying vec2 v; uniform sampler2D a, b; uniform float t, bloom, ca, fade, flash, asp, vig;
float h(vec2 p){ vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
vec3 enc(vec3 c){ return mix(c * 12.92, 1.055 * pow(max(c, 0.0), vec3(1.0/2.4)) - 0.055, step(0.0031308, c)); }
void main(){ vec2 d = v - 0.5; vec2 o = d * dot(d, d) * ca;
  vec3 c = vec3(texture2D(a, v - o).r, texture2D(a, v).g, texture2D(a, v + o).b) + texture2D(b, v).rgb * bloom;
  c += flash * vec3(0.30, 1.0, 0.42) * exp(-dot(d, d) * 5.0);
  vec2 e = d * vec2(asp > 1.0 ? 1.0 : 0.8, asp > 1.0 ? 0.85 : 1.0); c *= 1.0 - vig * smoothstep(0.12, 0.62, dot(e, e) * 1.6);
  // leave colours under 0.6 exactly as the app has them; roll the rest toward white
  float m = max(c.r, max(c.g, c.b)), k = 0.6; if (m > k) { float n = k + (1.0 - k) * (1.0 - exp(-(m - k) / (1.0 - k))); float over = clamp((m - n) / (m + 1.5), 0.0, 1.0); c = mix(c * n / m, vec3(n), over * 0.75); }
  c = enc(c * fade);
  float g = h(gl_FragCoord.xy + fract(t * 7.13) * 911.0) + h(gl_FragCoord.xy + 37.0 + fract(t * 3.71) * 577.0) - 1.0;
  c += g * (0.010 + 0.010 * (1.0 - c.g)) * step(0.001, fade); gl_FragColor = vec4(c, 1.0); }`;

export async function createFilm(W, H) {
  await UI.loadUiFonts?.();
  await Promise.all(['800 60px "Inter Display"', '600 60px "Inter Display"', '500 40px "JetBrains Mono"', '16px "Inter"'].map(f => document.fonts.load(f)));
  const out = document.createElement('canvas'); out.width = W; out.height = H; const ctx = out.getContext('2d', { alpha: false });
  const gl = document.createElement('canvas');
  const R = new THREE.WebGLRenderer({ canvas: gl, antialias: false, alpha: false, preserveDrawingBuffer: true });
  R.setPixelRatio(1); R.setSize(W, H, false); R.autoClear = false; R.outputColorSpace = THREE.LinearSRGBColorSpace; R.setClearColor(0x000000, 1);
  const world = await createWorld(R);
  const rt = (w, h, type = THREE.HalfFloatType, depth = false) => new THREE.WebGLRenderTarget(w, h, { type, depthBuffer: depth, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter });
  const one = rt(W, H, THREE.HalfFloatType, true), acc = rt(W, H, THREE.HalfFloatType), L = 7;
  const dn = [], up = []; for (let i = 0, w = W, h = H; i < L; i++) { w = Math.max(2, w >> 1); h = Math.max(2, h >> 1); dn.push(rt(w, h)); up.push(rt(w, h)); }
  const qs = new THREE.Scene(), qc = new THREE.Camera(), quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2)); quad.frustumCulled = false; qs.add(quad);
  const M = (fs, u, x = {}) => new THREE.ShaderMaterial({ vertexShader: VS, fragmentShader: fs, depthTest: false, depthWrite: false, uniforms: Object.fromEntries(Object.entries(u).map(([k, v]) => [k, { value: v }])), ...x });
  const copy = M(COPY, { a: null, k: 1 }, { blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor, transparent: true });
  const down = M(DOWN, { a: null, px: new THREE.Vector2(), first: 0 }), upm = M(UP, { a: null, b: null, px: new THREE.Vector2(), r: 1 });
  const grade = M(GRADE, { a: null, b: null, t: 0, bloom: 0, ca: 0, fade: 1, flash: 0, asp: W / H, vig: 0.55 });
  const pass = (m, target) => { quad.material = m; R.setRenderTarget(target); R.render(qs, qc); };

  // Low-discrepancy sub-frame pattern (R2 sequence)
  const pat = n => Array.from({ length: n }, (_, i) => { const a = (0.5 + i * 0.7548776662) % 1, b = (0.5 + i * 0.5698402910) % 1, r = Math.sqrt((i + 0.5) / n), th = i * 2.399963; return { px: [a - 0.5, b - 0.5], lens: [r * Math.cos(th), r * Math.sin(th)], k: (i + 0.5) / n }; });
  // whip moves need twice the sub-frames; held shots do not
  const fast = t => [[2, 2.45], [3.7, 6.4], [8, 8.2], [8.5, 8.7], [9, 9.2], [9.5, 9.7], [10, 12.15]].some(([a, b]) => t >= a && t < b);
  function draw(t, base = 8, shutter = 0.5) {
    const sub = fast(t) ? base * 2 : base;
    R.setRenderTarget(acc); R.clear();
    for (const s of pat(sub)) {
      let ts = t + (s.k - 0.5) * shutter / FPS;
      // a cut never smears: keep every sub-frame on this frame's side of the hit
      for (const c of [2, 6, 8, 8.5, 9, 9.5, 10, 12]) if (t >= c - 1e-6 && ts < c) ts = c; else if (t < c - 1e-6 && ts >= c) ts = c - 1e-4;
      world.update(Math.max(0, Math.min(DUR, ts)), W, H, s);
      R.setRenderTarget(one); R.clear(); R.render(world.scene, world.cam);
      copy.uniforms.a.value = one.texture; copy.uniforms.k.value = 1 / sub; pass(copy, acc);
    }
    let src = acc; dn.forEach((d, i) => { down.uniforms.a.value = src.texture; down.uniforms.px.value.set(1 / src.width, 1 / src.height); down.uniforms.first.value = i ? 0 : 1; pass(down, d); src = d; });
    let low = dn[L - 1]; for (let i = L - 2; i >= 0; i--) { upm.uniforms.a.value = low.texture; upm.uniforms.b.value = dn[i].texture; upm.uniforms.px.value.set(1 / low.width, 1 / low.height); upm.uniforms.r.value = 0.92; pass(upm, up[i]); low = up[i]; }
    const g = grade.uniforms, hit = (at, amp, dec) => t >= at - 1e-6 ? amp * Math.exp(-(t - at) * dec) : 0;
    g.a.value = acc.texture; g.b.value = low.texture; g.t.value = t;
    const app = seg(t, 6, 6.4) * (1 - seg(t, 10, 10.4));
    g.bloom.value = 0.16 - app * 0.10;
    g.ca.value = 0.006 * (1 - app * 0.75) + hit(2, 0.07, 6) + hit(6, 0.05, 8) + hit(12, 0.03, 7) + [8, 8.5, 9, 9.5, 10].reduce((s, a) => s + hit(a, 0.02, 9), 0);
    g.flash.value = hit(2, 0.6, 90) + hit(6, 0.03, 45) + hit(12, 0.08, 14);
    g.fade.value = (1 - seg(t, 13.80, 13.98)); g.vig.value = 0.6 - app * 0.3;
    pass(grade, null);
    ctx.globalAlpha = 1; ctx.drawImage(gl, 0, 0);
    ctx.save(); drawOverlay(ctx, t, W, H); ctx.restore();
    const f = seg(t, 13.80, 13.98); if (f) { ctx.save(); ctx.globalAlpha = f; ctx.fillStyle = '#000'; ctx.fillRect(0, 0, W, H); ctx.restore(); }
  }
  return { canvas: out, draw, R };
}
