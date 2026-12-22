// 2D type layer: a pure function of t. The module-level maps below only memoise
// measurements and glyph rasters, so frames may render in any order.
//
// Idea: all type is made of the product's own cells. A word's letterforms are sampled on
// a grid 7 rows to the cap height (the heatmap's 7 weekdays); cells light up in the ramp,
// then each tile gives way to the true letterform. Dots (full stops, the i) stay cells.
import { ACCENTS, accentAt, hex, levelColor, rng } from './data.js';

const SANS = '"Inter Display", Inter, sans-serif', MONO = '"JetBrains Mono", monospace';
const INK = [230, 237, 243], DIM = [139, 148, 158];
const CAP = 0.727, MONO_CAP = 0.73, MONO_ADV = 0.6;   // font metrics, in em

const clamp = (v, a = 0, b = 1) => v < a ? a : v > b ? b : v;
const lerp = (a, b, k) => a + (b - a) * k;
const ramp = (t, a, b) => clamp((t - a) / (b - a));
const smooth = k => k * k * (3 - 2 * k);
const outCubic = k => 1 - (1 - k) ** 3;
const outExpo = k => k >= 1 ? 1 : 1 - 2 ** (-10 * k);
const mix = (a, b, k) => a.map((v, i) => lerp(v, b[i], k));
const css = (c, a = 1) => `rgba(${c[0] | 0},${c[1] | 0},${c[2] | 0},${a})`;

function memo(fn) {
  const m = new Map();
  return (...a) => { const k = a.join('|'); if (!m.has(k)) m.set(k, fn(...a)); return m.get(k); };
}
let scratch;                                     // measuring context, never drawn from
const measure = () => scratch ??= new OffscreenCanvas(8, 8).getContext('2d', { willReadFrequently: true });

function cell(ctx, cx, cy, s, r = 0.22) {        // adds a rounded cell to the current path
  if (s > 0.2) ctx.roundRect(cx - s / 2, cy - s / 2, s, s, s * r);
}

// ---------------------------------------------------------------- words as glyphs + cells

// Glyph x positions come from prefix widths, so kerning survives the tracking.
const layoutLine = memo((text, font, size, track) => {
  const c = measure();
  c.font = `${font.weight} ${size}px ${font.family}`;
  c.fontKerning = 'normal';
  const glyphs = [];
  for (let i = 0; i < text.length; i++) {
    const x = c.measureText(text.slice(0, i + 1)).width - c.measureText(text[i]).width + i * track * size;
    glyphs.push({ ch: text[i], x, w: c.measureText(text[i]).width });
  }
  return { glyphs, width: c.measureText(text).width + (text.length - 1) * track * size, css: c.font };
});

// Splits glyphs[from,to) off a line and samples it on the 7-row grid.
// dots: draw '.' and the dot of 'i' as cells instead of glyphs.
const makeWord = memo((text, weight, family, size, track, from, to, dots) => {
  const line = layoutLine(text, FONTS[family](weight), size, track);
  const pitch = size * (family === 'mono' ? MONO_CAP : CAP) / 7;
  const glyphs = [], dot = [];
  for (const g of line.glyphs.slice(from, to)) {
    const c = measure();
    c.font = line.css;
    if (dots && (g.ch === '.' || g.ch === 'i')) {
      const m = c.measureText(g.ch), cx = g.x + (m.actualBoundingBoxRight - m.actualBoundingBoxLeft) / 2;
      const s = c.measureText('.');
      const side = (s.actualBoundingBoxRight + s.actualBoundingBoxLeft) * (g.ch === '.' ? 0.98 : 0.9);
      dot.push({ x: cx + (g.ch === '.' ? size * 0.022 : 0), y: g.ch === '.' ? -side / 2 : -m.actualBoundingBoxAscent + side / 2, side });
      if (g.ch === 'i') glyphs.push({ ...g, ch: 'ı' });
    } else if (g.ch !== ' ') glyphs.push(g);
  }
  const last = line.glyphs[to - 1];
  const x0 = line.glyphs[from].x, x1 = last.x + last.w;
  const cols = Math.ceil((x1 - x0) / pitch) + 1, top = -9, rows = 12;   // baseline sits under row 0
  const K = 6, cv = new OffscreenCanvas(cols * K, rows * K);
  const c = cv.getContext('2d', { willReadFrequently: true });
  c.setTransform(K / pitch, 0, 0, K / pitch, -x0 * K / pitch, -top * K);
  c.font = line.css;
  for (const g of glyphs) c.fillText(g.ch, g.x, 0);
  const px = c.getImageData(0, 0, cols * K, rows * K).data;
  const r = rng(size * 31 + from * 977 + text.length * 131), tiles = [];
  for (let q = 0; q < cols; q++) for (let w = 0; w < rows; w++) {
    let sum = 0;
    for (let y = 0; y < K; y++) for (let x = 0; x < K; x++) sum += px[((w * K + y) * cols * K + q * K + x) * 4 + 3];
    const cover = sum / (K * K * 255), jit = r(), lv = r();
    if (cover > 0.004) tiles.push({ x: x0 + q * pitch, y: (top + w) * pitch, cover, jit, level: 1 + Math.floor(lv * 4) });
  }
  return { glyphs, dot, tiles, pitch, x0, x1, css: line.css };
});
const FONTS = {
  sans: weight => ({ weight, family: SANS, toString: () => 'sans' + weight }),
  mono: weight => ({ weight, family: MONO, toString: () => 'mono' + weight }),
};

