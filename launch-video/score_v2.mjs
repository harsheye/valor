// Synthesizes a punchy 45.0s stereo 48kHz darkwave-cinema soundtrack at 132 BPM.
// Every act transition gets a beat-synced filtered riser + sub-drop boom + crisp transient hit.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const OUT = path.join(__dirname, 'public', 'board45', 'score_v2.wav');

const SR = 48000;
const DUR = 45.0;
const N = Math.floor(SR * DUR);
const BPM = 132.0;
const BEAT = 60.0 / BPM; // 0.454545s
const TWO_PI = Math.PI * 2;

// Exact act cut timestamps (seconds) — synced 1:1 with FilmV2.tsx!
export const CUTS = [
  0.0,   // 0: Cold open
  3.2,   // 1: Redesigned Netflix pages
  7.6,   // 2: Browse & Find
  10.8,  // 3: Compact ZIP Episode Picker (shimmer morph + search + green watched)
  14.8,  // 4: 15x Parallel Engine & 5-min warm cache + seek cancel
  19.2,  // 5: Magnet to episode
  22.6,  // 6: Netflix Next Episode end screen
  26.2,  // 7: Servers & Valor Share
  29.4,  // 8: TMDB / IntroDB / Link toast
  32.2,  // 9: Theme morph studio
  35.6,  // 10: Rapid montage (HDR 35.6, EQ 36.65, Cast/SyncPlay 37.7, Stats/Music 38.75)
  39.8,  // 11: What's new in v1.1.4 + Finale (morph at 41.6)
];
const SUB_HITS = [1.5, 5.4, 12.2, 16.9, 17.85, 24.4, 27.8, 33.05, 33.9, 34.75, 36.65, 37.7, 38.75, 41.6];

const left = new Float32Array(N);
const right = new Float32Array(N);

// Deterministic fast PRNG
let seed = 0x51a7b3c9;
function rand() {
  seed ^= seed << 13;
  seed ^= seed >>> 17;
  seed ^= seed << 5;
  return ((seed >>> 0) / 4294967296) * 2 - 1;
}

// Pre-generated noise buffer (2s)
const noiseBuf = new Float32Array(SR * 2);
for (let i = 0; i < noiseBuf.length; i++) noiseBuf[i] = rand();

// Chord progression (Am - F - C - G/Em) in Hz — dark, glossy, triumphant
const ROOTS = [55.0, 43.6535, 65.4064, 48.9994];
const CHORDS = [
  [110.0, 130.81, 164.81, 220.0, 261.63],   // Am9 feel
  [87.31, 110.0, 130.81, 174.61, 220.0],    // Fmaj7
  [130.81, 164.81, 196.0, 246.94, 329.63],  // Cmaj7
  [98.0, 123.47, 146.83, 196.0, 246.94],    // G6
];
const ARP_RATIOS = [1, 1.5, 2, 1.5, 2.5, 2, 3, 2];

function addStereo(startSec, durSec, fn) {
  const s0 = Math.max(0, Math.floor(startSec * SR));
  const s1 = Math.min(N, Math.floor((startSec + durSec) * SR));
  if (s1 <= s0) return;
  for (let i = s0; i < s1; i++) {
    const t = (i - s0) / SR;
    const edge = Math.min(1, t * 240, (durSec - t) * 80);
    const [l, r] = fn(t, i);
    left[i] += l * edge;
    right[i] += r * edge;
  }
}

// Simple 1-pole low-pass state for lush warmth
let lpL = 0, lpR = 0, lpNL = 0;

function addNoiseHit(at, dur, gain, pan, decay, hpAmount = 0.0) {
  const s0 = Math.max(0, Math.floor(at * SR));
  const s1 = Math.min(N, Math.floor((at + dur) * SR));
  let prev = 0;
  const gL = gain * Math.sqrt(0.5 * (1 - pan));
  const gR = gain * Math.sqrt(0.5 * (1 + pan));
  for (let i = s0; i < s1; i++) {
    const t = (i - s0) / SR;
    const raw = noiseBuf[i % noiseBuf.length];
    const filtered = hpAmount > 0 ? raw - prev * hpAmount : raw;
    prev = raw;
    const env = Math.exp(-t * decay);
    left[i] += filtered * env * gL;
    right[i] += filtered * env * gR;
  }
}

function addKick(at, gain = 0.68, punch = 140) {
  const s0 = Math.max(0, Math.floor(at * SR));
  const s1 = Math.min(N, Math.floor((at + 0.42) * SR));
  let phase = 0;
  for (let i = s0; i < s1; i++) {
    const t = (i - s0) / SR;
    const freq = 42.0 + punch * Math.exp(-t * 32.0);
    phase += (TWO_PI * freq) / SR;
    const body = Math.sin(phase) * Math.exp(-t * 10.2);
    const click = t < 0.012 ? Math.sin(TWO_PI * 1200 * t) * Math.exp(-t * 360) * 0.25 : 0;
    const v = Math.tanh((body + click) * 1.35) * gain;
    left[i] += v;
    right[i] += v;
  }
}

