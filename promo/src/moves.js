// Timing curves, camera takes and the app window's stage directions.
import { TODAY, days, rng } from './data.js';
import { cellRect, VISIBLE_COLS } from './ui.js';
import { terminalLayout } from './overlay.js';

export const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
export const seg = (t, a, b) => clamp((t - a) / (b - a));
export const mix = (a, b, k) => a + (b - a) * k;
export const ease = {
  lin: k => k, in2: k => k * k, in3: k => k ** 3, in5: k => k ** 5, out3: k => 1 - (1 - k) ** 3, out5: k => 1 - (1 - k) ** 5,
  io3: k => k < 0.5 ? 4 * k ** 3 : 1 - (2 - 2 * k) ** 3 / 2, ios: k => 0.5 - Math.cos(Math.PI * k) / 2,
  outBack: k => k <= 0 ? 0 : 1 + 2.3 * (k - 1) ** 3 + 1.3 * (k - 1) ** 2, expo: k => k >= 1 ? 1 : 1 - 2 ** (-9 * k),
};
export const wx = col => col - 26, wz = row => row - 3;
export const REPOS = [{ z: 0 }, { z: -9, density: 0.6 }, { z: 9, density: 0.5 }, { z: -18, density: 0.7 }, { z: 18, density: 0.4 }, { z: -27, density: 0.5 }];

const r0 = cellRect(TODAY.col, 0);             // window origin in world units
export const POP = { x: wx(TODAY.col) - (r0.x + 7) / 17, z: wz(0) - (r0.y + 7) / 17 };
export const LOGO_C = [POP.x + 210 / 17, POP.z + 185 / 17];
export const LOGO_SIZE = 8;                    // world size of the 4x4 block, edge to edge
export const lockTime = n => 12 - (1 - n / 15) ** 1.25;

const HOVER = (() => { let b = null; for (const d of days) if (d.col >= TODAY.col - 13 && d.col <= TODAY.col - 6 && d.row > 0 && d.row < 5 && (!b || d.commits > b.commits)) b = d; return b; })();
export function popStage(t) {
  const amt = seg(t, 5.97, 6.05) * (1 - seg(t, 10.15, 10.5)), fall = ease.in2(seg(t, 10.0, 10.5));
  const hx = wx(HOVER.col), hz = wz(HOVER.row), tx = LOGO_C[0], tz = POP.z - 19 / 17;
  const k = ease.io3(seg(t, 6.35, 6.98)), out = ease.in3(seg(t, 7.6, 7.95));
  return {
    amt, fall, drop: 0, scale: 1 + 0.05 * Math.exp(-Math.max(0, t - 6) * 9), vis: c => c >= VISIBLE_COLS[0] && c <= TODAY.col + 1 && c <= 52,
    tray: seg(t, 5.97, 6.05), hover: { col: HOVER.col, row: HOVER.row, amt: seg(t, 6.97, 7.03) * (1 - seg(t, 7.8, 7.95)) },
    pointer: { x: mix(tx, hx, k) + out * 9, z: mix(tz, hz, k) - Math.sin(k * Math.PI) * -1.5 + out * 12, press: Math.exp(-Math.max(0, t - 6) * 9), op: seg(t, 5.999, 6) * (1 - seg(t, 7.7, 7.95)) },
  };
}

