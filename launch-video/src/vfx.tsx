import React from 'react';
import {
  AbsoluteFill,
  Img,
  OffthreadVideo,
  Sequence,
  spring,
  staticFile,
  useCurrentFrame,
} from 'remotion';

export const FPS = 60;
export const BPM = 132;
export const BEAT_F = (FPS * 60) / BPM; // 27.2727 frames

export const asset = (s: string) => staticFile('board45/' + s);
export const rootAsset = (s: string) => staticFile(s);

export const C = {
  bg: '#04040a',
  red: '#ff344b',
  redDeep: '#e50914',
  redGlow: '#ff5268',
  purple: '#9d6dff',
  cyan: '#4ce8ff',
  green: '#30d158',
  amber: '#ffbe4a',
  white: '#f8f9fc',
  muted: '#b4b8c8',
  dim: '#7a8094',
  border: 'rgba(255,255,255,0.16)',
};

export const clamp = (v: number, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));
export const smooth = (f: number, d = 18) => {
  const u = clamp(f / Math.max(1, d));
  return u * u * (3 - 2 * u);
};
export const easeOutExpo = (f: number, d = 24) => {
  const u = clamp(f / Math.max(1, d));
  return u >= 1 ? 1 : 1 - Math.pow(2, -10 * u);
};
export const easeOutCubic = (f: number, d = 20) => {
  const u = clamp(f / Math.max(1, d));
  return 1 - Math.pow(1 - u, 3);
};
export const pop = (f: number, damping = 16, stiffness = 230, mass = 0.72) =>
  spring({ fps: FPS, frame: Math.max(0, f), config: { damping, stiffness, mass } });

export const beatPulse = (frame: number) => {
  const phase = (frame % BEAT_F) / BEAT_F;
  return Math.exp(-phase * 5.8);
};

export const pos = (left: number, top: number): React.CSSProperties => ({
  position: 'absolute',
  left,
  top,
});

/* ── Atmospheric volumetric backdrop + drifting aurora + bokeh + grain ─── */
export const CinemaBackdrop: React.FC<{
  primary: string;
  secondary?: string;
  globalFrame: number;
  fadeOut?: number;
}> = ({ primary, secondary = '#1e1038', globalFrame, fadeOut = 1 }) => {
  const kick = beatPulse(globalFrame);
  const t = globalFrame / FPS;
  const x1 = 48 + Math.sin(t * 0.55) * 16;
  const y1 = 44 + Math.cos(t * 0.42) * 12;
  const x2 = 18 + Math.cos(t * 0.37) * 12;
  const y2 = 22 + Math.sin(t * 0.48) * 12;
  const x3 = 82 + Math.sin(t * 0.44 + 1.4) * 10;
  const y3 = 78 + Math.cos(t * 0.39) * 10;

  return (
    <AbsoluteFill style={{ background: C.bg, overflow: 'hidden', opacity: fadeOut }}>
      {/* Volumetric ambient glow orbs */}
      <div
        style={{
          position: 'absolute',
          inset: -180,
          background: `
            radial-gradient(ellipse 68% 66% at ${x1}% ${y1}%, ${primary}${Math.round((0.58 + kick * 0.2) * 255).toString(16).padStart(2, '0')}, transparent 68%),
            radial-gradient(circle 640px at ${x2}% ${y2}%, ${secondary}${Math.round((0.42 + kick * 0.14) * 255).toString(16).padStart(2, '0')}, transparent 65%),
            radial-gradient(circle 520px at ${x3}% ${y3}%, ${primary}55, transparent 68%)
          `,
        }}
      />

      {/* Subtle drifting perspective light grid near floor */}
      <div
        style={{
          position: 'absolute',
          left: -200,
          right: -200,
          bottom: -260,
          height: 540,
          backgroundImage:
            'linear-gradient(rgba(255,255,255,0.032) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.032) 1px, transparent 1px)',
          backgroundSize: '72px 72px',
          backgroundPosition: `0 ${(globalFrame * 0.9) % 72}px`,
          transform: 'perspective(520px) rotateX(68deg)',
          maskImage: 'linear-gradient(to top, rgba(0,0,0,0.9), transparent 88%)',
          WebkitMaskImage: 'linear-gradient(to top, rgba(0,0,0,0.9), transparent 88%)',
          opacity: 0.72 + kick * 0.25,
        }}
      />

      {/* Floating dust bokeh particles */}
      <svg
        width={1920}
        height={1080}
        style={{ position: 'absolute', inset: 0, pointerEvents: 'none', opacity: 0.65 }}
      >
        {Array.from({ length: 24 }, (_, idx) => {
          const seed = (idx * 97.3 + 17) % 100;
          const speed = 0.28 + (idx % 5) * 0.11;
          const px = ((seed * 19.2 + Math.sin(t * 0.4 + idx) * 44) % 1920 + 1920) % 1920;
          const py = ((idx * 53 - globalFrame * speed) % 1120 + 1120) % 1120 - 20;
          const r = 1.4 + (idx % 4) * 1.15;
          const a = (0.16 + 0.18 * Math.sin(t * 1.9 + idx * 1.7)) * (0.85 + kick * 0.35);
          const col = idx % 5 === 0 ? C.cyan : idx % 3 === 0 ? '#ffd0d6' : '#ffffff';
          return <circle key={idx} cx={px} cy={py} r={r} fill={col} opacity={a} />;
        })}
      </svg>

      {/* Deep cinema vignette */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          background:
            'radial-gradient(ellipse 90% 84% at 50% 48%, transparent 38%, rgba(2,2,6,0.78) 100%)',
          pointerEvents: 'none',
        }}
      />

      {/* Fast tileable subtle animated 35mm film grain */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          backgroundImage: `url("${asset('grain.png')}")`,
          backgroundRepeat: 'repeat',
          backgroundPosition: `${(globalFrame * 73) % 256}px ${(globalFrame * 137) % 256}px`,
          pointerEvents: 'none',
          opacity: 0.2,
        }}
      />
    </AbsoluteFill>
  );
};