// Build beat grid (99 beats over 45s @ 132 BPM)
const totalBeats = Math.floor(DUR / BEAT);
for (let b = 0; b < totalBeats; b++) {
  const t = b * BEAT;
  const bar = Math.floor(b / 4);
  const inBar = b % 4;
  const root = t >= 41.4 ? 55.0 : ROOTS[bar % 4];
  const chord = t >= 41.4 ? [110.0, 164.81, 220.0, 261.63, 329.63] : CHORDS[bar % 4];

  const isIntro = t < 3.0;
  const isFinale = t >= 41.6;
  const isBreak = t >= 22.6 && t < 24.0;
  const energy = isFinale
    ? 0.65
    : isIntro
      ? 0.42 + (t / 3.0) * 0.35
      : t >= 35.4 && t < 39.8
        ? 1.0
        : t >= 14.8 && t < 22.6
          ? 0.96
          : 0.86;

  // Punchy 4-on-the-floor kick
  if (!isFinale && !isBreak && (!isIntro || inBar === 0)) {
    addKick(t, 0.56 * (0.65 + 0.35 * energy), inBar === 0 ? 155 : 125);
  }
  if (isFinale && b === Math.round(41.6 / BEAT)) {
    addKick(41.6, 0.72, 165);
  }

  // Rolling sidechained bass (eighth notes)
  if (!isFinale && !isBreak) {
    for (let e = 0; e < 2; e++) {
      const et = t + e * (BEAT * 0.5);
      const oct = e === 1 && (t >= 14.8 || t >= 32.0) ? 2.0 : 1.0;
      const f = root * oct;
      addStereo(et, BEAT * 0.48, (lt) => {
        const sc = e === 0 ? Math.min(1, 0.25 + lt * 14) : 1.0;
        const env = Math.exp(-lt * 6.0) * sc * 0.26 * energy;
        const saw = ((lt * f) % 1) * 2 - 1;
        const saw2 = ((lt * f * 1.005) % 1) * 2 - 1;
        const sub = Math.sin(TWO_PI * f * lt);
        const l = Math.tanh((sub * 0.72 + saw * 0.28) * 1.7) * env;
        const r = Math.tanh((sub * 0.72 + saw2 * 0.28) * 1.7) * env;
        return [l, r];
      });
    }
  }

  // Lush detuned stereo pad on every bar
  if (inBar === 0 || (isFinale && Math.abs(t - 41.6) < 0.5)) {
    const pdur = isFinale ? 3.5 : BEAT * 4.15;
    addStereo(t, pdur, (lt) => {
      const env = Math.sin(Math.PI * Math.min(1, lt / pdur)) ** 0.7 * (isFinale ? 0.14 : 0.085);
      const sc = isFinale ? 1.0 : 0.48 + 0.52 * Math.min(1, ((lt % BEAT) / BEAT) * 2.5);
      let sl = 0, sr = 0;
      for (let k = 0; k < chord.length; k++) {
        const f = chord[k];
        const det = 1 + (k % 2 ? 0.0032 : -0.0028);
        sl += Math.sin(TWO_PI * f * lt) + 0.22 * Math.sin(TWO_PI * f * 2 * lt);
        sr += Math.sin(TWO_PI * f * det * lt) + 0.22 * Math.sin(TWO_PI * f * 2 * det * lt);
      }
      return [sl * env * sc * 0.28, sr * env * sc * 0.28];
    });
  }

  // Crisp clap/snare on 2 and 4
  if (!isIntro && !isFinale && !isBreak && (inBar === 1 || inBar === 3)) {
    addNoiseHit(t, 0.19, 0.22 * energy, 0, 22, 0.75);
    addNoiseHit(t + 0.011, 0.16, 0.14 * energy, 0.18, 28, 0.85);
    addStereo(t, 0.09, (lt) => {
      const v = Math.sin(TWO_PI * (190 * Math.exp(-lt * 16) + 120) * lt) * Math.exp(-lt * 34) * 0.18 * energy;
      return [v, v];
    });
  }

  // Metallic offbeat hats & 16th groove in high-energy sections
  if (!isIntro && !isFinale) {
    addNoiseHit(t + BEAT * 0.5, 0.065, 0.085 * energy, inBar % 2 ? 0.35 : -0.35, 58, 0.94);
    if (t >= 10.8 && t < 39.8) {
      addNoiseHit(t + BEAT * 0.25, 0.032, 0.036 * energy, -0.45, 95, 0.96);
      addNoiseHit(t + BEAT * 0.75, 0.032, 0.044 * energy, 0.45, 90, 0.96);
    }
  }

  // Shimmering stereo synth arpeggio (16th notes)
  if (t >= 3.0 && t < 41.6 && !isBreak) {
    for (let s = 0; s < 4; s++) {
      const st = t + s * (BEAT * 0.25);
      const ratio = ARP_RATIOS[(b * 4 + s) % ARP_RATIOS.length];
      const f = chord[0] * 2 * ratio;
      const pan = Math.sin((b * 4 + s) * 0.85) * 0.58;
      const gL = Math.sqrt(0.5 * (1 - pan));
      const gR = Math.sqrt(0.5 * (1 + pan));
      const arpGain = (t >= 14.8 && t < 22.6) || t >= 35.4 ? 0.082 : 0.056;
      addStereo(st, BEAT * 0.28, (lt) => {
        const env = Math.min(1, lt * 350) * Math.exp(-lt * 13.5);
        const tri = Math.sin(TWO_PI * f * lt) * 0.78 + Math.sin(TWO_PI * f * 2 * lt) * 0.22;
        return [tri * env * arpGain * gL, tri * env * arpGain * gR];
      });
    }
  }
}

