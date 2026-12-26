#!/usr/bin/env python3
"""Generate a 75-second dark cinematic electronic soundtrack (138 BPM, 44.1kHz stereo WAV)."""
import math
import random
import struct
import wave
from pathlib import Path

SR = 44100
DURATION = 75.0
N = int(SR * DURATION)
BPM = 138.0
BEAT = 60.0 / BPM  # ~0.4348s
BAR = BEAT * 4.0

# Act transition timestamps (seconds) for subtle cinematic impacts & risers
IMPACTS = [0.0, 5.0, 13.0, 22.0, 35.0, 43.0, 52.0, 64.0, 70.0]

# Dark minor chord progression (Hz): Dm, Bb, F, C (shifting darker for act 7/8)
CHORDS = [
    (73.42, 110.00, 146.83, 174.61),  # Dm
    (58.27, 87.31, 116.54, 146.83),   # Bb
    (65.41, 98.00, 130.81, 164.81),   # C/Am tension
    (55.00, 82.41, 110.00, 130.81),   # Am
]

rng = random.Random(42)
out_l = [0.0] * N
out_r = [0.0] * N

# Pre-compute simple pink-ish noise buffer for hats/risers
noise = [rng.uniform(-1.0, 1.0) for _ in range(SR * 4)]

two_pi = 2.0 * math.pi
fade_in_n = int(SR * 0.4)
fade_out_n = int(SR * 2.2)

for i in range(N):
    t = i / SR

    # Section energy curve (0.0 -> 1.0)
    if t < 5.0:
        energy = 0.28 + 0.35 * (t / 5.0)
    elif t < 13.0:
        energy = 0.62
    elif t < 22.0:
        energy = 0.78
    elif t < 35.0:
        energy = 0.94  # Pure cinema
    elif t < 43.0:
        energy = 0.85  # Total control
    elif t < 52.0:
        energy = 0.80  # Ecosystem
    elif t < 64.0:
        energy = 0.88  # Beyond desktop
    elif t < 70.0:
        energy = 0.96  # Engineering climax
    else:
        energy = 0.90 * max(0.0, 1.0 - (t - 71.5) / 3.5)

    # Beat / eighth position
    beat_idx = int(t / BEAT)
    beat_pos = (t % BEAT) / BEAT
    eighth_pos = (t % (BEAT * 0.5)) / (BEAT * 0.5)
    bar_idx = int(t / BAR)
    chord = CHORDS[bar_idx % len(CHORDS)]

    # Kick drum (active from 4.35s to 71.5s, punchier on strong acts)
    kick = 0.0
    if 4.35 <= t < 71.5:
        kt = beat_pos * BEAT
        if kt < 0.28:
            # Drop pitch from 140Hz down to 44Hz
            f_env = 44.0 + 105.0 * math.exp(-kt * 26.0)
            a_env = math.exp(-kt * 11.5)
            kick = math.sin(two_pi * f_env * kt) * a_env * 0.56 * min(1.0, energy + 0.15)

    # Sidechain pump linked to beat
    sidechain = 1.0 if (t < 4.35 or t >= 71.5) else (0.38 + 0.62 * min(1.0, beat_pos * 2.4))

    # Deep sub bass pulse (16th/8th rolling dark synth bass on root)
    root = chord[0]
    bass_env = math.exp(-eighth_pos * 4.2) if (13.0 <= t < 70.5) else 0.72
    bass = (
        math.sin(two_pi * root * t) * 0.58
        + math.sin(two_pi * root * 2.0 * t) * 0.18
        + math.tanh(math.sin(two_pi * root * t) * 2.2) * 0.14
    ) * bass_env * sidechain * 0.30 * energy

    # Wide atmospheric pad (stereo detuned)
    pad_l = 0.0
    pad_r = 0.0
    lfo = 0.5 + 0.5 * math.sin(two_pi * 0.11 * t)
    for idx_n, freq in enumerate(chord[1:], 1):
        det = 1.0 + idx_n * 0.0022
        pad_l += math.sin(two_pi * freq * t) * 0.55 + math.sin(two_pi * freq * 2.0 * t) * (0.12 * lfo)
        pad_r += math.sin(two_pi * freq * det * t) * 0.55 + math.sin(two_pi * freq * det * 2.0 * t) * (0.12 * (1.0 - lfo))
    pad_gain = 0.085 * sidechain * (0.55 + 0.45 * energy)
    pad_l *= pad_gain
    pad_r *= pad_gain

    # Subtle rhythmic arpeggio pulse in mid acts
    arp = 0.0
    if 13.0 <= t < 70.0:
        step = int(t / (BEAT * 0.5)) % 4
        afreq = chord[step] * (4.0 if step > 1 else 2.0)
        a_env = math.exp(-eighth_pos * 8.5)
        arp = math.sin(two_pi * afreq * t) * a_env * 0.055 * energy

    # Crisp dark hi-hat / tick
    hat = 0.0
    if 12.5 <= t < 70.0:
        ht = (t + BEAT * 0.5) % BEAT
        if ht < 0.045:
            hat = noise[i % len(noise)] * math.exp(-ht * 85.0) * 0.065 * energy

    # Act transition sub-impacts & short riser sweeps
    imp = 0.0
    for it in IMPACTS:
        dt = t - it
        if 0.0 <= dt < 0.95:
            f_i = 36.0 + 78.0 * math.exp(-dt * 9.0)
            imp += math.sin(two_pi * f_i * dt) * math.exp(-dt * 3.8) * 0.42
            if dt < 0.14:
                imp += noise[i % len(noise)] * math.exp(-dt * 24.0) * 0.14
        elif -1.35 <= dt < 0.0 and it > 0.0:
            p = (dt + 1.35) / 1.35
            imp += noise[i % len(noise)] * (p * p) * 0.095
            imp += math.sin(two_pi * (110.0 + p * 520.0) * t) * (p * p) * 0.04

    sl = kick + bass + pad_l + arp * (0.65 + 0.35 * math.sin(t * 1.4)) + hat + imp
    sr = kick + bass + pad_r + arp * (0.65 + 0.35 * math.cos(t * 1.4)) + hat + imp

    # Master fade in/out + gentle soft-clip limiter
    fade = 1.0
    if i < fade_in_n:
        fade = i / fade_in_n
    elif i > N - fade_out_n:
        fade = max(0.0, (N - i) / fade_out_n)

    out_l[i] = math.tanh(sl * 0.95) * fade
    out_r[i] = math.tanh(sr * 0.95) * fade

out_path = Path(__file__).resolve().parent / "public" / "soundtrack_75s.wav"
with wave.open(str(out_path), "wb") as wf:
    wf.setnchannels(2)
    wf.setsampwidth(2)
    wf.setframerate(SR)
    buf = bytearray(N * 4)
    for i in range(N):
        lv = max(-32767, min(32767, int(out_l[i] * 32767)))
        rv = max(-32767, min(32767, int(out_r[i] * 32767)))
        struct.pack_into("<hh", buf, i * 4, lv, rv)
    wf.writeframes(buf)

print(f"Wrote {out_path} ({DURATION}s, {SR}Hz stereo, {len(buf)//1024} KiB)")