// Draws a word at baseline (ox, oy). time: seconds since it began to enter; left: seconds
// until it must be gone. o = {accent, color, colorOf(glyph), sweep, life, exit, from}
//   sweep: how long the front takes to cross the word, life: a tile's own transition,
//   from: 0 sweeps from the left edge, 0.5 out of the middle
function drawWord(ctx, word, ox, oy, time, left, o) {
  if (time < 0 || left <= 0) return;
  const { sweep = 0.1, life = 0.1, exit = 0.12, from = 0, color = INK, accent = ACCENTS.green } = o;
  const span = word.x1 - word.x0 || 1, reach = Math.max(from, 1 - from);
  const at = x => Math.abs((x - word.x0) / span - from) / reach;
  const jitter = life * 0.35, entering = time < sweep + life + jitter, leaving = left < exit;
  // phase of a tile: 0 nothing, 0..0.5 cell, 0.5..1 letterform takes over, 1 settled
  const phase = (x, jit) => {
    let q = entering ? (time - at(x) * sweep - jit * jitter) / life : 1;
    if (leaving) q = Math.min(q, (left - (1 - clamp((x - word.x0) / span)) * exit * 0.45 - (1 - jit) * exit * 0.1) / (exit * 0.45));
    return clamp(q);
  };
  ctx.save();
  ctx.translate(ox, oy);
  const p = word.pitch, partial = entering || leaving;
  let batches;
  if (partial) {
    batches = new Map();
    ctx.save();
    ctx.beginPath();
    for (const s of word.tiles) {
      const q = phase(s.x + p / 2, s.jit);
      if (q <= 0) continue;
      if (q >= 0.5) {                             // the tile opens onto the real glyph
        const g = p * lerp(0.88, 1.04, ramp(q, 0.5, 0.66)) / 2;
        ctx.rect(s.x + p / 2 - g, s.y + p / 2 - g, g * 2, g * 2);
      }
      if (q < 0.85 && s.cover > 0.34) {
        // level climbs the ramp to 4, then whitens into the letter
        const lv = Math.min(4, s.level + Math.floor(q * 6)), white = Math.round(ramp(q, 0.34, 0.6) * 4);
        const size = p * 0.88 * outCubic(ramp(q, 0, 0.3)) * (1 - ramp(q, 0.6, 0.85));
        const key = lv * 8 + white;
        if (!batches.has(key)) batches.set(key, []);
        batches.get(key).push(s.x + p / 2, s.y + p / 2, size);
      }
    }
    ctx.clip();
  }
  ctx.font = word.css;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'alphabetic';
  for (const g of word.glyphs) {
    ctx.fillStyle = css(o.colorOf ? o.colorOf(g.x + g.w / 2) : color);
    ctx.fillText(g.ch, g.x, 0);
  }
  if (partial) {
    ctx.restore();
    for (const [key, list] of batches) {
      ctx.fillStyle = css(mix(levelColor(key >> 3, accent), color, (key & 7) / 4));
      ctx.beginPath();
      for (let i = 0; i < list.length; i += 3) cell(ctx, list[i], list[i + 1], list[i + 2]);
      ctx.fill();
    }
  }
  ctx.fillStyle = accent;
  for (const d of word.dot) {
    const q = outCubic(phase(d.x, 0.5));
    ctx.beginPath();
    cell(ctx, d.x, d.y, d.side * q * (o.dotScale ?? 1));
    ctx.fill();
  }
  ctx.restore();
}