/* ── Anamorphic horizontal flare flash on impact cuts ──────────────────── */
export const ImpactFlare: React.FC<{ t: number; color?: string; y?: number; strength?: number }> = ({
  t,
  color = '#ff3d55',
  y = 540,
  strength = 0.85,
}) => {
  const op = Math.max(0, 1 - t / 18) * strength;
  if (op <= 0.005) return null;
  const w = 1920 * (0.65 + easeOutExpo(t, 16) * 0.9);
  return (
    <div style={{ position: 'absolute', inset: 0, pointerEvents: 'none', zIndex: 80 }}>
      <div
        style={{
          position: 'absolute',
          left: (1920 - w) / 2,
          top: y - 3,
          width: w,
          height: 6,
          background: `linear-gradient(90deg, transparent, ${color}, #ffffff, ${color}, transparent)`,
          boxShadow: `0 0 42px ${color}, 0 0 90px ${color}88`,
          opacity: op,
          borderRadius: 99,
        }}
      />
      <div
        style={{
          position: 'absolute',
          inset: 0,
          background: `radial-gradient(circle 680px at 50% ${y}px, ${color}44, transparent 70%)`,
          opacity: op * 0.72,
        }}
      />
    </div>
  );
};

/* ── Kinetic masked header with eyebrow pill & glowing period ──────────── */
export const HeroTitle: React.FC<{
  kicker?: string;
  text: string;
  accent?: string;
  t: number;
  top?: number;
  size?: number;
  sub?: string;
  align?: 'center' | 'left';
  left?: number;
}> = ({
  kicker,
  text,
  accent = C.red,
  t,
  top = 56,
  size = 86,
  sub,
  align = 'center',
  left = 96,
}) => {
  const words = text.split(' ');
  const kOp = smooth(t, 9);
  const kY = (1 - easeOutCubic(t, 13)) * 18;
  return (
    <div
      style={{
        position: 'absolute',
        left: align === 'left' ? left : 64,
        right: align === 'left' ? 'auto' : 64,
        top,
        textAlign: align,
        zIndex: 40,
        pointerEvents: 'none',
      }}
    >
      {kicker && (
        <div
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            gap: 10,
            padding: '7px 16px',
            borderRadius: 999,
            background: `${accent}22`,
            border: `1px solid ${accent}66`,
            boxShadow: `0 0 24px ${accent}33`,
            fontSize: 16,
            fontWeight: 700,
            letterSpacing: '0.16em',
            textTransform: 'uppercase',
            color: '#fff',
            marginBottom: 14,
            opacity: kOp,
            transform: `translateY(${kY}px)`,
          }}
        >
          <span
            style={{
              width: 8,
              height: 8,
              borderRadius: 99,
              background: accent,
              boxShadow: `0 0 12px ${accent}`,
            }}
          />
          {kicker}
        </div>
      )}
      <div
        style={{
          fontSize: size,
          fontWeight: 800,
          letterSpacing: '-0.048em',
          lineHeight: 1.03,
          color: '#fff',
          textShadow: '0 10px 42px rgba(0,0,0,0.75)',
        }}
      >
        {words.map((word, idx) => {
          const wt = t - idx * 3;
          const u = easeOutExpo(wt, 16);
          const isLast = idx === words.length - 1;
          const hasDot = isLast && word.endsWith('.');
          return (
            <span
              key={idx}
              style={{
                display: 'inline-block',
                overflow: 'hidden',
                verticalAlign: 'top',
                marginRight: isLast ? 0 : '0.24em',
                paddingBottom: 6,
              }}
            >
              <span
                style={{
                  display: 'inline-block',
                  transform: `translateY(${(1 - u) * 108}%) rotate(${(1 - u) * 3}deg)`,
                  opacity: smooth(wt, 5),
                }}
              >
                {hasDot ? (
                  <>
                    {word.slice(0, -1)}
                    <span style={{ color: accent, textShadow: `0 0 26px ${accent}` }}>.</span>
                  </>
                ) : (
                  word
                )}
              </span>
            </span>
          );
        })}
      </div>
      {sub && (
        <div
          style={{
            marginTop: 12,
            fontSize: 27,
            fontWeight: 500,
            color: C.muted,
            letterSpacing: '-0.015em',
            opacity: smooth(t - 8, 12),
            transform: `translateY(${(1 - easeOutCubic(t - 8, 14)) * 16}px)`,
          }}
        >
          {sub}
        </div>
      )}
    </div>
  );
};

