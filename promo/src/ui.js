// GitMap's own UI as Canvas2D, in points. Every number here comes from running the app's
// real update() under egui 0.32 at 2 pixels per point and dumping the shapes it paints,
// so text sits on the same half-point grid as on a Retina display.
import { COLS, ROWS, TODAY, days, stats, levelColor } from './data.js';

export const POPOVER = { w: 420, h: 370 };
const REPOS = 12, CELL = 14, PITCH = 17, GRID_Y = 51.5;
const rgb = (c, a = 1) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;
const clamp = v => Math.max(0, Math.min(1, v));
const snap = v => Math.round(v * 2) / 2;              // to a pixel at 2x
const BG = [13, 17, 23], TEXT = [230, 237, 243], DIM = [139, 148, 158], FAINT = [100, 110, 120];
const WIDGET = [60, 60, 60], WHITE = [255, 255, 255];

// ---------- fonts: the ones egui embeds ----------
const FACES = [['GM Ubuntu', 'Ubuntu-Light'], ['GM Noto Emoji', 'NotoEmoji-Regular'], ['GM Emoji Icon', 'emoji-icon-font']];
let loading;
export function loadUiFonts() {                       // await once before the first draw
  return loading ??= Promise.all(FACES.map(async ([name, file]) => {
    const face = new FontFace(name, `url(${new URL(`./fonts/${file}.ttf`, import.meta.url)})`);
    document.fonts.add(await face.load());
  })).then(() => {});
}

// Ubuntu-Light advances in 1/1000 em. egui does no kerning with this font.
const ADV = { a: 509, b: 583, c: 460, d: 583, e: 548, f: 376, g: 573, h: 569, i: 237, j: 237, k: 495, l: 255, m: 863, n: 569, o: 582, p: 583, q: 583, r: 374, s: 428, t: 387, u: 569, v: 480, w: 775, x: 499, y: 474, z: 455, A: 641, B: 630, C: 609, D: 702, E: 555, F: 520, G: 658, H: 692, I: 248, J: 487, K: 599, L: 502, M: 865, N: 709, O: 774, P: 592, Q: 774, R: 618, S: 517, T: 548, U: 680, V: 624, W: 921, X: 608, Y: 569, Z: 560, ' ': 228, '+': 564, '-': 282, ':': 246, ',': 246 };
const adv = ch => (ADV[ch] ?? 564) / 1000;            // digits are all 564
// egui rounds the line height in pixels, so the drawn em differs a little from the asked size
const em = (size, height = 1.121, tweak = 1) => Math.round(size * 2 * height * tweak) / height / 2;

function layout(str, size) {
  const e = em(size), xs = [];
  let x = 0;
  for (const ch of str) { xs.push(x); x = snap(x + adv(ch) * e); }
  const w = xs.length ? xs.at(-1) + adv(str.at(-1)) * e : 0;
  return { e, xs, w: Math.round(w * 32) / 32 };
}
function glyph(ctx, ch, x, y) {
  // egui draws light text with alpha 2c - c^2 for coverage c, which is what two passes give
  ctx.fillText(ch, x, y);
  ctx.fillText(ch, x, y);
}
function setFont(ctx, px, family) {
  ctx.font = `${px}px "${family}"`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'alphabetic';
  ctx.fontKerning = 'none';
  ctx.textRendering = 'geometricPrecision';
}
// top-left x,y of the galley; asc = baseline below the top. Returns the width.
function text(ctx, str, x, y, size, asc, color, alpha = 1) {
  const { e, xs, w } = layout(str, size);
  setFont(ctx, e, 'GM Ubuntu');
  ctx.fillStyle = rgb(color, alpha);
  const x0 = snap(x), y0 = snap(y) + asc;
  [...str].forEach((ch, i) => ch !== ' ' && glyph(ctx, ch, x0 + xs[i], y0));
  return w;
}
function box(ctx, x0, y0, x1, y1, r, fill) {
  ctx.fillStyle = fill;
  ctx.beginPath();
  ctx.roundRect(x0, y0, x1 - x0, y1 - y0, r);
  ctx.fill();
}