// ---------------------------------------------------------------- S1 terminal, 0-2 s

const PROMPT = '$ ', CMD = 'git commit -m "ship it"', LINE = PROMPT + CMD;
const TYPE0 = 0.10, STEP = 0.0575, ENTER = 1.5;
const QUOTE = LINE.indexOf('"');
const GREEN = hex(ACCENTS.green);
const typedAt = i => i < PROMPT.length ? -1 : TYPE0 + (i - PROMPT.length) * STEP;
const charColor = i => i < PROMPT.length ? DIM : i >= QUOTE ? GREEN : INK;

// How many command characters the line has made room for. It arrives at i+1 exactly when
// character i appears, so the slide opens the slot first and no letter meets the cursor.
function roomFor(t) {
  const n = CMD.length, k = clamp((t - TYPE0) / STEP + 1, 0, n), i = Math.min(Math.floor(k), n - 1), f = k - i;
  if (i === 0) return f * f * (2 - f);                  // ease into the glide
  if (i === n - 1) return i + f + f * f - f * f * f;    // and out of it
  return i + f;
}

export function terminalLayout(ctx, t, W, H) {
  const advance = W * (W > H ? 0.019 : 0.049), size = advance / MONO_ADV;
  const cursorSize = size * MONO_CAP, cursorX = W / 2, cursorY = H / 2;
  const end = cursorX - cursorSize / 2 - advance * 0.2;  // right edge of the last typed cell
  return {
    x: end - (PROMPT.length + roomFor(t)) * advance, y: cursorY + cursorSize / 2,
    size, advance, cursorX, cursorY, cursorSize,
  };
}

const SHARDS = memo(() => {                       // every cell of the finished line, in advances
  const out = [], r = rng(150);
  for (let i = 0; i < LINE.length; i++) {
    if (LINE[i] === ' ') continue;
    const w = makeWord(LINE[i], 700, 'mono', 100, 0, 0, 1, false);
    for (const s of w.tiles) if (s.cover > 0.36) out.push({
      i, x: i + (s.x + w.pitch / 2) / 60, y: (s.y + w.pitch / 2) / 60, p: w.pitch / 60,
      a: r(), b: r(), c: r(), d: r(),
    });
  }
  return out;
});