const D = Math.PI / 180;
// h, w: world size that must fit at the focal point. sx, sy: composition shift as a fraction of the frame.
function keys(W, H) {
  const wide = W > H, tl = terminalLayout(null, 1.45, W, H), h1 = (14 / 17) * H / tl.cursorSize;
  const T = { x: wx(TODAY.col), z: wz(TODAY.row) }, P = { x: LOGO_C[0], z: LOGO_C[1] - 0.6 };
  const lh = LOGO_SIZE;
  const fin = wide ? { h: lh / 0.36, w: 0, sx: 0, sy: 0.18 } : { h: 0, w: lh / 0.42, sx: 0, sy: 0.22 };
  const app = wide ? { sx: 0.25, sy: 0.0 } : { sx: 0, sy: 0.12 }, aw = wide ? 0 : 26.6, ah = wide ? 33 : 0;
  const k = (t, o, e = 'lin') => ({ t, y: 0, h: 0, w: 0, az: 0, el: 90, roll: 0, fov: 30, sx: 0, sy: 0, ap: 0, ...o, e });
  return [
    k(0, { ...T, h: h1 }), k(1.5, { ...T, h: h1 }),
    k(1.98, { ...T, h: h1 * 0.42, roll: -5 }, 'in3'), k(2.0, { ...T, h: h1 * 0.40, roll: -5 }),
    k(2.36, { x: 0.3, z: -0.2, w: wide ? 41 : 40, h: 20, az: -7, el: 58, roll: 0, fov: 34, ap: 0.12 }, 'expo'),
    k(3.0, { x: 0, z: 0, w: wide ? 38.5 : 39, h: 19, az: -3, el: 63, fov: 34, ap: 0.12 }),
    k(3.68, { x: 0, z: 0.4, w: wide ? 47 : 38, h: 20, az: 7, el: 55, fov: 34, ap: 0.15 }, 'ios'),
    k(4.3, { x: -12, z: 0.5, y: 1.6, h: wide ? 16 : 26, az: -48, el: 25, roll: 4, fov: 44, ap: 0.10 }, 'io3'),
    k(5.5, { x: 15, z: 0.5, y: 1.6, h: wide ? 17 : 26, az: -64, el: 27, roll: -3, fov: 46, ap: 0.10 }, 'lin'),
    k(6.0, { ...P, h: ah * 0.86, w: aw * 0.88, ...app, az: 9, el: 72, roll: 1, fov: 34 }, 'io3'),
    k(6.55, { ...P, h: ah, w: aw, ...app, az: 3, el: 80, fov: 30 }, 'expo'),
    k(7.8, { ...P, h: ah * 0.86, w: aw * 0.975, ...app, sx: wide ? 0.22 : 0, az: -4, el: 82, fov: 30 }),
    k(8.0, { ...P, h: ah * 0.98, w: aw, ...app, az: -8, el: 74, fov: 30 }, 'in2'),
    k(8.45, { ...P, h: ah * 1.03, w: aw * 1.1, ...app, az: -14, el: 62, roll: 2, fov: 32 }, 'expo'),
    k(8.95, { ...P, h: ah * 1.03, w: aw * 1.1, ...app, az: 14, el: 64, roll: -2, fov: 32 }, 'expo'),
    k(9.45, { ...P, h: ah * 1.03, w: aw * 1.1, ...app, az: -9, el: 56, roll: 2, fov: 34 }, 'expo'),
    k(9.98, { ...P, h: ah * 0.92, w: aw, ...app, az: 6, el: 72, fov: 34 }, 'expo'),
    k(11.0, { x: LOGO_C[0], z: LOGO_C[1], y: 0, h: wide ? 31 : 42, w: 0, az: 24, el: 52, roll: -6, fov: 40, sx: 0, sy: fin.sy * 0.5, ap: 0.1 }, 'ios'),
    k(12.0, { x: LOGO_C[0], z: LOGO_C[1], y: 0.9, ...fin, h: fin.h * 0.93, w: fin.w * 0.93, az: 0, el: 86, fov: 24 }, 'io3'),
    k(12.45, { x: LOGO_C[0], z: LOGO_C[1], y: 0.9, ...fin, az: -3, el: 84, fov: 24 }, 'expo'),
    k(14.0, { x: LOGO_C[0], z: LOGO_C[1], y: 0.9, ...fin, h: fin.h * 0.985, w: fin.w * 0.985, az: 0, el: 87, fov: 24 }, 'out3'),
  ];
}
const memo = {};
const noise = (() => { const r = rng(9), v = Array.from({ length: 512 }, () => r() * 2 - 1); return x => { const i = Math.floor(x), f = x - i, s = f * f * (3 - 2 * f); return mix(v[((i % 512) + 512) % 512], v[(((i + 1) % 512) + 512) % 512], s); }; })();
export const SHAKES = [[1.5, 0.012, 16], [2.0, 0.05, 7], [6.0, 0.055, 9], [8, 0.018, 11], [8.5, 0.018, 11], [9, 0.018, 11], [9.5, 0.018, 11], [10, 0.022, 9], [12, 0.022, 9], ...Array.from({ length: 8 }, (_, i) => [4 + i / 4, 0.011, 14])];
export function camAt(t, W, H) {
  const K = memo[`${W}x${H}`] ??= keys(W, H); let i = 0; while (i < K.length - 2 && t >= K[i + 1].t) i++;
  const a = K[i], b = K[i + 1], k = ease[b.e](seg(t, a.t, b.t)), o = {};
  // blend the resolved view height, so landscape and portrait keys mix cleanly
  const vh = q => Math.max(q.h, q.w / (W / H)); let kp = k;
  o.h = Math.exp(mix(Math.log(vh(a)), Math.log(vh(b)), k)); o.w = 0;
  // leaving the cursor, pan in step with the zoom so the frame is never empty
  if (a.t === 2) kp = (o.h - vh(a)) / (vh(b) - vh(a));
  for (const n of ['x', 'y', 'z']) o[n] = mix(a[n], b[n], kp);
  for (const n of ['fov', 'sx', 'sy', 'ap']) o[n] = mix(a[n], b[n], k);
  for (const n of ['az', 'el', 'roll']) o[n] = mix(a[n], b[n], k) * D;
  let s = 0; for (const [at, amp, dec] of SHAKES) if (t >= at) s += amp * Math.exp(-(t - at) * dec);
  s += 0.007 * ease.in2(seg(t, 1.55, 1.95)) * (t < 1.97 ? 1 : 0);
  o.sx += noise(t * 34) * s; o.sy += noise(t * 34 + 99) * s; o.roll += noise(t * 27 + 50) * s * 0.7;
  return o;
}