/* ── 3D Perspective glass showcase frame with specular sheen sweep ─────── */
export const Stage3D: React.FC<{
  children: React.ReactNode;
  x: number;
  y: number;
  w: number;
  h: number;
  t: number;
  rx?: number;
  ry?: number;
  rz?: number;
  glow?: string;
  radius?: number;
  sheenDelay?: number;
  floatAmp?: number;
  scaleFrom?: number;
  enterDir?: 'up' | 'left' | 'right' | 'zoom';
}> = ({
  children,
  x,
  y,
  w,
  h,
  t,
  rx = 4,
  ry = -4,
  rz = 0,
  glow = C.red,
  radius = 24,
  sheenDelay = 6,
  floatAmp = 5,
  scaleFrom = 0.91,
  enterDir = 'up',
}) => {
  const p = pop(t, 16, 200, 0.78);
  const drift = Math.sin(t * 0.042);
  const curRx = rx * (1 - p * 0.55) + Math.cos(t * 0.036) * 1.4;
  const curRy = ry * (1 - p * 0.55) + drift * 2.1;
  const dx = enterDir === 'left' ? -150 * (1 - p) : enterDir === 'right' ? 150 * (1 - p) : 0;
  const dy = (enterDir === 'up' ? 86 * (1 - p) : 0) + Math.sin(t * 0.05) * floatAmp;
  const sc = scaleFrom + (1 - scaleFrom) * p;
  const sheenP = clamp((t - sheenDelay) / 36);
  const sheenX = -40 + sheenP * 180;

  return (
    <div
      style={{
        ...pos(x, y),
        width: w,
        height: h,
        perspective: 1800,
        opacity: smooth(t, 6),
        transform: `translate(${dx}px, ${dy}px) scale(${sc})`,
      }}
    >
      {/* Ambient floor shadow glow */}
      <div
        style={{
          position: 'absolute',
          left: '8%',
          right: '8%',
          bottom: -26,
          height: 52,
          borderRadius: 999,
          background: glow,
          filter: 'blur(38px)',
          opacity: 0.38,
        }}
      />
      <div
        style={{
          position: 'relative',
          width: '100%',
          height: '100%',
          borderRadius: radius,
          overflow: 'hidden',
          transform: `rotateX(${curRx}deg) rotateY(${curRy}deg) rotateZ(${rz}deg)`,
          transformStyle: 'preserve-3d',
          border: '1.5px solid rgba(255,255,255,0.22)',
          boxShadow: `0 0 0 1px rgba(255,255,255,0.06), 0 0 60px ${glow}28, 0 38px 90px rgba(0,0,0,0.72)`,
          background: '#090910',
        }}
      >
        {children}

        {/* Specular diagonal sheen sweep */}
        {sheenP > 0 && sheenP < 1 && (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              pointerEvents: 'none',
              background: `linear-gradient(112deg, transparent ${sheenX - 18}%, rgba(255,255,255,0.18) ${sheenX}%, transparent ${sheenX + 18}%)`,
            }}
          />
        )}

        {/* Crisp glass top-edge rim light */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            top: 0,
            height: 2,
            background: `linear-gradient(90deg, transparent, rgba(255,255,255,0.48) 30%, ${glow}cc 50%, rgba(255,255,255,0.48) 70%, transparent)`,
            pointerEvents: 'none',
          }}
        />
      </div>
    </div>
  );
};