function drawTerminal(ctx, t, W, H) {
  const L = terminalLayout(ctx, t, W, H), A = L.advance;
  const edge = x => smooth(ramp(x, -A * 0.4, A * 0.85));   // the line slips off the left edge softly
  if (t < ENTER + 0.05) {
    ctx.save();
    ctx.font = `700 ${L.size}px ${MONO}`;
    ctx.textAlign = 'center';
    const gone = ramp(t, ENTER, ENTER + 0.05);
    for (let i = 0; i < LINE.length; i++) {
      const age = t - typedAt(i), cx = L.x + (i + 0.5) * A;
      if (age < -1e-6 || LINE[i] === ' ' || cx < -A) continue;
      const pop = 1 - outCubic(clamp(age / 0.1));
      const cy = L.cursorY, k = 1 + pop * 0.16;
      ctx.setTransform(BASE.a * k, 0, 0, BASE.d * k, BASE.e + BASE.a * cx, BASE.f + BASE.d * cy);
      ctx.fillStyle = css(mix(charColor(i), [255, 255, 255], pop * 0.7), edge(cx) * (1 - gone));
      ctx.fillText(LINE[i], 0, L.y - cy);
    }
    ctx.restore();
  }
  if (t < ENTER || t >= 1.8) return;
  const far = L.cursorX, colors = [DIM, INK, GREEN];
  const place = (s, time) => {                    // position of a shard at a time
    const x0 = L.x + s.x * A, y0 = L.y + s.y * A, dx = L.cursorX - x0, dy = L.cursorY - y0;
    const dist = Math.hypot(dx, dy) || 1;
    const delay = 0.02 + 0.085 * Math.min(1, dist / far) + 0.035 * s.a;
    const q = ramp(time, ENTER + delay, ENTER + delay + 0.155), e = q ** 2.4;
    // a small recoil from the keypress, then a curved fall into the cursor
    const kick = smooth(ramp(time, ENTER, ENTER + 0.09)) * (1 - e) * A;
    const bow = Math.sin(Math.PI * e) * (s.b - 0.5) * Math.min(dist * 0.42, A * 4);
    return { x: x0 + dx * e - dy / dist * bow + (s.c - 0.5) * kick * 0.5,
      y: y0 + dy * e + dx / dist * bow + (s.d - 0.5) * kick * 1.5, e };
  };
  const show = ramp(t, ENTER - 0.01, ENTER + 0.03);
  for (let ghost = 3; ghost >= 0; ghost--) {      // trailing exposures give the streak
    const time = t - ghost * 0.0055;
    if (time < ENTER) continue;
    for (const s of SHARDS()) {
      const p = place(s, time);
      if (p.e >= 1 || p.x < -A) continue;
      const near = Math.hypot(p.x - L.cursorX, p.y - L.cursorY) / L.cursorSize;
      const side = s.p * A * (0.9 + 0.55 * Math.sin(Math.PI * Math.sqrt(p.e)) * s.a) * ramp(near, 0.25, 0.8);
      const tone = colors[s.i < PROMPT.length ? 0 : s.i >= QUOTE ? 2 : 1];
      ctx.fillStyle = css(mix(tone, GREEN, ramp(t, ENTER, ENTER + 0.13)),
        show * edge(Math.max(p.x, L.x + s.x * A)) * [1, 0.5, 0.32, 0.18][ghost]);
      ctx.beginPath();
      cell(ctx, p.x, p.y, side);
      ctx.fill();
    }
  }
}

// ---------------------------------------------------------------- captions, 3-10 s

const TRACK = -0.022;
// turn: in landscape the words from this index on go to a second line, clear of the app window
const CAPTIONS = [
  { text: 'Every commit.', in: 3, out: 4 },
  { text: 'Every repo.', in: 4, out: 6 },
  { text: 'One click away.', in: 6.1, out: 7.85, turn: 10 },
  { text: 'Your colors.', in: 8, out: 10 },
];
const REPOS = ['api', 'web', 'dotfiles', 'side-project', 'notes', 'cli', 'infra', 'blog'];

const captionSize = memo((W, H) => {
  if (W > H) return Math.round(H * 0.118);
  const probe = layoutLine('One click away.', FONTS.sans(800), 100, TRACK);
  return Math.round(W * 0.87 / probe.width * 100);
});

// Very soft falloff, wide enough that it never reads as a shape.
function falloff(ctx, cx, cy, rx, ry, a) {
  if (a <= 0) return;
  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(rx, ry);
  const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
  for (let i = 0; i <= 10; i++) {
    const k = i / 10;
    g.addColorStop(k, `rgba(4,7,11,${(a * (1 - smooth(k)) ** 1.15).toFixed(4)})`);
  }
  ctx.fillStyle = g;
  ctx.fillRect(-1, -1, 2, 2);
  ctx.restore();
}