// ---------- heatmap geometry ----------
// scroll_offset_for_new_view puts today's column pitch at the right margin (x = 404).
// egui clips a scroll area 3 pt outside its rect, so cells show from x = 13 to 407.
export const CLIP = { x0: 13, x1: 407 };
export function cellRect(col, row) {                  // x, y = top-left
  return { x: 404 - (TODAY.col + 1 - col) * PITCH, y: GRID_Y + row * PITCH, w: CELL, h: CELL };
}
const inClip = c => { const { x } = cellRect(c, 0); return x + CELL > CLIP.x0 && x < CLIP.x1; };
const shown = Array.from({ length: COLS }, (_, c) => c).filter(inClip);
export const VISIBLE_COLS = [shown[0], shown.at(-1)];

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
function hoverInfo({ col, row }) {
  const d = days[col * 7 + row], t = new Date(d.ms);
  const date = `${MONTHS[t.getUTCMonth()]} ${String(t.getUTCDate()).padStart(2, '0')}, ${t.getUTCFullYear()}`;
  return d.commits ? `${date}: ${d.commits} commits, +${d.add} -${d.del} lines` : `${date}: No commits`;
}
function drawHover(ctx, { col, row }, a) {
  const q = cellRect(col, row);
  ctx.save();
  ctx.beginPath();
  ctx.rect(CLIP.x0, GRID_Y, CLIP.x1 - CLIP.x0, 119);  // the app cuts off the stroke's top on row 0
  ctx.clip();
  ctx.strokeStyle = rgb(WHITE, a);
  ctx.lineWidth = 1.5;
  ctx.beginPath();                                    // the stroke lies outside the cell
  ctx.roundRect(q.x - 0.75, q.y - 0.75, CELL + 1.5, CELL + 1.5, 3.75);
  ctx.stroke();
  ctx.restore();
  text(ctx, hoverInfo({ col, row }), 16, 206.5, 12, 11.5, DIM, a);
  box(ctx, 16, 168.5, 404, 170.5, 1, rgb([10, 10, 10], 0.4 * a));
  box(ctx, 235, 168.5, 397, 170.5, 1, rgb([180, 180, 180], 0.6 * a));
}