// Cinematic risers & sub-impact booms on every act cut
for (const c of CUTS) {
  if (c > 0.2) {
    const rdur = 0.52;
    const s0 = Math.max(0, Math.floor((c - rdur) * SR));
    const s1 = Math.min(N, Math.floor(c * SR));
    for (let i = s0; i < s1; i++) {
      const p = (i - s0) / (s1 - s0);
      const curve = p * p * p;
      const raw = noiseBuf[i % noiseBuf.length];
      lpNL += (0.04 + 0.55 * p) * (raw - lpNL);
      const sweep = Math.sin(TWO_PI * (140 + p * p * 780) * (i / SR)) * 0.05;
      const v = (lpNL * 0.34 + sweep) * curve;
      left[i] += v * (0.9 + 0.1 * Math.sin(p * 12));
      right[i] += v * (0.9 + 0.1 * Math.cos(p * 12));
    }
  }
  // Sub impact boom
  addStereo(c, 0.85, (lt) => {
    const freq = 35.0 + 92.0 * Math.exp(-lt * 11.0);
    const sub = Math.sin(TWO_PI * freq * lt) * Math.exp(-lt * 4.4) * 0.42;
    const snap = lt < 0.045 ? noiseBuf[Math.floor(lt * SR) % noiseBuf.length] * Math.exp(-lt * 65) * 0.16 : 0;
    return [sub + snap, sub + snap];
  });
}

// Crisp subtle UI whoosh/click accents on internal sub-beats
for (const h of SUB_HITS) {
  addNoiseHit(h - 0.16, 0.18, 0.09, Math.sin(h) * 0.3, 18, 0.82);
  addStereo(h, 0.24, (lt) => {
    const v = Math.sin(TWO_PI * (82 + 95 * Math.exp(-lt * 20)) * lt) * Math.exp(-lt * 14) * 0.16;
    return [v, v];
  });
}

// Triumphant shimmering finale chord @ 41.6s
[220.0, 261.63, 329.63, 440.0, 523.25, 659.25].forEach((freq, idx) => {
  addStereo(41.6 + idx * 0.055, 3.3, (lt) => {
    const env = Math.min(1, lt * 65) * Math.exp(-lt * 1.15) * 0.105;
    const pan = (idx % 2 === 0 ? -1 : 1) * (0.18 + idx * 0.06);
    const l = Math.sin(TWO_PI * freq * lt) + 0.18 * Math.sin(TWO_PI * freq * 2.002 * lt);
    const r = Math.sin(TWO_PI * freq * 1.002 * lt) + 0.18 * Math.sin(TWO_PI * freq * 1.998 * lt);
    return [l * env * Math.sqrt(0.5 * (1 - pan)), r * env * Math.sqrt(0.5 * (1 + pan))];
  });
});

// Master gentle warmth LP + tanh limiter + clean fade in/out
const fadeIn = Math.floor(SR * 0.04);
const fadeOut = Math.floor(SR * 1.35);
const pcm = Buffer.alloc(44 + N * 4);

// WAV header
pcm.write('RIFF', 0);
pcm.writeUInt32LE(36 + N * 4, 4);
pcm.write('WAVE', 8);
pcm.write('fmt ', 12);
pcm.writeUInt32LE(16, 16);
pcm.writeUInt16LE(1, 20);
pcm.writeUInt16LE(2, 22);
pcm.writeUInt32LE(SR, 24);
pcm.writeUInt32LE(SR * 4, 28);
pcm.writeUInt16LE(4, 32);
pcm.writeUInt16LE(16, 34);
pcm.write('data', 36);
pcm.writeUInt32LE(N * 4, 40);

for (let i = 0; i < N; i++) {
  lpL += 0.72 * (left[i] - lpL);
  lpR += 0.72 * (right[i] - lpR);
  let fade = 1.0;
  if (i < fadeIn) fade = i / fadeIn;
  else if (i > N - fadeOut) fade = (N - i) / fadeOut;
  const sl = Math.tanh(lpL * 1.28) * 0.91 * fade;
  const sr = Math.tanh(lpR * 1.28) * 0.91 * fade;
  pcm.writeInt16LE(Math.max(-32767, Math.min(32767, Math.round(sl * 32767))), 44 + i * 4);
  pcm.writeInt16LE(Math.max(-32767, Math.min(32767, Math.round(sr * 32767))), 44 + i * 4 + 2);
}

fs.writeFileSync(OUT, pcm);
console.log(`Wrote ${OUT} (${DUR}s @ ${SR}Hz stereo, ${(pcm.length / 1024 / 1024).toFixed(2)} MiB)`);