function drawCaptions(ctx, t, W, H) {
  const cap = CAPTIONS.find(c => t >= c.in && t < c.out);
  if (!cap) return;
  const wide = W > H, size = captionSize(W, H), font = FONTS.sans(800);
  const width = c => layoutLine(c.text, font, size, TRACK).width;
  const left = c => wide ? W * 0.06 - size * 0.05 : (W - width(c)) / 2;
  const base = H * (wide ? 0.865 : 0.745), accent = accentAt(t);
  let x = left(cap);
  const [commit, repo] = CAPTIONS;
  if (cap === commit) x = lerp(x, left(repo), smooth(ramp(t, 3.86, 4)));   // only moves in portrait

  // "Every" holds across the cut at 4.00, so the falloff holds with it
  const a0 = cap === repo ? commit.in : cap.in, a1 = cap === commit ? repo.out : cap.out;
  const veil = smooth(ramp(t, a0 - 0.03, a0 + 0.12)) * smooth(ramp(t, a1, a1 - 0.14));
  const turn = wide && cap.turn, lead = size * 0.98;
  const block = turn ? layoutLine(cap.text.slice(0, turn - 1), font, size, TRACK).width : width(cap);
  if (wide) falloff(ctx, x + block * 0.46, base - size * 0.15 - (turn ? lead / 2 : 0),
    block * 1.3, size * (turn ? 3.7 : 3.2), 0.92 * veil);
  else falloff(ctx, W / 2, base - size * 0.15, W * 1.05, size * 3.3, 0.92 * veil);

  // accent hits: colour runs through the letters, the line gives one small pulse
  const beat = cap.in === 8 ? (t - 8) % 0.5 : 9, first = t < 8.5;
  const pulse = beat < 0.5 && !first ? (1 - outCubic(clamp(beat / 0.26))) : 0;
  const total = width(cap);
  const colorOf = beat > 0.5 || first ? null : gx => {
    const k = beat - gx / total * 0.1;
    return k < 0 ? INK : mix(INK, mix(hex(accent), INK, 0.22), 1 - smooth(clamp(k / 0.24)));
  };
  ctx.save();
  if (pulse) {
    const px = wide ? x : W / 2, k = 1 + 0.022 * pulse;
    ctx.translate(px, base); ctx.scale(k, k); ctx.translate(-px, -base);
  }
  for (let i = 0; i < cap.text.length;) {
    let j = cap.text.indexOf(' ', i);
    if (j < 0) j = cap.text.length;
    const word = makeWord(cap.text, 800, 'sans', size, TRACK, i, j, true);
    const held = i === 0 && (cap === commit || cap === repo);
    const enter = held ? commit.in : cap.in + (cap === repo ? 0 : word.x0 / total * 0.07);
    const below = turn && i >= turn;
    drawWord(ctx, word, below ? x - word.x0 : x, turn && !below ? base - lead : base, t - enter + 0.012, (held ? repo.out : cap.out) - t,
      { accent, colorOf, sweep: 0.055, life: 0.1, exit: 0.13, dotScale: 1 + pulse * 0.35 });
    i = j + 1;
  }
  ctx.restore();
  if (cap === repo) drawRepos(ctx, t, x, base, size, W);
  if (cap.in === 8) drawSwatches(ctx, t, x, base, size, W, accent);
}

function drawRepos(ctx, t, x, base, size, W) {
  const n = Math.min(7, Math.floor((t - 4) / 0.25 + 1e-6)), age = t - 4 - n * 0.25;
  const fs = Math.round(size * 0.335), y = base + size * 0.56, line = '~/code/' + REPOS[n];
  const prefix = 7;
  const x0 = W > 1.2 * size * 9 ? x + size * 0.05 : (W - line.length * fs * MONO_ADV) / 2;
  drawWord(ctx, makeWord(line, 500, 'mono', fs, 0, 0, prefix, false), x0, y, t - 4.04, 6 - t,
    { color: [160, 169, 179], sweep: 0.06, life: 0.08, exit: 0.12 });
  const hit = 1 - smooth(clamp((age - 0.05) / 0.17));
  drawWord(ctx, makeWord(line, 700, 'mono', fs, 0, prefix, line.length, false), x0, y,
    age + 0.02 - (n ? 0 : 0.04), 6 - t,
    { color: mix(INK, GREEN, hit * 0.9), sweep: 0.03, life: 0.05, exit: 0.12 });
}

