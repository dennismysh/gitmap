// node tools/render.mjs [--size 1920x1080] [--sub 8] [--jobs 4] [--dir frames] [--times 1,2.5] [--from 0 --to 14]
import http from 'node:http'; import fs from 'node:fs'; import path from 'node:path'; import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');
const arg = (n, d) => { const i = process.argv.indexOf('--' + n); return i < 0 ? d : process.argv[i + 1]; };
const root = path.resolve(import.meta.dirname, '..'), [W, H] = arg('size', '1920x1080').split('x').map(Number);
const dir = path.resolve(arg('dir', 'frames')), jobs = +arg('jobs', 4), sub = +arg('sub', 8), FPS = 60;
fs.mkdirSync(dir, { recursive: true });
const types = { '.js': 'text/javascript', '.html': 'text/html', '.ttf': 'font/ttf', '.png': 'image/png' };
const srv = http.createServer((q, s) => {
  const u = decodeURIComponent(q.url.split('?')[0]);
  if (q.method === 'POST') { const f = path.join(dir, path.basename(u)), w = fs.createWriteStream(f + '.part'); q.pipe(w).on('finish', () => { fs.renameSync(f + '.part', f); s.end('ok'); }); return; }
  const f = path.join(root, u === '/' ? 'index.html' : u);
  if (!f.startsWith(root) || !fs.existsSync(f)) { s.writeHead(404).end(); return; }
  s.writeHead(200, { 'content-type': types[path.extname(f)] || 'application/octet-stream' }); fs.createReadStream(f).pipe(s);
}).listen(0, '127.0.0.1');
await new Promise(r => srv.on('listening', r));
const times = arg('times'), first = Math.round(+arg('from', 0) * FPS), last = Math.round(+arg('to', 14) * FPS);
const list = times ? times.split(',').map(t => ({ t: +t, name: `t${(+t).toFixed(3)}.jpg` }))
  : Array.from({ length: last - first }, (_, i) => ({ t: (first + i) / FPS, name: `f${String(first + i).padStart(4, '0')}.jpg` })).filter(f => !fs.existsSync(path.join(dir, f.name)));
let n = 0; const t0 = Date.now(), total = list.length;
await Promise.all(Array.from({ length: Math.min(jobs, total) }, async () => {
  const b = await chromium.launch({ args: ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'] }), p = await b.newPage();
  p.on('pageerror', e => { console.error('PAGE', e.stack || e.message); process.exit(1); }); p.on('console', m => { if (/error|warning/.test(m.type()) && !m.text().includes('ReadPixels')) console.error(m.text().slice(0, 1500)); });
  await p.goto(`http://127.0.0.1:${srv.address().port}/?w=${W}&h=${H}`); await p.waitForFunction('window.ready', null, { timeout: 120000 });
  for (let f; (f = list.shift());) { await p.evaluate(([t, s, m]) => shoot(t, s, m), [f.t, sub, f.name]); if (++n % 60 === 0 || n === total) console.log(`${n}/${total} ${((Date.now() - t0) / 1000 / n).toFixed(2)} s/frame`); }
  await b.close();
})); srv.close();
