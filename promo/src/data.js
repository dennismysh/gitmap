// Shared, deterministic sample data: one year of commits on the app's own grid.
export const COLS = 53, ROWS = 7;             // weeks x Mon..Sun, as grid_dates(2026)
export const GRID_START = Date.UTC(2025, 11, 29); // Monday of the week holding 1 Jan 2026
export const TODAY = { col: 51, row: 1 };     // Tue 22 Dec 2026
export const DUR = 14, FPS = 60;
export const LEVEL0 = [22, 27, 34];
export const ACCENTS = { green: '#39d353', blue: '#58a6ff', purple: '#7c3aed', orange: '#f97316', pink: '#ec4899' };

export function rng(seed) {                   // mulberry32
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let x = Math.imul(a ^ (a >>> 15), 1 | a);
    x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x;
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
  };
}
export const hex = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));

const r = rng(2026);
export const days = [];                       // index = col * 7 + row
for (let c = 0; c < COLS; c++) for (let w = 0; w < ROWS; w++) {
  const i = c * 7 + w, ms = GRID_START + i * 864e5;
  const season = 0.55 + 0.45 * Math.sin(c * 0.33 + 0.6) * Math.sin(c * 0.11 + 1);
  const a = r(), b = r(), d = r();
  const inYear = new Date(ms).getUTCFullYear() === 2026;
  const future = i > TODAY.col * 7 + TODAY.row;
  const recent = i > TODAY.col * 7 + TODAY.row - 23;  // current streak
  let n = a < (w > 4 ? 0.38 : 0.86) * (0.55 + season * 0.55) || recent ? Math.ceil((b * b * 13 + 1) * (0.45 + season)) : 0;
  if (!inYear || future) n = 0;
  days.push({ i, col: c, row: w, ms, commits: n, add: Math.round(n * (18 + d * 70)), del: Math.round(n * (6 + d * 28)) });
}
const max = Math.max(...days.map(d => d.commits));
for (const d of days) d.level = d.commits ? Math.min(4, Math.ceil(d.commits / max * 4)) : 0;

export const stats = (() => {
  let commits = 0, add = 0, del = 0, active = 0, longest = 0, run = 0, streak = 0;
  for (const d of days) {
    commits += d.commits; add += d.add; del += d.del;
    if (d.commits) { active++; run++; longest = Math.max(longest, run); } else run = 0;
  }
  for (let i = TODAY.col * 7 + TODAY.row; i >= 0 && days[i].commits; i--) streak++;
  return { commits, add, del, active, streak, longest };
})();

// accent at time t, as in the cue sheet
export function accentAt(t) {
  const a = ACCENTS;
  return t < 8 || t >= 10 ? a.green : t < 8.5 ? a.blue : t < 9 ? a.purple : t < 9.5 ? a.orange : a.pink;
}
export function levelColor(level, accentHex) {  // [r,g,b] 0-255, as color_for_level
  return level === 0 ? LEVEL0 : hex(accentHex).map(v => Math.floor(v * level / 4));
}