function drawSwatches(ctx, t, x, base, size, W, accent) {
  const list = Object.values(ACCENTS), wide = W > 1.2 * size * 9;
  const s = size * 0.33, step = s * 1.45, y = base + size * 0.53;
  const x0 = (wide ? x + size * 0.05 : W / 2 - (step * 4 + s) / 2) + s / 2;
  const beat = (t - 8) % 0.5;
  list.forEach((c, i) => {
    const on = c === accent, was = t >= 8.5 && i === list.indexOf(accent) - 1;
    const inn = outCubic(ramp(t, 8.03 + i * 0.022, 8.15 + i * 0.022));
    const out = 1 - ramp(t, 9.88 + i * 0.01, 9.96 + i * 0.01) ** 2;
    const lit = on ? outCubic(ramp(beat, -0.02, 0.07)) : was ? 1 - outCubic(ramp(beat, 0, 0.12)) : 0;
    const k = inn * out, side = s * k * lerp(0.8, 1.08, lit);
    ctx.fillStyle = css(mix(mix([22, 27, 34], hex(c), 0.42), hex(c), lit));
    ctx.beginPath();
    cell(ctx, x0 + i * step, y, side);
    ctx.fill();
    if (on) {                                     // a ring leaves the cell on the hit
      const r = outExpo(clamp(beat / 0.4)), fade = (1 - ramp(beat, 0.05, 0.4)) * k;
      if (fade > 0.01) {
        const d = s * lerp(1.1, 1.75, r);
        ctx.strokeStyle = css(hex(c), 0.8 * fade);
        ctx.lineWidth = s * 0.09;
        ctx.beginPath();
        cell(ctx, x0 + i * step, y, d, 0.26);
        ctx.stroke();
      }
    }
  });
}

// ---------------------------------------------------------------- S7 end card, 12-14 s

function endLines(W, H) {
  const u = v => Math.round(v);
  if (W > H) return [
    ['GitMap', 'sans', 800, u(H * 0.178), -0.03, 0.697],
    ['Your year in commits. In your menu bar.', 'sans', 600, u(H * 0.052), -0.012, 0.797],
    ['Free and open source for macOS', 'sans', 500, u(H * 0.037), -0.002, 0.878],
    ['github.com/dennismysh/gitmap', 'mono', 700, u(H * 0.045), -0.01, 0.937],
  ];
  return [
    ['GitMap', 'sans', 800, u(W * 0.27), -0.03, 0.548],
    ['Your year in commits.', 'sans', 600, u(W * 0.073), -0.016, 0.618],
    ['In your menu bar.', 'sans', 600, u(W * 0.073), -0.016, 0.662],
    ['Free and open source for macOS', 'sans', 500, u(W * 0.045), -0.004, 0.719],
    ['github.com/dennismysh/gitmap', 'mono', 700, u(W * 0.045), -0.01, 0.754],
  ];
}

function drawEnd(ctx, t, W, H) {
  const lines = endLines(W, H), dt = t - 12;
  lines.forEach(([text, family, weight, size, track, fy], i) => {
    const { width } = layoutLine(text, FONTS[family](weight), size, track);
    const word = makeWord(text, weight, family, size, track, 0, text.length, i === 0);
    const x = (W - width) / 2, y = Math.round(H * fy), url = family === 'mono', cta = !url && weight === 500;
    if (i === 0) {
      // on the hit the whole word is already there in cells; it locks to letters as it lands
      const k = 1 + 0.07 * (1 - outExpo(clamp(dt / 0.4)));
      const cy = y - size * CAP / 2;
      ctx.save();
      ctx.translate(W / 2, cy); ctx.scale(k, k); ctx.translate(-W / 2, -cy);
      drawWord(ctx, word, x, y, dt + 0.24, 9, { sweep: 0.08, life: 0.21, from: 0.5 });
      ctx.restore();
    } else {
      const start = cta || url ? 0.375 : i === 1 ? 0.25 : 0.32;
      drawWord(ctx, word, x, y, dt - start + 0.015, 9, {
        color: cta ? [168, 177, 187] : INK, sweep: 0.13, life: 0.12 });
    }
  });
}

// ----------------------------------------------------------------

let BASE;                                         // the caller's transform, for drawTerminal
export function drawOverlay(ctx, t, W, H) {
  t += 1e-7;                                      // 180/60 style times must land inside their window
  ctx.save();
  BASE = ctx.getTransform();
  ctx.globalAlpha = 1;
  ctx.fontKerning = 'normal';
  ctx.textBaseline = 'alphabetic';
  if (t < 2) drawTerminal(ctx, t, W, H);
  else if (t >= 3 && t < 10) drawCaptions(ctx, t, W, H);
  else if (t >= 12 && t < 14.01) drawEnd(ctx, t, W, H);
  ctx.restore();
}
