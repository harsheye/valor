export const COLORS = {
  bg: '#050507',
  bgElevated: '#0d0d11',
  card: 'rgba(18, 18, 22, 0.86)',
  cardBorder: 'rgba(255, 255, 255, 0.1)',
  crimson: '#e81420',
  crimsonBright: '#ff2b3a',
  white: '#ffffff',
  text: '#f5f6f8',
  textMuted: '#a3a8b5',
  textDim: '#6f7482',
  green: '#22c55e',
  blue: '#3b82f6',
  amber: '#f59e0b',
};

export const FONT_SANS =
  '-apple-system, BlinkMacSystemFont, "SF Pro Display", "Segoe UI", Roboto, Helvetica, Arial, sans-serif';

export const FONT_MONO =
  '"SF Mono", ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace';

// Exact 138 BPM beat pulse helper (0 -> 1 punch on each beat!)
export const FPS = 60;
export const BPM = 138;
export const BEAT_SEC = 60 / BPM; // ~0.4348s
export const beatPulse = (frame: number, fps = FPS) => {
  const t = frame / fps;
  const phase = (t % BEAT_SEC) / BEAT_SEC;
  return Math.exp(-phase * 6.8);
};

export const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
export const easeOutCubic = (t: number) => 1 - Math.pow(1 - clamp01(t), 3);
export const easeInOutCubic = (t: number) => {
  const x = clamp01(t);
  return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
};
