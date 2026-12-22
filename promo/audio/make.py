#!/usr/bin/env python3
"""GitMap launch film: score and sound design, synthesised from nothing.

    python3 make.py [--stems DIR]     ->  mix.wav  (14.000 s, 48 kHz, stereo, 24-bit)

numpy only, deterministic. Every cue in ../SPEC.md is a sample index here.

Key: E major, 120 BPM.
  2 E   3 C#m9  4 Amaj9  5 Badd4  6 Amaj9 (half time)  7 F#m11
  8 E/G#  8.5 A  9 B  9.5 C#m  10 Amaj9  11 Bsus  12 E      bass climbs F# G# A B C#
Motif (the sonic logo): E B F# G#. Hinted under the drop, stated at 12.00.
"""
import os
import sys
import wave
import numpy as np

SR = 48000
DUR = 14.0
N = int(SR * DUR)
PAD = SR * 4                       # room for tails past the end, cut at the finish
L = N + PAD
TAU = 2 * np.pi
HERE = os.path.dirname(os.path.abspath(__file__))
TARGET_LUFS, CEIL_DB = -14.0, -1.3

NOTE = {n: i for i, n in enumerate(['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'])}


def hz(name):
    return 440.0 * 2 ** ((NOTE[name[:-1]] + 12 * (int(name[-1]) + 1) - 69) / 12)


def db(x):
    return 10 ** (x / 20)


def rng(seed):
    return np.random.default_rng(seed)


def T(d):
    return np.arange(int(round(d * SR))) / SR


def norm(x):
    return x / (np.max(np.abs(x)) + 1e-12)


def ramp(t, a, b):
    """Smoothstep 0..1 as t goes a..b."""
    x = np.clip((t - a) / (b - a), 0, 1)
    return x * x * (3 - 2 * x)


def edges(x, a=0.0005, r=0.004):
    """Click-free ends. The attack starts on the first sample, so timing is exact."""
    n = x.shape[-1]
    na, nr = max(2, int(a * SR)), max(2, int(r * SR))
    e = np.ones(n)
    e[:na] = np.sin(np.linspace(0, np.pi / 2, na)) ** 2
    e[-nr:] *= np.cos(np.linspace(0, np.pi / 2, nr)) ** 2
    return x * e


def pan(x, p):
    """Equal-power pan; p is -1..1, scalar or an envelope."""
    a = (np.asarray(p) + 1) * np.pi / 4
    return np.stack([x * np.cos(a), x * np.sin(a)]) * np.sqrt(2) * 0.85


# ---------------------------------------------------------------- filters

def fftfilt(x, resp):
    """Zero-phase magnitude filter; resp maps Hz to gain."""
    n = x.shape[-1]
    m = 1 << int(np.ceil(np.log2(n + 9600)))
    return np.fft.irfft(np.fft.rfft(x, m) * resp(np.fft.rfftfreq(m, 1 / SR)), m)[..., :n]