/* ── Cropped high-res screenshot inside Stage3D ────────────────────────── */
export const CropPhoto: React.FC<{
  src: string;
  l: number;
  top: number;
  z: number;
  filter?: string;
}> = ({ src, l, top, z, filter }) => (
  <Img
    src={asset(src + '.png')}
    style={{
      position: 'absolute',
      left: -l * z,
      top: -top * z,
      width: 1280 * z,
      maxWidth: 'none',
      filter,
    }}
  />
);

/* ── Video clip helper with safe duration / looping ────────────────────── */
export const CropVideo: React.FC<{
  src: string;
  from: number;
  seek?: number;
  rate?: number;
  l?: number;
  top?: number;
  z?: number;
  w?: number;
  h?: number;
  filter?: string;
}> = ({ src, from, seek = 0, rate = 1, l = 0, top = 0, z = 1, w, h, filter }) => (
  <Sequence layout="none" from={from}>
    <OffthreadVideo
      muted
      src={asset(src + '.mp4')}
      startFrom={Math.round(seek * FPS)}
      playbackRate={rate}
      style={{
        position: 'absolute',
        left: -l * z,
        top: -top * z,
        width: w ?? 1280 * z,
        height: h,
        objectFit: h ? 'cover' : undefined,
        maxWidth: 'none',
        filter,
      }}
    />
  </Sequence>
);

/* ── Glowing focus reticle / highlight ring ────────────────────────────── */
export const FocusRing: React.FC<{
  x: number;
  y: number;
  w: number;
  h: number;
  t: number;
  color?: string;
  radius?: number;
}> = ({ x, y, w, h, t, color = C.red, radius = 16 }) => {
  const op = smooth(t, 7);
  if (op <= 0.01) return null;
  const s = 1.08 - 0.08 * pop(t);
  return (
    <div
      style={{
        ...pos(x, y),
        width: w,
        height: h,
        borderRadius: radius,
        border: `3.5px solid ${color}`,
        boxShadow: `0 0 34px ${color}88, inset 0 0 24px ${color}28`,
        opacity: op,
        transform: `scale(${s})`,
        pointerEvents: 'none',
        zIndex: 55,
      }}
    />
  );
};

