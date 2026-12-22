# GitMap promo film

A 14 s launch film in two 1080p60 cuts: `out/gitmap-promo-16x9.mp4` and
`out/gitmap-promo-9x16.mp4`. Everything is generated from code: picture (three.js),
type (Canvas2D), app window (Canvas2D copy of the egui layout) and score (numpy).
`SPEC.md` holds the concept and cue sheet. The commit data shown is sample data.

## Rebuild

Needs Node, Playwright with Chromium, ffmpeg, Python 3 with numpy, and the Inter and
JetBrains Mono fonts installed.

```bash
npm ci
python3 audio/make.py
node tools/render.mjs --size 1920x1080 --dir frames-wide
tools/encode.sh "$PWD/frames-wide" out/gitmap-promo-16x9.mp4
```

Use `--size 1080x1920` for the vertical cut. Rendering resumes where it stopped, so
clear the frames folder after changing the source.

| File | Role |
|---|---|
| `src/data.js` | Sample year of commits, accents, seeded random numbers |
| `src/world.js` | 3D scene: cells, floor, beams, window planes |
| `src/moves.js` | Camera takes, easing, window and pointer staging |
| `src/film.js` | Sub-frame motion blur, bloom, grade |
| `src/overlay.js` | Terminal text, captions, end card |
| `src/ui.js` | App window and menu bar |
| `audio/make.py` | Score and sound effects |
| `tools/sheet.sh` | Quick contact sheets |

The fonts in `src/fonts/` are the ones egui bundles; their licences are alongside.