// ---------- popover ----------
// s.only === 'hover' draws just the hover stroke and info line, to stack above 3D cells.
export function drawPopover(ctx, s) {
  const accent = s.accent ?? '#39d353', p = clamp(s.progress ?? 1), hov = s.hover ? clamp(s.hoverAmt ?? 1) : 0;
  ctx.save();
  if (s.only === 'hover') {
    if (hov) drawHover(ctx, s.hover, hov);
    ctx.restore();
    return;
  }
  box(ctx, 0, 0, POPOVER.w, POPOVER.h, 12, rgb(BG));

  // header
  text(ctx, 'gitmap', 16, 16, 18, 16.5, TEXT);
  yearButton(ctx, 96, '\u25C0');
  text(ctx, '2026', 124.97, 17, 16, 15, TEXT);
  yearButton(ctx, 169, '\u25B6');
  combo(ctx, 196, 306, 'Commits');
  combo(ctx, 314, 404, '12 months');

  // heatmap; the day labels are scrolled out of view, as in the app
  if (s.cells) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(CLIP.x0, GRID_Y, CLIP.x1 - CLIP.x0, 119);
    ctx.clip();
    for (let c = VISIBLE_COLS[0]; c <= VISIBLE_COLS[1]; c++) for (let r = 0; r < ROWS; r++) {
      const q = cellRect(c, r);
      box(ctx, q.x, q.y, q.x + CELL, q.y + CELL, 3, rgb(levelColor(days[c * 7 + r].level, accent)));
    }
    ctx.restore();
  }
  if (hov) {                                          // egui's scroll bar shows while the pointer is over the grid
    drawHover(ctx, s.hover, hov);
  }

  // legend
  text(ctx, 'Less', 16, 184.25, 11, 10, DIM);
  for (let l = 0; l <= 4; l++) box(ctx, 45.5 + l * 20, 184.5, 57.5 + l * 20, 196.5, 2, rgb(levelColor(l, accent)));
  text(ctx, 'More', 145.28, 184.25, 11, 10, DIM);

  ctx.fillStyle = rgb(WIDGET);
  ctx.fillRect(16, 230, 388, 1);

  // settings row
  box(ctx, 16, 240.5, 84.5, 258.5, 2, rgb(WIDGET));
  icon(ctx, '\u2699', 20, 254.5, 'GM Emoji Icon', 1, 0.9);
  text(ctx, 'Settings', 34.5, 242.25, 12.5, 11.5, TEXT);
  text(ctx, `${REPOS} repos`, 92.34, 243.25, 11, 10, FAINT);

  // stats: each number keeps its final width and counts up against its label
  let x = 16;
  const num = (v, sign, y, size, asc, color) => {
    const w = layout(sign + v, size).w, str = sign + Math.round(v * p);
    text(ctx, str, x + snap(w - layout(str, size).w), y, size, asc, color);
    x += w + 8;
  };
  const stat = (v, label, y) => {
    num(v, '', y, 13, 12, WHITE);
    x += text(ctx, label, x, y + 1.25, 11, 10, DIM) + 16;
  };
  stat(stats.commits, 'commits', 267);
  num(stats.add, '+', 268.25, 11, 10, [63, 185, 80]);
  num(stats.del, '-', 268.25, 11, 10, [248, 81, 73]);
  x = 16;
  stat(stats.active, 'active days', 288);
  stat(stats.streak, 'day streak', 288);
  stat(stats.longest, 'longest', 288);
  ctx.restore();
}
function icon(ctx, ch, x, y, family, height, tweak) {
  setFont(ctx, em(12.5, height, tweak), family);
  ctx.fillStyle = rgb(TEXT);
  glyph(ctx, ch, x, y);
}
function yearButton(ctx, x, ch) {
  box(ctx, x, 19, x + 21, 33.5, 2, rgb(WIDGET));
  icon(ctx, ch, x + 4, 30, 'GM Noto Emoji', 2789 / 2048, 0.81);
}
function combo(ctx, x0, x1, label) {
  box(ctx, x0, 17.5, x1, 35.5, 2, rgb(WIDGET));
  text(ctx, label, x0 + 4, 19, 12.5, 11.5, TEXT);
  ctx.fillStyle = 'rgb(180,180,180)';
  ctx.beginPath();
  ctx.moveTo(x1 - 15.9, 23.1); ctx.lineTo(x1 - 6.1, 23.1); ctx.lineTo(x1 - 11, 29.4);
  ctx.fill();
}

// ---------- logo ----------
// Measured from assets/gitmap-green.png (1024 px): 186 px cells every 232 px, 882 px in all,
// normalised to the 4x4 block's own bounds so that it is centred on 0.5, 0.5.
// level 0-4 indexes LOGO_RGB (exact PNG colours) and TRAY_ALPHA (gitmap-transparent.png).
const LOGO_LEVELS = [1, 2, 3, 2, 2, 3, 4, 3, 1, 3, 4, 2, 0, 1, 2, 1];
const LOGO_RGB = [[6, 25, 9], [14, 52, 20], [25, 94, 37], [39, 147, 58], [57, 211, 83]];
const TRAY_ALPHA = [25, 76, 140, 204, 255].map(v => v / 255);
export const LOGO = {
  cells: LOGO_LEVELS.map((level, i) => ({ x: (i % 4) * 232 / 882, y: (i >> 2) * 232 / 882, size: 186 / 882, level, rgb: LOGO_RGB[level] })),
  radius: 24 / 882,
};