def causal(x, resp):
    """Minimum-phase version of fftfilt: no pre-ring, for use on transients."""
    n = x.shape[-1]
    m = 1 << int(np.ceil(np.log2(n + 9600)))
    mag = np.maximum(resp(np.fft.rfftfreq(m, 1 / SR)), 1e-5)
    c = np.fft.irfft(np.log(mag), m)
    c[1:m // 2] *= 2
    c[m // 2 + 1:] = 0
    return np.fft.irfft(np.fft.rfft(x, m) * np.exp(np.fft.rfft(c)), m)[..., :n]


def lp(fc, o=2):
    return lambda f: 1 / np.sqrt(1 + (f / fc) ** (2 * o))


def hp(fc, o=2):
    return lambda f: 1 / np.sqrt(1 + (fc / np.maximum(f, 1e-3)) ** (2 * o))


def bp(lo, hi, o=2):
    a, b = hp(lo, o), lp(hi, o)
    return lambda f: a(f) * b(f)


def bell(fc, gain_db, octs):
    return lambda f: db(gain_db * np.exp(-(np.log2(np.maximum(f, 1) / fc) / octs) ** 2))


def noise_sweep(d, fc, octs, seed, tilt=0.0):
    """Noise through a moving log-gaussian band. fc, octs: arrays or scalars over d."""
    n = int(round(d * SR))
    W, H = 1024, 256
    x = rng(seed).standard_normal(n + 2 * W)
    fc = np.broadcast_to(np.asarray(fc, float), n)
    octs = np.broadcast_to(np.asarray(octs, float), n)
    w = np.hanning(W + 1)[:W]
    f = np.maximum(np.fft.rfftfreq(W, 1 / SR), 20)
    lf = np.log2(f)
    y = np.zeros(n + 2 * W)
    for s in range(0, n + W, H):
        i = min(max(s - W // 2, 0), n - 1)
        g = np.exp(-((lf - np.log2(fc[i])) / octs[i]) ** 2) * (f / 1000) ** tilt
        y[s:s + W] += np.fft.irfft(np.fft.rfft(x[s:s + W] * w) * g) * w
    return y[W:W + n]


# ---------------------------------------------------------------- oscillators

def saw(f, n, fc, phase=0.0, res=0.0, top=15000.0, odd=False):
    """Additive band-limited saw with the low-pass built into the partials.

    f and fc may be envelopes. No partial is ever above `top`, so no aliasing.
    """
    f = np.broadcast_to(np.asarray(f, float), n)
    fc = np.broadcast_to(np.asarray(fc, float), n)
    ph = TAU * np.cumsum(f) / SR - TAU * f[0] / SR + phase
    z = np.exp(1j * ph).astype(np.complex64)
    acc = z.copy()
    y = np.zeros(n, np.float32)
    fr = (f / fc).astype(np.float32)
    fmax = f.max()
    lim = min(top, 7 * fc.max())
    k = 1
    while k * fmax < lim:
        if not (odd and k % 2 == 0):
            r = k * fr
            a = 1 / (k * (1 + r ** 4) ** 0.5)
            if res:
                a = a * (1 + res * np.exp(-(np.log2(r) * 2.2) ** 2))
            y += a * acc.imag
        k += 1
        acc *= z
    return y.astype(float)


def supersaw(f, n, fc, seed, voices=7, cents=14, width=1.0, res=0.0):
    r = rng(seed)
    out = np.zeros((2, n))
    pos = np.linspace(-1, 1, voices)
    for i, p in enumerate(pos):
        det = 2 ** (cents * np.sign(p) * abs(p) ** 1.3 / 1200)
        # neighbouring detunes alternate sides, so both ears hear sharp and flat
        side = (1 if i % 2 else -1) * abs(p) ** 0.6 * width
        out += pan(saw(f * det, n, fc, r.uniform(0, TAU), res), side)
    return out / np.sqrt(voices)


def adsr(n, a, d, s, r):
    t = np.arange(n) / SR
    e = np.where(t < a, np.sin(np.clip(t / a, 0, 1) * np.pi / 2) ** 2,
                 s + (1 - s) * np.exp(-(t - a) / d))
    return e * (1 - ramp(t, n / SR - r, n / SR))


def modal(freqs, amps, decays, d, seed=None):
    t = T(d)
    ph = rng(seed).uniform(0, 0.6, len(freqs)) if seed is not None else np.zeros(len(freqs))
    y = np.zeros(len(t))
    for f, a, dc, p in zip(freqs, amps, decays, ph):
        if f < 16000:
            y += a * np.exp(-t / dc) * np.sin(TAU * f * t + p)
    return y


# ---------------------------------------------------------------- space

def reverb_ir(rt_low, rt_high, length, predelay, seed, lo=220, hi=9000):
    """Decorrelated stereo noise whose highs die faster than its lows, plus early taps."""
    n = int(length * SR)
    t = np.arange(n) / SR
    out = np.zeros((2, n))
    r = rng(seed)
    cs = np.geomspace(150, 12000, 9)
    for ch in range(2):
        x = r.standard_normal(n)
        for i, c in enumerate(cs):
            rt = rt_low + (rt_high - rt_low) * i / (len(cs) - 1)
            band = fftfilt(x, lambda f, c=c: np.exp(-(np.log2(np.maximum(f, 1) / c) / 0.45) ** 2))
            out[ch] += band * 10 ** (-3 * t / rt)
        out[ch] *= ramp(t, 0, 0.012)
        out[ch] /= np.sqrt(np.sum(out[ch] ** 2))
        for _ in range(9):
            out[ch, int(r.uniform(0.001, 0.045) * SR)] += r.choice([-1, 1]) * r.uniform(0.04, 0.13)
    out = fftfilt(out, bp(lo, hi))
    return np.concatenate([np.zeros((2, int(predelay * SR))), out], axis=1)


def convolve(x, ir):
    n = x.shape[1] + ir.shape[1]
    m = 1 << int(np.ceil(np.log2(n)))
    return np.fft.irfft(np.fft.rfft(x, m) * np.fft.rfft(ir, m), m)[:, :x.shape[1]]


def pingpong(x, time, fb, taps=6, tone=3800):
    out = np.zeros_like(x)
    cur = x.mean(0)
    d = int(time * SR)
    for i in range(1, taps + 1):
        cur = fftfilt(cur, bp(320, tone * 0.88 ** i))
        s = i * d
        side = 0.8 if i % 2 else -0.8
        out[:, s:] += pan(cur[:x.shape[1] - s], side) * fb ** i
    return out


def up(x, k=4):
    n = x.shape[-1]
    X = np.fft.rfft(x)
    Y = np.zeros(X.shape[:-1] + (n * k // 2 + 1,), complex)
    Y[..., :X.shape[-1]] = X
    return np.fft.irfft(Y, n * k) * k


def saturate(x, drive_db, bias=0.0):
    """tanh at 4x oversampling, level-matched for quiet material."""
    n = x.shape[-1]
    g = db(drive_db)
    y = (np.tanh(up(x) * g + bias) - np.tanh(bias)) / g / (1 - np.tanh(bias) ** 2)
    return np.fft.irfft(np.fft.rfft(y)[..., :n // 2 + 1] / 4, n)


# ---------------------------------------------------------------- buses

BUS = {k: np.zeros((2, L)) for k in
       ['keys', 'intro', 'drums', 'hats', 'impact', 'sub', 'bass', 'pad', 'stab',
        'pluck', 'lead', 'bell', 'whoosh', 'ui', 'boom', 'crash']}


def put(bus, x, t, gain_db=0.0, p=0.0):
    if x.ndim == 1:
        x = pan(x, p)
    s = int(round(t * SR))
    if s < 0:
        x, s = x[:, -s:], 0
    e = min(L, s + x.shape[1])
    BUS[bus][:, s:e] += x[:, :e - s] * db(gain_db)


# ---------------------------------------------------------------- instruments

def key_click(seed, size=1.0, d=0.12):
    """One mechanical switch: leaf click, bottom-out thock, then a faint return."""
    r = rng(seed)
    v = r.uniform(0.94, 1.07) / size
    t = T(d)
    leaf = causal(r.standard_normal(len(t)) * np.exp(-t / 0.0011), bp(1700 * v, 6200))
    felt = causal(r.standard_normal(len(t)) * np.exp(-t / 0.0045), bp(250 * v, 1500 * v))
    fs = np.array([172, 318, 611, 1040, 1730, 2480]) * v * r.uniform(0.97, 1.03, 6)
    body = modal(fs, [1.0, .75, .5, .34, .2, .1],
                 np.array([.020, .015, .010, .007, .004, .0025]) * size, d, seed)
    y = 0.42 * norm(leaf) + 0.35 * norm(felt) + 0.85 * norm(body)
    k = int(0.034 * SR)
    back = causal(r.standard_normal(len(t) - k) * np.exp(-t[:-k] / 0.0012), bp(2100 * v, 6500))
    y[k:] += 0.07 * norm(back)
    return edges(norm(y), 0.0002, 0.02)


def kick(f0=47.0, d=0.42, punch=1.0):
    t = T(d)
    f = f0 + 95 * np.exp(-t / 0.026) + 260 * punch * np.exp(-t / 0.0045)
    y = np.sin(TAU * np.cumsum(f) / SR) * np.exp(-t / 0.13) * (1 - ramp(t, d - .12, d))
    c = causal(rng(5).standard_normal(len(t)) * np.exp(-t / 0.0016), bp(900, 5200))
    return edges(norm(np.tanh(1.7 * y) + 0.16 * norm(c)), 0.0003, 0.02)


def clap(seed, d=0.32):
    t = T(d)
    r = rng(seed)
    out = []
    for ch in range(2):
        x = r.standard_normal(len(t))
        e = 0.55 * np.exp(-t / 0.085)
        for off in (0, 0.0095 + .0012 * ch, 0.0195 - .001 * ch):
            e = e + np.where(t >= off, np.exp(-(t - off) / 0.0042), 0)
        out.append(causal(x * e, bp(720, 6200)))
    body = modal([186, 331], [1, .5], [.05, .03], d)
    y = norm(np.array(out)) + 0.38 * norm(body)
    return edges(norm(y), 0.0004, 0.05)


def hat(seed, dec, d):
    t = T(d)
    r = rng(seed)
    y = causal(r.standard_normal(len(t)), bp(7200, 13500, 3)) * np.exp(-t / dec)
    m = sum(np.sin(TAU * f * t + r.uniform(0, 6)) for f in (6210, 7433, 8391, 9767, 11210))
    return edges(norm(norm(y) + 0.12 * m * np.exp(-t / dec) / 5), 0.0006, 0.01)


def crash(seed, dec, d):
    t = T(d)
    r = rng(seed)
    out = [causal(r.standard_normal(len(t)), bp(3800, 14000)) *
           (.65 * np.exp(-t / dec) + .35 * np.exp(-t / .03)) for _ in range(2)]
    return edges(norm(np.array(out)), 0.0006, d * .4)


def boom(f_hi, f_lo, glide, dec, d):
    t = T(d)
    f = f_lo + (f_hi - f_lo) * np.exp(-t / glide)
    ph = TAU * np.cumsum(f) / SR
    y = np.sin(ph) + 0.16 * np.sin(2 * ph) * np.exp(-t / (dec * .5))
    return edges(np.tanh(1.3 * y * np.exp(-t / dec)) * (1 - ramp(t, d * .7, d)), 0.0006, 0.05)


def impact(seed, size=1.0, d=1.6, bright=5200):
    """Layered hit: crack, body, debris. Stereo."""
    r = rng(seed)
    t = T(d)
    chans = []
    for ch in range(2):
        crack = causal(r.standard_normal(len(t)) * np.exp(-t / 0.007), bp(450, bright))
        thud = causal(r.standard_normal(len(t)) * np.exp(-t / (0.055 * size)), bp(55, 420))
        wash = causal(r.standard_normal(len(t)) * np.exp(-t / (0.28 * size)), bp(300, 3000, 1))
        chans.append(0.65 * norm(crack) + 1.0 * norm(thud) + 0.20 * norm(wash))
    body = modal(np.array([62, 97, 143, 211, 334]) / size ** .5, [1, .8, .55, .35, .2],
                 np.array([.20, .14, .10, .07, .04]) * size, d, seed)
    return edges(norm(np.array(chans) * 0.75 + 0.9 * norm(body)), 0.0004, 0.2)


def pluck(f, seed, d=0.9, bright=1.0, dec=0.22):
    """Glass mallet: near-harmonic partials, highs gone first."""
    ks = np.array([1, 2.0, 3.003, 4.01, 5.43, 7.1])
    amps = np.array([1, .42, .20, .11, .06, .03]) * bright ** np.arange(6)
    y = modal(f * ks, amps, dec / (1 + .85 * (ks - 1)), d, seed)
    t = T(d)
    tick = causal(rng(seed + 9).standard_normal(len(t)) * np.exp(-t / .0012), bp(1800, 7000))
    return edges(norm(norm(y) + 0.10 * norm(tick)), 0.0007, 0.06)


def bell_tone(f, seed, d=2.4, dec=0.9):
    """Logo voice: warm FM bell with a soft octave and a slow stereo shimmer."""
    t = T(d)
    out = []
    for det in (1.0, 1.0035, 0.9965):
        w = TAU * f * det * t
        idx = 1.5 * np.exp(-t / 0.10) + 0.20
        y = np.sin(w + idx * np.sin(2 * w)) * np.exp(-t / dec)
        y += 0.30 * np.sin(2.001 * w) * np.exp(-t / (dec * .5))
        y += 0.34 * np.sin(0.5 * w) * np.exp(-t / (dec * .8))
        y += 0.10 * np.sin(5.02 * w) * np.exp(-t / .05)
        out.append(y)
    mid, sa, sb = out                                 # centre voice dominates, so mono holds
    return edges(norm(np.stack([mid + .32 * sa, mid + .32 * sb])), 0.0012, 0.25)


def lead_note(f, seed, d=0.42):
    n = int(d * SR)
    t = np.arange(n) / SR
    fc = 900 + 3600 * np.exp(-t / 0.085)
    y = supersaw(f, n, fc, seed, voices=5, cents=11, width=.8, res=.35)
    return edges(norm(y * adsr(n, .0015, .16, .22, .12)), .0005, .02)


def stab(notes, seed, d, fc_hi, fc_lo, fdec, adec, sus=0.15, cents=15, attack=.0015):
    n = int(d * SR)
    t = np.arange(n) / SR
    fc = fc_lo + (fc_hi - fc_lo) * np.exp(-t / fdec)
    y = np.zeros((2, n))
    for i, nm in enumerate(notes):
        y += supersaw(hz(nm), n, fc, seed * 31 + i, cents=cents, res=.2)
    return edges(norm(y * adsr(n, attack, adec, sus, .12)), .0005, .03)


def pad(notes, t0, t1, fc0, fc1, seed, gain_db, a=.06, r=.35):
    n = int((t1 - t0 + r) * SR)
    t = np.arange(n) / SR
    lfo = 1 + .10 * np.sin(TAU * .7 * t + seed)
    fc = np.geomspace(fc0, fc1, n) * lfo
    y = np.zeros((2, n))
    for i, nm in enumerate(notes):
        y += supersaw(hz(nm), n, fc, seed * 17 + i, voices=5, cents=12)
    y = y / np.sqrt(len(notes)) * 0.5
    put('pad', edges(y * adsr(n, a, 9, 1, r), .001, .02), t0, gain_db)


def bass_note(f, t0, d, gain_db=0.0, open_=900):
    n = int(d * SR)
    t = np.arange(n) / SR
    fc = 160 + open_ * np.exp(-t / .09)
    mid = saw(f, n, fc, 0, .3) + .6 * saw(f * 1.004, n, fc, 1.1, .3) + .6 * saw(f * .996, n, fc, 2.3, .3)
    e = adsr(n, .004, .35, .7, .035)
    put('bass', edges(norm(mid) * e, .001, .01), t0, gain_db - 3)
    put('sub', edges(np.sin(TAU * f * t) * e, .002, .012), t0, gain_db - 5)


def whoosh(peak, before, after, f_hi, f_lo, p0, p1, seed, gain_db, doppler=True):
    """Fly-by. Level is inverse distance; pitch falls through the pass."""
    d = before + after
    t = T(d) - before
    v = 5.0 / d
    amp = 1 / (1 + (t * v * 2.2) ** 2)
    amp = amp * ramp(t, -before, -before * .5) * (1 - ramp(t, after * .5, after))
    s = np.tanh(t * v * 1.6)
    fc = np.sqrt(f_hi * f_lo) * (f_hi / f_lo) ** (-s / 2)
    p = p0 + (p1 - p0) * (s + 1) / 2
    y = norm(noise_sweep(d, fc, .75, seed))
    if doppler:
        y = y + .28 * norm(saw(fc / 9, len(t), fc / 2, 0))
    put('whoosh', pan(edges(y * amp, .01, .02), p), peak - before, gain_db)


# ---------------------------------------------------------------- score

KEYS = 'git commit -m "ship it"'
LOCKS = [12 - (1 - i / 15) ** 1.25 for i in range(16)]       # vortex cells, 11.0 .. 12.0

# --- 0-2: terminal
KEY_PAN = {c: ((i % 10) - 4.5) / 4.5 for row in ('qwertyuiop', 'asdfghjkl;', 'zxcvbnm-"\'')
           for i, c in enumerate(row)}
for i, c in enumerate(KEYS):
    sp = c == ' '
    v = rng(700 + i).uniform(-1.6, .8)
    put('keys', key_click(100 + i, 1.55 if sp else 1.0), .10 + i * .0575,
        -9.5 + v + (1.0 if sp else 0), 0 if sp else .42 * KEY_PAN.get(c, 0))

t = T(.5)
put('keys', key_click(999, 2.1, .25), 1.5, -1.5)
put('keys', edges(np.sin(TAU * np.cumsum(58 + 90 * np.exp(-t / .018)) / SR) * np.exp(-t / .11),
                  .0006, .05), 1.5, -3)
put('intro', pluck(hz('E5'), 41, .5, .7, .16), 1.5, -20)

# room: a sub drone and air fading up under the typing, so the black is not dead
t = T(1.95)
room = (np.sin(TAU * hz('E1') * t) + .45 * np.sin(TAU * hz('B1') * t + 1)) * ramp(t, .0, 1.5)
put('intro', edges(room, .02, .02), 0, -22)
n = len(t)
air = np.stack([noise_sweep(1.95, 900, 1.6, 60 + c) for c in (0, 1)])
put('intro', edges(norm(air) * (.35 + .65 * ramp(t, 0, 1.5)), .05, .02), 0, -37)
for i, nm in enumerate(['B3', 'E4', 'F#4']):
    put('intro', edges(supersaw(hz(nm), n, np.geomspace(250, 1100, n), 70 + i, 5) * ramp(t, .2, 1.9),
                       .01, .02), 0, -31)

# suck-in 1.5 .. 1.93
d = .43
t = T(d)
x = t / d
suck = np.stack([noise_sweep(d, np.geomspace(350, 5200, len(t)), .8, 80 + c) for c in (0, 1)])
put('intro', edges(norm(suck) * x ** 2.4, .01, .006), 1.5, -11)
charge = saw(hz('E3') * 2 ** (2 * x ** 1.6), len(t), 500 + 2600 * x ** 2, 0, .3)
put('intro', pan(edges(norm(charge) * x ** 1.8, .01, .006), .5 * np.sin(TAU * 11 * x ** 2)), 1.5, -17)

# --- harmony: (start, end, bass, voicing)
CH = [(2.0, 3.0, 'E1', ['E3', 'B3', 'E4', 'F#4', 'G#4', 'B4']),
      (3.0, 4.0, 'C#2', ['C#3', 'G#3', 'D#4', 'E4', 'G#4', 'B4']),
      (4.0, 5.0, 'A1', ['A2', 'E3', 'C#4', 'E4', 'G#4', 'B4']),
      (5.0, 6.0, 'B1', ['B2', 'F#3', 'D#4', 'E4', 'F#4', 'B4']),
      (6.0, 7.0, 'A1', ['A2', 'E3', 'B3', 'C#4', 'G#4']),
      (7.0, 8.0, 'F#1', ['F#2', 'E3', 'A3', 'B3', 'G#4']),
      (8.0, 8.5, 'G#1', ['G#2', 'E3', 'B3', 'E4', 'G#4', 'B4']),
      (8.5, 9.0, 'A1', ['A2', 'E3', 'C#4', 'E4', 'A4', 'C#5']),
      (9.0, 9.5, 'B1', ['B2', 'F#3', 'D#4', 'F#4', 'B4', 'D#5']),
      (9.5, 10.0, 'C#2', ['C#3', 'G#3', 'E4', 'G#4', 'C#5', 'E5']),
      (10.0, 11.0, 'A1', ['A2', 'E3', 'C#4', 'G#4', 'B4', 'E5']),
      (11.0, 12.0, 'B1', ['B2', 'F#3', 'E4', 'F#4', 'B4', 'E5'])]
PADS = [(700, 1300, -12), (900, 1500, -12), (1100, 1900, -11), (1500, 2800, -10.5),
        (1600, 700, -11), (650, 1500, -11), (1500, 1300, -13), (1600, 1400, -13),
        (1700, 1500, -13), (1900, 1700, -13), (1100, 1700, -11), (1700, 5000, -9)]
for i, ((a, b, _, notes), (f0, f1, g)) in enumerate(zip(CH, PADS)):
    cut = .02 if b == 12.0 else (.12 if b == 6.0 else .3)
    pad(notes, a, b, f0, f1, i + 1, g, a=.012, r=cut)

# --- 2.00 drop
put('boom', boom(150, hz('E1'), .055, .62, 1.7), 2.0, 1.0)
put('impact', impact(200, 1.3, 1.9), 2.0, -2)
drop = stab(['E3', 'B3', 'E4', 'G#4', 'B4', 'F#5'], 3, 1.6, 6200, 900, .22, .38, .12, 17)
put('stab', drop, 2.0, -2.5)
# shockwave rolling outwards
d = 1.1
t = T(d)
sh = np.stack([noise_sweep(d, 2400 * np.exp(-t / .35) + 160, .9, 210 + c) for c in (0, 1)])
put('whoosh', edges(norm(sh) * ramp(t, 0, .03) * np.exp(-t / .3), .002, .1), 2.0, -13)

# the drop chord, reversed through the hall, sucking into it
HALL = reverb_ir(2.6, .9, 2.8, .016, 11)
ROOM = reverb_ir(.55, .28, .6, .004, 12, 180, 8000)
rv = convolve(np.concatenate([drop, np.zeros((2, SR))], 1), HALL)[:, :int(1.0 * SR)][:, ::-1]
rv = norm(rv[:, -int(.43 * SR) - 2000:-2000])
put('intro', edges(rv * np.linspace(0, 1, rv.shape[1]) ** 1.5, .01, .006), 1.5, -9)

# --- groove
for i, (c, g, dec) in enumerate([(2, -13, .42), (3, -19, .22), (4, -15, .32), (6, -17, .30), (8, -15, .30),
                                 (8.5, -19, .16), (9, -18, .16), (9.5, -17, .16), (10, -14, .42), (12, -15, .40)]):
    put('crash', crash(2000 + i, dec, dec * 4), c, g)
for i, (a, _, _, notes) in enumerate(CH[:4]):         # pumping offbeat chords
    for j, off in enumerate((.25, .4375, .75, .9375)):
        if a + off > 2.3:
            put('stab', stab(notes[1:], 60 + i * 4 + j, .24, 3000 + 500 * i, 650, .07, .10, .1, 16),
                a + off, -10.5 - (3 if j % 2 else 0))
KICKS = [2, 2.5, 3, 3.5, 4, 4.5, 5, 5.5, 6, 7.5, 8, 8.5, 9, 9.5, 10, 12]
for k in KICKS:
    put('drums', kick(), k, {7.5: -6, 12: -4, 2: -3.5, 6: -3.5, 10: -3}.get(k, -1.5))
for i, c in enumerate([2.5, 3.5, 4.5, 5.5, 8.5, 9.5]):
    put('drums', clap(300 + i), c, -5)
for i, (c, g) in enumerate([(5.75, -13), (5.875, -10), (7.75, -14), (7.875, -11)]):
    put('drums', clap(320 + i), c, g)
for a, b in ((2.0, 6.0), (8.0, 10.0)):
    for i in range(int((b - a) * 8)):
        q = i % 4
        tt = a + i * .125
        if tt == 2.0:
            continue
        r = rng(400 + i + int(a) * 50)
        g = {0: -27, 1: -25, 2: -17, 3: -24}[q] + r.uniform(-1.2, 1.2)
        put('hats', hat(420 + i, .065 if q == 2 else .02, .22 if q == 2 else .08), tt, g,
            .35 * np.sin(i * 1.9))
for i in range(4):                                    # half-time air under the reveal
    put('hats', hat(470 + i, .03, .1), 6.5 + i * .375, -28, (-1) ** i * .5)

# --- bass: offbeat pump, 8ths under the drop
for a, b, root, _ in CH[:4]:
    f = hz(root)
    for i in range(4):
        tt = a + i * .25
        if tt >= 2.5:
            bass_note(f * (2 if i == 3 and a != 3 else 1), tt, .235, -5.5 + (1 if i % 2 else 0), 1100)
bass_note(hz('A1'), 6.0, .98, -6.5, 500)
bass_note(hz('F#1'), 7.0, .70, -7.5, 450)
bass_note(hz('F#1'), 7.75, .235, -7.5, 700)
for a, b, root, _ in CH[6:10]:
    bass_note(hz(root), a, .23, -5, 1400)
    bass_note(hz(root), a + .25, .235, -5, 1100)
bass_note(hz('A1'), 10.0, .98, -6, 700)
for i in range(8):                                    # dominant pedal, tightening
    bass_note(hz('B1'), 11 + i * .125, .115, -9 + i * .35, 500 + 170 * i)

# --- 2-3: cells light left to right.  3-4: arpeggio as they scatter into a year
SC = ['E5', 'F#5', 'G#5', 'B5', 'C#6', 'E6', 'F#6', 'G#6', 'B6']
order = [0, 3, 2, 4, 1, 5, 3, 6, 2, 5, 4, 7, 5, 6, 8]
for i, k in enumerate(order):
    put('pluck', pluck(hz(SC[k]), 500 + i, .7, 1.0, .17), 2.0625 + i * .0625,
        -13.5 + rng(520 + i).uniform(-2, 1), -.8 + 1.6 * i / 14)
arp = ['C#5', 'G#5', 'B5', 'D#6', 'E6', 'B5', 'G#5', 'E5']
for i in range(16):
    f = hz(arp[i % 8]) * (2 if i >= 8 and i % 4 == 3 else 1)
    put('pluck', pluck(f, 540 + i, .7, 1.1, .2), 3 + i * .0625,
        -11.5 - (2.5 if i % 2 else 0), .75 * np.sin(i * 2.4))
for i, nm in enumerate(['E4', 'B4', 'F#4', 'G#4']):   # motif, buried in the drop
    put('lead', lead_note(hz(nm), 560 + i, .5), 2.0 + i * .25, -13, 0)
for i, nm in enumerate(['E4', 'G#4', 'B4', 'E5']):
    put('lead', lead_note(hz(nm), 570 + i, .4), 3.0 + i * .25, -14, 0)

# --- 4-6: a commit lands every half beat, the tune climbs with it
RISE = ['C#5', 'E5', 'F#5', 'G#5', 'B5', 'C#6', 'D#6', 'F#6']
for i, nm in enumerate(RISE):
    tt = 4 + i * .25
    pp = (-1) ** i * (.25 + .05 * i)
    put('lead', lead_note(hz(nm), 600 + i), tt, -7.0 - .35 * i)
    put('lead', lead_note(hz(nm) / 2, 620 + i), tt, -11)
    put('pluck', pluck(hz(nm) * 2, 640 + i, .6, .7, .12), tt, -15.5, -pp)
    put('impact', impact(660 + i, .5, .45, 4200), tt, (-5.5 if i % 2 else -7.5), pp)
    tom = hz({0: 'A2', 1: 'B2'}[i // 4])
    t = T(.3)
    put('impact', edges(np.sin(TAU * np.cumsum(tom * (1 + .8 * np.exp(-t / .02))) / SR)
                        * np.exp(-t / .07), .0006, .05), tt, -8.5, pp * .6)
    d = .13                                           # beam falling in
    x = T(d) / d
    zip_ = noise_sweep(d, 5200 * (900 / 5200) ** x, .5, 680 + i)
    put('whoosh', edges(norm(zip_) * x ** 2, .005, .004), tt - d, -19, pp)
whoosh(4.38, .38, .50, 2600, 480, -.95, .95, 700, -7.5)
whoosh(5.12, .42, .50, 3000, 520, .95, -.95, 701, -7)
whoosh(5.70, .45, .28, 3600, 900, -.8, .5, 702, -7.5)

# --- 6.00: SLAM, then air
put('boom', boom(170, hz('A1') / 1, .06, .55, 1.5), 6.0, -5)
put('impact', impact(800, 1.7, 2.0, 4400), 6.0, 0)
slap = causal(rng(801).standard_normal((2, int(.2 * SR))) * np.exp(-T(.2) / .012), bp(180, 2600))
put('impact', edges(norm(slap), .0003, .05), 6.0, 8)
put('stab', stab(['A2', 'E3', 'A3', 'C#4', 'E4', 'B4'], 8, 1.3, 4200, 500, .14, .26, .08, 16), 6.0, 3)
# counters roll 6.3 .. 7.0, slowing as they settle
roll = [6.3 + .7 * (1 - (1 - i / 22) ** .55) if i < 22 else 6.98 for i in range(22)]
roll = [6.3 + 6.98 - r for r in roll][::-1]
for i, tt in enumerate(roll):
    y = modal(np.array([1, 2.7]) * (1250 + 28 * i), [1, .3], [.006, .003], .04)
    put('ui', edges(norm(y), .0004, .01), tt, -24.5 + 3 * i / 21, .45 * np.sin(i * 1.3))
# hover, and the click it promises
t = T(.09)
tick = causal(rng(810).standard_normal(len(t)) * np.exp(-t / .0011), bp(1500, 6500))
put('ui', edges(norm(tick) * .5 + norm(modal([660, 1480, 2350], [1, .6, .3], [.012, .008, .004], .09)),
                .0002, .02), 7.0, -8)
put('bell', bell_tone(hz('B5'), 811, 1.0, .28), 7.0, -15)
for i, (tt, nm) in enumerate([(6.25, 'E5'), (6.5, 'B5'), (6.75, 'F#5'), (7.25, 'G#5'), (7.5, 'E5'), (7.75, 'F#5')]):
    put('pluck', pluck(hz(nm), 820 + i, .9, .55, .28), tt, -14.5, (-1) ** i * .45)
# inhale into the colours
d = .55
t = T(d)
inh = np.stack([noise_sweep(d, np.geomspace(500, 4200, len(t)), .8, 830 + c) for c in (0, 1)])
put('whoosh', edges(norm(inh) * (t / d) ** 2.6, .01, .004), 8 - d, -12)

# --- 8-10: five colours, five inversions climbing
TOP = ['B5', 'C#6', 'D#6', 'E6', 'G#6']
for i in range(5):
    tt = 8 + i * .5
    notes = CH[6 + i][3]
    last = i == 4
    put('stab', stab(notes, 20 + i, 1.5 if last else .62, 4800 + 450 * i, 700, .28 if last else .13,
                     .42 if last else .17, .12, 16), tt, -3.2 + .3 * i)
    put('impact', impact(900 + i, 1.2 if last else .7, 1.6 if last else .6, 4600), tt, -3 if last else -5.5)
    put('pluck', pluck(hz(TOP[i]), 910 + i, 1.0, .9, .26), tt, -8.5, (-.6, .6, -.4, .4, 0)[i])
    put('lead', lead_note(hz(TOP[i]) / 2, 920 + i, .45), tt, -9.5)
    if not last:                                      # answering echo on the offbeat
        for j, nm in enumerate(notes[-3:]):
            put('pluck', pluck(hz(nm) * 2, 930 + i * 4 + j, .5, .8, .13), tt + .25 + j * .0625,
                -15.5, (-1) ** (i + j) * .7)
put('boom', boom(120, hz('A1'), .05, .5, 1.2), 10.0, -2)

# --- 10-12: vortex
d = 1.965
t = T(d)
x = t / d
spin = np.sin(TAU * (1.2 * x + 4.3 * x ** 2.6))       # circles faster and faster
w = norm(noise_sweep(d, np.geomspace(320, 4300, len(t)), .55 + .35 * x, 1000))
put('whoosh', pan(edges(w * (.12 + .88 * x ** 1.9), .02, .006), .9 * spin), 10.0, -7.5)
w2 = norm(noise_sweep(d, np.geomspace(140, 1500, len(t)), .6, 1001))
put('whoosh', pan(edges(w2 * (.2 + .8 * x), .02, .006), -.9 * spin), 10.0, -12)
for o in range(5):                                    # endless rise
    pos = (o + 1.6 * x) / 5
    f = hz('B1') * 2 ** (5 * pos)
    a = np.sin(np.clip(pos, 0, 1) * np.pi) ** 2
    put('whoosh', pan(edges(saw(f, len(t), 2.5 * f) * a * x ** 1.3, .02, .006), .5 * spin * (-1) ** o),
        10.0, -19)
MAJ = ['E', 'F#', 'G#', 'A', 'B', 'C#', 'D#']
climb = [m + str(o + (m in ('C#', 'D#'))) for o in (3, 4, 5) for m in MAJ] + ['E6']
climb = climb[-16:]                                   # diatonic, last one is E6
for i, tt in enumerate(LOCKS):
    pp = .75 * np.cos(i * 2.2) * (1 - i / 15)
    put('pluck', pluck(hz(climb[i]), 1100 + i, .7, 1.45, .13), tt, -7.5 + 3.5 * i / 15, pp)
    put('ui', key_click(1130 + i, 1.25 - .5 * i / 15, .08), tt, -6.5 + 5.5 * i / 15, pp)
for i, tt in enumerate(LOCKS[4:-1]):                  # soft roll glued to the locks
    put('drums', clap(1200 + i, .10), tt, -21 + 8 * i / 10, 0)
air = np.stack([noise_sweep(d, np.geomspace(2500, 10500, len(t)), .6, 1010 + c) for c in (0, 1)])
put('whoosh', edges(norm(air) * x ** 3, .02, .006), 10.0, -19)

# --- 12.00: home
put('boom', boom(140, hz('E1'), .05, .48, 1.7), 12.0, 0)
put('impact', impact(1300, 1.4, 1.9, 4200), 12.0, -3)
put('stab', stab(['E2', 'B2', 'E3', 'B3', 'E4', 'G#4', 'B4'], 40, 1.95, 4200, 480, .30, .55, .10, 14), 12.0, -4)
pad(['E3', 'B3', 'E4', 'F#4', 'G#4', 'B4'], 12.0, 13.0, 1900, 420, 50, -14.5, a=.02, r=.7)
for i, (tt, nm) in enumerate([(12.0, 'E5'), (12.25, 'B5'), (12.5, 'F#5'), (12.75, 'G#5')]):
    put('bell', bell_tone(hz(nm), 1400 + i, 1.2, .26 if i < 3 else .34), tt,
        (-5.5, -4.5, -5, -3.5)[i], (-.0, .3, -.3, 0)[i])
put('bell', bell_tone(hz('E6'), 1410, 1.1, .3), 12.75, -14, .2)

# ---------------------------------------------------------------- mix

tl = np.arange(L) / SR


def sidechain(depth, rec):
    g = np.ones(L)
    for k in KICKS:
        s = int(k * SR)
        n = min(L - s, int(.6 * SR))
        t = np.arange(n) / SR
        d = depth * (.6 if k == 7.5 else 1)
        g[s:s + n] = np.minimum(g[s:s + n], 1 - d * np.exp(-(t / rec) ** 2.2) * ramp(t, 0, .002))
    return g


SEND = {  # bus: (dry dB, hall, room, delay, pump depth)
    'keys': (0, .035, .16, 0, 0), 'intro': (0, .10, 0, 0, 0), 'drums': (0, .035, .10, 0, 0),
    'hats': (0, .05, .10, 0, .25), 'impact': (0, .17, .06, 0, 0), 'sub': (0, 0, 0, 0, .55),
    'bass': (0, 0, .03, 0, .62), 'pad': (0, .22, 0, 0, .62), 'stab': (0, .20, .05, .05, .22),
    'pluck': (0, .28, 0, .34, .12), 'lead': (0, .20, .04, .24, .20), 'bell': (0, .20, 0, .22, 0),
    'whoosh': (0, .16, 0, 0, .15), 'ui': (0, .12, .12, 0, 0),
    'boom': (0, 0, 0, 0, 0), 'crash': (0, .06, 0, 0, .15)}
TONE = {
    'pad': bp(150, 9000), 'stab': hp(115), 'lead': hp(210), 'pluck': hp(330), 'whoosh': hp(130),
    'impact': hp(38), 'bass': hp(75), 'bell': hp(180), 'keys': hp(60), 'ui': hp(250)}
OFFSETS = {'keys': 1, 'intro': -2, 'drums': 1.8, 'hats': 8.5, 'impact': 2, 'sub': -4.5, 'boom': -3, 'bass': 1.5,
           'pad': 3, 'stab': 4, 'pluck': 1, 'lead': 1.5, 'bell': -4, 'whoosh': 2, 'ui': 3, 'crash': 3}

DRIVE = {'drums': 3, 'bass': 5, 'impact': 3, 'stab': 2, 'sub': 1}


def mixdown():
    stems = {}
    hall_in = {'pre': np.zeros((2, L)), 'post': np.zeros((2, L))}
    room_in = {'pre': np.zeros((2, L)), 'post': np.zeros((2, L))}
    dly_in = np.zeros((2, L))
    for k, x in BUS.items():
        g, h, r, dl, pump = SEND[k]
        if k in TONE:
            x = causal(x, TONE[k])
        if k in DRIVE:
            x = saturate(x, DRIVE[k])
        if pump:
            x = x * sidechain(pump, .13 if k == 'sub' else .19)
        if k == 'whoosh':                             # each lock punches a hole in the wind
            for tt in LOCKS[:-1]:
                x = x * (1 - .8 * ramp(tl, tt - .006, tt) * np.exp(-np.maximum(tl - tt, 0) / .022))
        x = x * db(g + OFFSETS[k])
        stems[k] = x
        side = 'pre' if k in ('keys', 'intro') else 'post'
        hall_in[side] += x * h
        room_in[side] += x * r
        dly_in += x * dl
    dly = pingpong(dly_in, .375, .55)
    hall_in['post'] += dly * .25
    duck = sidechain(.45, .2)
    stems['delay'] = dly * sidechain(.3, .19)
    pre = convolve(hall_in['pre'], HALL) + convolve(room_in['pre'], ROOM)
    stems['verb'] = (convolve(hall_in['post'], HALL) + convolve(room_in['post'], ROOM)) * 1.5 * duck
    stems['verb_pre'] = pre * 1.5
    # the breath before the drop: everything from the terminal is gone by 1.945 and stays gone
    gone = 1 - ramp(tl, 1.915, 1.945)
    for k in ('keys', 'intro', 'verb_pre'):
        stems[k] = stems[k] * gone
    # smaller breaths before the slam and the lock
    breath = np.ones(L)
    for cue, a, floor in ((6.0, .055, .12), (8.0, .020, .15), (12.0, .030, .22)):
        dip = ramp(tl, cue - a, cue - a + .015) * (1 - ramp(tl, cue - .0012, cue))
        breath *= 1 - (1 - floor) * dip
    # the ride: hits stand proud, then the room opens for the next one
    ride = db(np.interp(tl, [0, 1.99, 2, 2.6, 3, 4, 5, 5.99, 6, 6.35, 6.9, 7.98, 8, 9.9, 10, 10.4, 11, 11.96, 12, 12.6],
                            [0, 0, 2.2, 1.6, 0, .3, .8, .8, 3.2, .5, -1.5, -1, .8, 1.2, 2, -.5, -3, .3, 1.6, .3]))
    stems = {k: v * breath * ride for k, v in stems.items()}
    return stems


def k_blocks(x, hop=.1):
    """BS.1770 K-weighted mean square in 400 ms blocks."""
    def resp(f):
        z = np.exp(-1j * TAU * f / SR)
        b1, a1 = (1.53512485958697, -2.69169618940638, 1.19839281085285), (1, -1.69065929318241, .73248077421585)
        b2, a2 = (1, -2, 1), (1, -1.99004745483398, .99007225036621)
        h = lambda b, a: (b[0] + b[1] * z + b[2] * z * z) / (a[0] + a[1] * z + a[2] * z * z)
        return np.abs(h(b1, a1) * h(b2, a2))
    p = np.sum(fftfilt(x, resp) ** 2, 0)
    c = np.concatenate([[0], np.cumsum(p)])
    w = int(.4 * SR)
    s = np.arange(0, x.shape[1] - w + 1, int(hop * SR))
    return (c[s + w] - c[s]) / w


def lufs(x):
    z = k_blocks(x)
    lk = lambda v: -.691 + 10 * np.log10(v + 1e-20)
    z = z[lk(z) > -70]
    return lk(np.mean(z[lk(z) > lk(np.mean(z)) - 10]))


def slide_min(x, w):
    """Minimum of x[n .. n+w-1], by doubling."""
    y, k = x.copy(), 1
    while k < w:
        s = min(k, w - k)
        y = np.minimum(y, np.concatenate([y[s:], np.full(s, 1.0)]))
        k += s
    return y


def limiter(x, ceil, look=.0025, rel=.075):
    n = x.shape[1]
    pk = np.abs(up(x)).max(0).reshape(n, 4).max(1)
    pk = np.maximum(pk, np.maximum(np.roll(pk, 1), np.roll(pk, -1)))
    w = int(look * SR)
    g = slide_min(np.minimum(1, ceil / np.maximum(pk, 1e-9)), w)
    c = np.exp(-1 / (rel * SR))
    out, cur = np.empty(n), 1.0
    for i, v in enumerate(g.tolist()):
        cur = v if v < cur else v + (cur - v) * c
        out[i] = cur
    k = np.hanning(w + 2)[1:-1]
    g = np.convolve(np.concatenate([np.ones(w - 1), out]), k / k.sum(), 'valid')
    return x * g, g


def glue(x, thresh_db=-15, ratio=2.0, atk=.02, rel=.16):
    """Slow bus compression keyed off RMS, control rate 1 ms."""
    h = SR // 1000
    key = fftfilt(x, hp(90))
    p = np.mean(key ** 2, 0).reshape(-1, h).mean(1)
    lvl, out = 1e-9, []
    for v in p.tolist():
        c = np.exp(-.001 / (atk if v > lvl else rel))
        lvl = v + (lvl - v) * c
        out.append(max(0.0, 10 * np.log10(lvl + 1e-12) - thresh_db))
    g = db(-np.array(out) * (1 - 1 / ratio))
    return x * np.interp(np.arange(x.shape[1]), np.arange(len(g)) * h, g)


def master(x):
    x = causal(x, lambda f: hp(26)(f) * bell(300, -1.2, .8)(f) * (1 + .35 / (1 + (6000 / np.maximum(f, 1)) ** 3)))
    m, s = (x[0] + x[1]) / 2, (x[0] - x[1]) / 2
    s = causal(s, hp(140)) * 1.08                     # lows are mono, the rest a touch wider
    x = saturate(glue(np.stack([m + s, m - s])), 1.5)
    x = causal(x, hp(24, 3))[:, :N]                   # no DC, no rumble
    fade = np.cos(np.clip((tl[:N] - 13.75) / .249, 0, 1) * np.pi / 2) ** 2
    x = x * fade
    g = 0.0
    for _ in range(7):
        y, gr = limiter(x * db(g), db(CEIL_DB))
        g += TARGET_LUFS - lufs(y)
    y, gr = limiter(x * db(g), db(CEIL_DB))
    print(f'master gain {g:+.2f} dB  LUFS {lufs(y):.2f}  max GR {20*np.log10(gr.min()):.1f} dB  '
          f'samples under 3 dB GR {np.mean(gr < .708)*100:.1f}%')
    return y


def write(path, x, seed=1):
    q = 2 ** 23
    r = rng(seed)
    dither = r.random(x.shape) - r.random(x.shape)
    v = np.clip(np.round(x * (q - 1) + dither), -q, q - 1).astype('<i4')
    v[:, -48:] = 0
    raw = v.T.reshape(-1, 1).view(np.uint8).reshape(-1, 4)[:, :3].tobytes()
    with wave.open(path, 'wb') as f:
        f.setnchannels(2)
        f.setsampwidth(3)
        f.setframerate(SR)
        f.writeframes(raw)


if __name__ == '__main__':
    st = mixdown()
    if '--stems' in sys.argv:
        out = sys.argv[sys.argv.index('--stems') + 1]
        os.makedirs(out, exist_ok=True)
        np.savez(os.path.join(out, 'stems.npz'), **{k: v[:, :N].astype(np.float32) for k, v in st.items()})
    y = master(sum(st.values()))
    assert y.shape == (2, N) and np.all(np.isfinite(y))
    write(os.path.join(HERE, 'mix.wav'), y)