/* ── Glass floating badge pill ─────────────────────────────────────────── */
export const GlassChip: React.FC<{
  x: number;
  y: number;
  label: string;
  value?: string;
  color?: string;
  t?: number;
  icon?: React.ReactNode;
}> = ({ x, y, label, value, color = C.red, t = 20, icon }) => {
  const p = pop(t, 15, 240);
  return (
    <div
      style={{
        ...pos(x, y),
        display: 'inline-flex',
        alignItems: 'center',
        gap: 10,
        padding: '10px 18px',
        borderRadius: 14,
        background: 'rgba(13, 14, 22, 0.86)',
        border: `1px solid ${color}66`,
        boxShadow: `0 12px 32px rgba(0,0,0,0.6), 0 0 24px ${color}22`,
        backdropFilter: 'blur(14px)',
        opacity: smooth(t, 6),
        transform: `translateY(${(1 - p) * 26}px) scale(${0.92 + 0.08 * p})`,
        zIndex: 50,
      }}
    >
      {icon ?? (
        <span
          style={{
            width: 9,
            height: 9,
            borderRadius: 99,
            background: color,
            boxShadow: `0 0 12px ${color}`,
          }}
        />
      )}
      <span style={{ fontSize: 18, fontWeight: 650, color: '#fff', whiteSpace: 'nowrap' }}>{label}</span>
      {value && (
        <span style={{ fontSize: 16, fontWeight: 700, color, whiteSpace: 'nowrap' }}>{value}</span>
      )}
    </div>
  );
};

/* ── Smooth cursor with click shockwave ────────────────────────────────── */
export const CursorFX: React.FC<{ x: number; y: number; clickT: number; color?: string }> = ({
  x,
  y,
  clickT,
  color = C.red,
}) => (
  <div
    style={{
      ...pos(x, y),
      zIndex: 90,
      pointerEvents: 'none',
      transform: `scale(${1 - 0.16 * Math.exp(-(clickT * clickT) / 22)})`,
    }}
  >
    {clickT >= 0 && clickT < 26 && (
      <div
        style={{
          ...pos(-52, -52),
          width: 104,
          height: 104,
          borderRadius: 999,
          border: `4px solid ${color}`,
          boxShadow: `0 0 26px ${color}`,
          opacity: 1 - smooth(clickT, 24),
          transform: `scale(${0.2 + smooth(clickT, 24) * 1.15})`,
        }}
      />
    )}
    <svg width="46" height="54" style={{ filter: 'drop-shadow(0 6px 12px rgba(0,0,0,0.75))' }}>
      <path
        d="M3 3L8 46 18 35 27 51 36 46 27 30 43 28Z"
        fill="#fff"
        stroke="#101018"
        strokeWidth="2.8"
        strokeLinejoin="round"
      />
    </svg>
  </div>
);

/* ── Valor logo with ambient crimson bloom ─────────────────────────────── */
export const ValorLogo: React.FC<{ size: number; glow?: number }> = ({ size, glow = 0.55 }) => (
  <div style={{ position: 'relative', width: size, height: size }}>
    <div
      style={{
        position: 'absolute',
        inset: -size * 0.25,
        borderRadius: '50%',
        background: `radial-gradient(circle, rgba(255,44,68,${glow}), transparent 66%)`,
        filter: 'blur(18px)',
      }}
    />
    <Img
      src={rootAsset('valor.png')}
      style={{
        position: 'relative',
        width: size,
        height: size,
        borderRadius: size * 0.23,
        boxShadow: '0 22px 68px rgba(0,0,0,0.72), 0 0 0 1.5px rgba(255,255,255,0.18)',
      }}
    />
  </div>
);

/* ── Thin laser sweep line for scanning/morph transitions ──────────────── */
export const ScanBeam: React.FC<{ x: number; y: number; w: number; h: number; p: number; color?: string }> = ({
  x,
  y,
  w,
  h,
  p,
  color = C.purple,
}) => {
  if (p <= 0 || p >= 1) return null;
  const beamX = x + w * p;
  return (
    <div
      style={{
        ...pos(beamX - 2, y),
        width: 4,
        height: h,
        background: `linear-gradient(180deg, transparent, ${color}, #fff, ${color}, transparent)`,
        boxShadow: `0 0 32px ${color}, 0 0 70px ${color}99`,
        zIndex: 65,
        pointerEvents: 'none',
      }}
    />
  );
};