// ---------- menu bar ----------
export function drawMenuBar(ctx, w, s = {}) {
  const H = 28, base = 18.6, on = clamp(s.trayActive ?? 0);
  ctx.save();
  ctx.fillStyle = 'rgba(22,25,31,0.82)';
  ctx.fillRect(0, 0, w, H);
  ctx.fillStyle = 'rgba(255,255,255,0.07)';
  ctx.fillRect(0, H - 0.5, w, 0.5);
  ctx.textBaseline = 'alphabetic';
  ctx.textRendering = 'geometricPrecision';
  ctx.fontKerning = 'normal';
  const label = (str, x, weight) => {
    ctx.font = `${weight} 13px Inter, sans-serif`;
    ctx.fillStyle = 'rgba(255,255,255,0.92)';
    ctx.fillText(str, x, base);
    return ctx.measureText(str).width;
  };
  const keepOut = w / 2 - 36;                         // menus stop short of the tray icon
  ctx.textAlign = 'left';
  let x = 20;
  for (const [i, m] of ['Terminal', 'File', 'Edit', 'View', 'Window', 'Help'].entries()) {
    ctx.font = `${i ? 500 : 700} 13px Inter, sans-serif`;
    if (x + ctx.measureText(m).width > keepOut) break;
    x += label(m, x, i ? 500 : 700) + 21;
  }

  ctx.textAlign = 'right';
  x = w - 16;
  x -= label('Tue 22 Dec  9:41', x, 500) + 16;
  battery(ctx, x - 25, 14);
  wifi(ctx, x - 25 - 16 - 8, 18.6);

  // tray icon: 18 pt image, monochrome template
  const cx = w / 2, cy = H / 2;
  if (on) {
    const pw = 34 * (0.7 + 0.3 * on), ph = 22 * (0.7 + 0.3 * on);
    box(ctx, cx - pw / 2, cy - ph / 2, cx + pw / 2, cy + ph / 2, 5.5, `rgba(255,255,255,${0.22 * on})`);
  }
  const k = 18 * 882 / 1024;
  for (const c of LOGO.cells) {
    const x0 = cx - k / 2 + c.x * k, y0 = cy - k / 2 + c.y * k, z = c.size * k;
    box(ctx, x0, y0, x0 + z, y0 + z, LOGO.radius * k, `rgba(255,255,255,${TRAY_ALPHA[c.level]})`);
  }
  ctx.restore();
}
function battery(ctx, x, cy) {                        // 25 x 11.5
  ctx.strokeStyle = 'rgba(255,255,255,0.45)';
  ctx.lineWidth = 1;
  ctx.beginPath(); ctx.roundRect(x + 0.5, cy - 5.25, 21.5, 10.5, 3.3); ctx.stroke();
  ctx.fillStyle = 'rgba(255,255,255,0.45)';
  ctx.beginPath(); ctx.arc(x + 23.1, cy, 1.9, -1.1, 1.1); ctx.fill();
  box(ctx, x + 2, cy - 3.75, x + 17, cy + 3.75, 2, 'rgba(255,255,255,0.92)');
}
function wifi(ctx, cx, y) {                           // y = bottom point of the fan
  const a = Math.PI / 4, up = -Math.PI / 2;
  ctx.fillStyle = ctx.strokeStyle = 'rgba(255,255,255,0.92)';
  ctx.beginPath(); ctx.moveTo(cx, y); ctx.arc(cx, y, 3.6, up - a, up + a); ctx.fill();
  ctx.lineWidth = 2;
  for (const r of [6.2, 10]) { ctx.beginPath(); ctx.arc(cx, y, r, up - a, up + a); ctx.stroke(); }
}

// ---------- pointer ----------
export function drawPointer(ctx, s = {}) {
  const k = 1 - 0.12 * clamp(s.press ?? 0);           // shrinks towards the tip on press
  const m = ctx.getTransform(), px = Math.hypot(m.a, m.b) * k;
  const path = () => {
    ctx.beginPath();
    for (const [x, y] of [[0, 0], [0, 14.2], [3.25, 11.1], [5.5, 16.2], [7.7, 15.25], [5.5, 10.25], [9.9, 9.9]]) ctx.lineTo(x, y);
    ctx.closePath();
  };
  ctx.save();
  ctx.scale(k, k);
  ctx.translate(0.6, 1.1);                            // puts the white outline's tip at 0,0
  ctx.lineJoin = 'round';
  ctx.lineWidth = 2;
  ctx.strokeStyle = '#fff';
  ctx.shadowColor = 'rgba(0,0,0,0.4)';
  ctx.shadowBlur = 2.5 * px;                          // shadows ignore the transform
  ctx.shadowOffsetY = 1 * px;
  path(); ctx.stroke();
  ctx.shadowColor = 'transparent';
  ctx.fillStyle = '#000';
  ctx.fill();
  ctx.restore();
}
