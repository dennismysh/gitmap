# GitMap promo: production spec

14.000 s, 120 BPM (beat 0.5 s = 30 frames, bar 2 s), 60 fps, 840 frames.
Masters: 1920x1080 and 1080x1920.

**Concept: one cell.** Everything in the film is a heatmap cell. A terminal's block
cursor becomes a day, the day becomes a year, the year becomes a city, the city
flattens into the app, and the app collapses into the logo. One continuous take.

## Cue sheet

| t | Scene | Picture | Words |
|---|---|---|---|
| 0.00-1.50 | S1 terminal | Black. Block cursor (one rounded green cell) types. | `$ git commit -m "ship it"` (overlay) |
| 1.50-2.00 | S1 enter | Enter hit at 1.50. Text dissolves; cursor cell charges up. | |
| 2.00 | **DROP** | Cell ignites, camera whips back, shockwave over a year of dark cells | |
| 2.00-3.00 | S2 | Lit cells spell SHIP IT across the 53x7 grid | |
| 3.00-4.00 | S2 | Letters scatter into a real year of commits | "Every commit." |
| 4.00-6.00 | S3 city | Cells extrude to towers, camera flies low; commits rain in as light beams, landing each half beat (4.00, 4.25 ... 5.75) | "Every repo." |
| 6.00-8.00 | S4 app | Towers SLAM flat at 6.00; popover and macOS menu bar form round them; pointer hovers a cell at 7.00 | "One click away." |
| 8.00-10.00 | S5 color | Accent hits: 8.00 blue, 8.50 purple, 9.00 orange, 9.50 pink, 10.00 green | "Your colors." |
| 10.00-12.00 | S6 vortex | UI drops away, cells burst into a vortex and pack into the 4x4 logo; last cell locks at 12.00 | |
| 12.00-14.00 | S7 end | Logo upper centre, wordmark and CTA below; soft fade in last 0.25 s | "GitMap" / "Your year in commits. In your menu bar." / "Free and open source for macOS" / github.com/dennismysh/gitmap |

Typing: 24 characters after the prompt "$ " = `git commit -m "ship it"` is 23 chars;
character i (0-based) appears at t = 0.10 + i * 0.0575. Enter at 1.50.

## Look

Ground #0d1117 falling to near black. Accent ramp per src/heatmap.rs: level 0 #161b22,
levels 1-4 = accent x 1/4, 1/2, 3/4, 1. Green #39d353, blue #58a6ff, purple #7c3aed,
orange #f97316, pink #ec4899. Text #e6edf3, dim #8b949e. Type: Inter Display
(captions, 700-800, tight tracking), JetBrains Mono (terminal, URL). Both are installed
system fonts. Colour comes only from the heatmap; everything else is neutral.

## Rules for every module

- Pure function of t. No Date.now, Math.random (use the seeded rng in src/data.js),
  timers, CSS animation or state carried between calls. Frames render out of order in
  parallel processes.
- Plain ES modules, no bundler, no new dependencies.
- Only touch the files you own. Scratch work goes in the scratchpad.
- Claims must be true of the app. No invented numbers presented as user counts, no
  testimonials. Sample heatmap data comes from src/data.js.

## Interfaces

    // src/overlay.js   2D type layer, transparent, over the 3D picture
    export function drawOverlay(ctx, t, W, H)     // W,H in px; handles W>H and H>W

    // src/ui.js        app chrome as textures lying in the 3D scene, in points
    export const POPOVER = {w:420, h:370}
    export function cellRect(col, row)            // popover points of a cell after scroll to today
    export function drawPopover(ctx, s)           // draws in points, ctx is pre-scaled
    //   s = {accent:'#39d353', progress:0..1 (stat counters roll up), hover:null|{col,row},
    //        hoverAmt:0..1, cells:false|true}   cells are left EMPTY unless cells:true (3D draws them)
    export function drawMenuBar(ctx, w, s)        // height 28 pt, width w pt, tray icon centred at x = w/2
    //   s = {accent, trayActive:0..1}
    export function drawPointer(ctx, s)           // macOS arrow, tip at 0,0, ~18pt tall; s={press:0..1}

    // audio/make.py -> audio/mix.wav   14.000 s exactly, 48 kHz stereo 24-bit

3D world (src/world.js), engine and final grade belong to the director.
