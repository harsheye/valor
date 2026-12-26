import React from 'react';
import { AbsoluteFill, Img, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig } from 'remotion';
import { COLORS, FONT_MONO, FONT_SANS, beatPulse, easeInOutCubic, easeOutCubic } from '../theme';

// Shared ultra-sharp editorial headline overlay
const BeatTitle: React.FC<{
  title: string;
  sub?: string;
  align?: 'center' | 'left';
  top?: number;
  bottom?: number;
  size?: number;
}> = ({ title, sub, align = 'center', top, bottom, size = 56 }) => {
  const frame = useCurrentFrame();
  const op = interpolate(frame, [0, 10], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const y = interpolate(frame, [0, 16], [20, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic });
  return (
    <div
      style={{
        position: 'absolute',
        left: align === 'left' ? 88 : 64,
        right: align === 'left' ? 'auto' : 64,
        top,
        bottom,
        textAlign: align,
        opacity: op,
        transform: `translateY(${y}px)`,
        fontFamily: FONT_SANS,
        zIndex: 20,
      }}
    >
      {sub && (
        <div style={{ fontFamily: FONT_MONO, fontSize: 13, letterSpacing: '2.6px', color: COLORS.crimsonBright, textTransform: 'uppercase', marginBottom: 8 }}>
          {sub}
        </div>
      )}
      <div
        style={{
          fontSize: size,
          fontWeight: 600,
          color: '#fff',
          letterSpacing: '-1.4px',
          lineHeight: 1.08,
          textShadow: '0 8px 32px rgba(0,0,0,0.85)',
        }}
      >
        {title}
      </div>
    </div>
  );
};

// Beat flash cut wrapper
const CutFlash: React.FC<{ strength?: number }> = ({ strength = 0.25 }) => {
  const frame = useCurrentFrame();
  const op = interpolate(frame, [0, 7], [strength, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  return <AbsoluteFill style={{ background: '#fff', opacity: op, pointerEvents: 'none', zIndex: 50 }} />;
};

/* ─────────────────────────────────────────────────────────
 * BEAT 01 (0–3s, 90f): VALOR logo reveal + rapid library montage
 * "Your media. Reimagined."
 * ───────────────────────────────────────────────────────── */
export const Beat01Open: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const kick = beatPulse(frame);
  const logoS = spring({ frame, fps, config: { damping: 12, stiffness: 150 } });

  // Rapid 12-frame (~0.4s) cinematic montage behind the logo reveal
  const montage = [
    'theme-netflix.png',
    'movie_scene_1.png',
    'poster_sci_fi.png',
    'movie_scene_2.png',
    'poster_noir.png',
    'theme-default.png',
  ];
  const imgIdx = Math.min(montage.length - 1, Math.floor(frame / 10));
  const showLogo = frame >= 36;

  return (
    <AbsoluteFill style={{ background: '#050507', fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <CutFlash strength={0.3} />
      <Img
        src={staticFile(montage[imgIdx])}
        style={{
          position: 'absolute',
          inset: 0,
          width: '100%',
          height: '100%',
          objectFit: 'cover',
          filter: showLogo ? 'brightness(0.28) blur(4px)' : 'brightness(0.75)',
          transform: `scale(${1.02 + (frame % 10) * 0.008})`,
        }}
      />
      <AbsoluteFill style={{ background: 'radial-gradient(circle, rgba(232,20,32,0.28), rgba(0,0,0,0.82) 72%)' }} />

      {showLogo ? (
        <AbsoluteFill style={{ alignItems: 'center', justifyContent: 'center', transform: `scale(${1 + kick * 0.02})` }}>
          <Img
            src={staticFile('valor.png')}
            style={{
              width: 146,
              height: 146,
              borderRadius: 30,
              boxShadow: '0 24px 80px rgba(0,0,0,0.85), 0 0 60px rgba(232,20,32,0.4)',
              transform: `scale(${interpolate(logoS, [0, 1], [0.75, 1])})`,
              marginBottom: 24,
            }}
          />
          <div style={{ fontSize: 108, fontWeight: 900, letterSpacing: '14px', paddingLeft: 14, color: '#fff', lineHeight: 1 }}>
            VALOR
          </div>
          <div style={{ marginTop: 18, fontSize: 34, fontWeight: 600, color: '#e2e8f0', letterSpacing: '-0.5px' }}>
            Your media. <span style={{ color: COLORS.crimsonBright }}>Reimagined.</span>
          </div>
        </AbsoluteFill>
      ) : (
        <AbsoluteFill style={{ alignItems: 'center', justifyContent: 'center' }}>
          <div style={{ fontSize: 78, fontWeight: 900, color: '#fff', letterSpacing: '-2.5px', textShadow: '0 10px 40px rgba(0,0,0,0.9)' }}>
            Your media. <span style={{ color: COLORS.crimsonBright }}>Reimagined.</span>
          </div>
        </AbsoluteFill>
      )}
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 02 (3–6s, 90f): This PC, local drives, network shares
 * "Everything. Connected."
 * ───────────────────────────────────────────────────────── */
export const Beat02Discovery: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const kick = beatPulse(frame);

  const sources = [
    { group: 'THIS PC', name: 'NVMe Media (D:)', meta: '4.0 TB • 1,428 videos', color: COLORS.crimsonBright },
    { group: 'THIS PC', name: '~/Movies & Series', meta: 'Local SSD • Auto-watch', color: COLORS.crimsonBright },
    { group: 'NETWORK', name: 'SMB / NAS Share', meta: '192.168.1.40 • Mounted', color: '#60a5fa' },
    { group: 'NETWORK', name: 'SFTP / WebDAV', meta: 'rclone remote profile', color: '#34d399' },
    { group: 'VALOR PEER', name: 'Living Room PC', meta: 'UDP :9473 • X25519', color: COLORS.amber },
    { group: 'EXTERNAL', name: 'Jellyfin / Plex', meta: 'Unified library sync', color: '#a78bfa' },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '80px 120px', justifyContent: 'center' }}>
      <CutFlash strength={0.18} />
      <BeatTitle sub="MEDIA DISCOVERY" title="Everything. Connected." top={72} />

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 22, marginTop: 120 }}>
        {sources.map((s, idx) => {
          const sp = spring({ frame: Math.max(0, frame - idx * 5), fps, config: { damping: 14, stiffness: 150 } });
          return (
            <div
              key={s.name}
              style={{
                padding: '28px 30px',
                borderRadius: 12,
                background: 'rgba(18,18,22,0.92)',
                border: `1px solid ${s.color}55`,
                boxShadow: `0 20px 55px rgba(0,0,0,0.65), 0 0 ${kick * 16}px ${s.color}22`,
                opacity: interpolate(sp, [0, 0.3], [0, 1], { extrapolateRight: 'clamp' }),
                transform: `translateY(${interpolate(sp, [0, 1], [34, 0])}px) scale(${interpolate(sp, [0, 1], [0.94, 1])})`,
              }}
            >
              <div style={{ fontFamily: FONT_MONO, fontSize: 12, letterSpacing: '2px', color: s.color, marginBottom: 10 }}>
                {s.group}
              </div>
              <div style={{ fontSize: 28, fontWeight: 800, color: '#fff', letterSpacing: '-0.6px' }}>{s.name}</div>
              <div style={{ fontSize: 16, color: COLORS.textMuted, marginTop: 6 }}>{s.meta}</div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 03 (6–9s, 90f): Background scanning & media recognition
 * "Discover more. Wait less."
 * ───────────────────────────────────────────────────────── */
export const Beat03Scanning: React.FC = () => {
  const frame = useCurrentFrame();
  const count = Math.round(interpolate(frame, [6, 78], [142, 20480], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic }));
  const pct = interpolate(frame, [6, 78], [8, 100], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic });

  const parsed = [
    { raw: 'Vigilante.S01E08.2160p.HDR10.WEB-DL.mkv', clean: 'Vigilante · S01 E08', badge: '4K HDR10' },
    { raw: 'Coastline.2026.UHD.BluRay.x265.10bit.mkv', clean: 'Coastline (2026)', badge: '10-BIT' },
    { raw: 'Alpine.Horizon.Doc.2160p.Atmos.mkv', clean: 'Alpine Horizon', badge: 'ATMOS' },
    { raw: 'Night.Alley.S02E03.1080p.FLAC.mkv', clean: 'Night Alley · S02 E03', badge: 'FLAC' },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '80px 130px', justifyContent: 'center' }}>
      <CutFlash strength={0.18} />
      <BeatTitle sub="BACKGROUND SCANNING" title="Discover more. Wait less." top={68} />

      <div
        style={{
          marginTop: 120,
          padding: 40,
          borderRadius: 14,
          background: 'rgba(16,16,20,0.95)',
          border: '1px solid rgba(255,255,255,0.12)',
          boxShadow: '0 34px 90px rgba(0,0,0,0.75)',
        }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'baseline', marginBottom: 18 }}>
          <div style={{ fontSize: 22, fontWeight: 700, color: '#fff' }}>
            BLAKE3 Fingerprinting <span style={{ color: COLORS.crimsonBright, fontFamily: FONT_MONO }}>• ~1,000 files/sec</span>
          </div>
          <div style={{ fontFamily: FONT_MONO, fontSize: 38, fontWeight: 800, color: '#fff' }}>
            {count.toLocaleString()} <span style={{ fontSize: 18, color: COLORS.textMuted }}>files</span>
          </div>
        </div>
        <div style={{ height: 8, background: 'rgba(255,255,255,0.12)', borderRadius: 4, overflow: 'hidden', marginBottom: 30 }}>
          <div style={{ width: `${pct}%`, height: '100%', background: `linear-gradient(90deg, ${COLORS.crimson}, #ff4d57)`, boxShadow: '0 0 22px rgba(232,20,32,0.85)' }} />
        </div>

        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {parsed.map((row, idx) => {
            const op = interpolate(frame, [10 + idx * 12, 22 + idx * 12], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
            return (
              <div
                key={row.raw}
                style={{
                  display: 'grid',
                  gridTemplateColumns: '1.2fr 40px 0.8fr 120px',
                  alignItems: 'center',
                  padding: '14px 20px',
                  borderRadius: 8,
                  background: 'rgba(255,255,255,0.04)',
                  border: '1px solid rgba(255,255,255,0.08)',
                  opacity: op,
                }}
              >
                <span style={{ fontFamily: FONT_MONO, fontSize: 16, color: COLORS.textMuted }}>{row.raw}</span>
                <span style={{ color: COLORS.crimsonBright, fontSize: 20, textAlign: 'center' }}>→</span>
                <span style={{ fontSize: 21, fontWeight: 700, color: '#fff' }}>{row.clean}</span>
                <span style={{ textAlign: 'right', fontFamily: FONT_MONO, fontSize: 13, color: '#4ade80', fontWeight: 700 }}>
                  {row.badge}
                </span>
              </div>
            );
          })}
        </div>
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 04 (9–12s, 90f): Posters & metadata automatically populate
 * "Your library comes alive."
 * ───────────────────────────────────────────────────────── */
export const Beat04Posters: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const cards = [
    { img: 'poster_sci_fi.png', title: 'Orbital Horizon', meta: '2026 • 4K HDR10 • 8.9' },
    { img: 'poster_noir.png', title: 'Night Alley', meta: '2025 • 10-BIT • 8.6' },
    { img: 'movie_scene_2.png', title: 'Coastline', meta: '2026 • 4K UHD • 9.1' },
    { img: 'movie_scene_1.png', title: 'Vigilante', meta: 'Series • S01 • 8.5' },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '80px 100px', justifyContent: 'center' }}>
      <CutFlash strength={0.18} />
      <BeatTitle sub="AUTO POSTERS & METADATA" title="Your library comes alive." top={68} />

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 26, marginTop: 120 }}>
        {cards.map((c, idx) => {
          const sp = spring({ frame: Math.max(0, frame - idx * 8), fps, config: { damping: 14, stiffness: 120 } });
          return (
            <div
              key={c.title}
              style={{
                borderRadius: 12,
                overflow: 'hidden',
                background: '#141418',
                border: '1px solid rgba(255,255,255,0.14)',
                boxShadow: '0 30px 75px rgba(0,0,0,0.8)',
                transform: `translateY(${interpolate(sp, [0, 1], [60, 0])}px) scale(${interpolate(sp, [0, 1], [0.9, 1])})`,
                opacity: interpolate(sp, [0, 0.25], [0, 1], { extrapolateRight: 'clamp' }),
              }}
            >
              <div style={{ height: 470, overflow: 'hidden', position: 'relative' }}>
                <Img src={staticFile(c.img)} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
              </div>
              <div style={{ padding: '18px 20px' }}>
                <div style={{ fontSize: 24, fontWeight: 800, color: '#fff' }}>{c.title}</div>
                <div style={{ fontFamily: FONT_MONO, fontSize: 13, color: COLORS.crimsonBright, marginTop: 4 }}>{c.meta}</div>
              </div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 05 (12–15s, 90f): New episode detection & download completion
 * "New episode. Ready to watch."
 * ───────────────────────────────────────────────────────── */
export const Beat05NewEpisode: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const pct = Math.min(100, interpolate(frame, [4, 48], [62, 100], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic }));
  const done = frame >= 48;
  const donePop = spring({ frame: Math.max(0, frame - 48), fps, config: { damping: 12, stiffness: 180 } });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, alignItems: 'center', justifyContent: 'center' }}>
      <CutFlash strength={done ? 0.22 : 0.16} />
      <Img src={staticFile('movie_scene_2.png')} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', filter: 'brightness(0.32) blur(8px)' }} />
      <BeatTitle sub="AUTOMATIC DETECTION" title="New episode. Ready to watch." top={84} />

      <div
        style={{
          position: 'relative',
          zIndex: 10,
          marginTop: 110,
          width: 1080,
          display: 'grid',
          gridTemplateColumns: '420px 1fr',
          gap: 36,
          padding: 32,
          borderRadius: 14,
          background: 'rgba(14,14,18,0.95)',
          border: `1px solid ${done ? 'rgba(34,197,94,0.65)' : 'rgba(255,255,255,0.14)'}`,
          boxShadow: '0 40px 100px rgba(0,0,0,0.85)',
          alignItems: 'center',
        }}
      >
        <div style={{ height: 250, borderRadius: 10, overflow: 'hidden', position: 'relative' }}>
          <Img src={staticFile('movie_scene_2.png')} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
        </div>
        <div>
          <div style={{ display: 'inline-block', padding: '6px 12px', borderRadius: 6, background: done ? 'rgba(34,197,94,0.2)' : 'rgba(232,20,32,0.2)', color: done ? '#4ade80' : COLORS.crimsonBright, fontFamily: FONT_MONO, fontSize: 13, fontWeight: 700, marginBottom: 14 }}>
            {done ? '✓ DOWNLOAD COMPLETE • INDEXED' : 'DOWNLOADING • 4K HDR10'}
          </div>
          <div style={{ fontSize: 42, fontWeight: 900, color: '#fff', letterSpacing: '-1.2px' }}>Vigilante · S01 E09</div>
          <div style={{ fontSize: 20, color: COLORS.textMuted, marginTop: 8 }}>“Coastline” — 53m · 2160p · 10-bit HEVC · Atmos</div>

          <div style={{ marginTop: 24, height: 10, background: 'rgba(255,255,255,0.14)', borderRadius: 6, overflow: 'hidden' }}>
            <div style={{ width: `${pct}%`, height: '100%', background: done ? '#22c55e' : COLORS.crimsonBright }} />
          </div>
          <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 14, alignItems: 'center' }}>
            <span style={{ fontFamily: FONT_MONO, fontSize: 16, color: '#fff' }}>{Math.round(pct)}%</span>
            {done && (
              <div style={{ padding: '12px 28px', borderRadius: 7, background: '#fff', color: '#000', fontSize: 18, fontWeight: 800, transform: `scale(${interpolate(donePop, [0, 1], [0.85, 1])})` }}>
                ▶ Play Now
              </div>
            )}
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 06 (15–18s, 90f): Cinematic media details & episode pages
 * "More than a filename."
 * ───────────────────────────────────────────────────────── */
export const Beat06Details: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = spring({ frame, fps, config: { damping: 16, stiffness: 120 } });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <CutFlash strength={0.18} />
      <Img
        src={staticFile('theme-netflix.png')}
        style={{
          position: 'absolute',
          inset: 0,
          width: '100%',
          height: '100%',
          objectFit: 'contain',
          background: '#000',
          transform: `scale(${interpolate(enter, [0, 1], [1.02, 1.0])})`,
        }}
      />
      <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(180deg, rgba(0,0,0,0.72) 0%, transparent 32%, transparent 65%, rgba(0,0,0,0.88) 100%)' }} />
      <BeatTitle sub="RICH MEDIA PAGES" title="More than a filename." top={62} />
      <div style={{ position: 'absolute', left: 0, right: 0, bottom: 52, display: 'flex', justifyContent: 'center', gap: 14 }}>
        {['POSTERS & ARTWORK', 'FULL SYNOPSIS', 'EPISODE GUIDES', 'RATINGS & CODECS', 'RESUME POINTS'].map((t) => (
          <div key={t} style={{ padding: '9px 18px', borderRadius: 6, background: 'rgba(14,14,18,0.86)', border: '1px solid rgba(255,255,255,0.16)', fontFamily: FONT_MONO, fontSize: 13, color: '#fff' }}>
            {t}
          </div>
        ))}
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 07 (18–22s, 120f): Full-screen cinematic playback — REAL Cinema player!
 * "Experience every pixel."
 * ───────────────────────────────────────────────────────── */
export const Beat07Playback: React.FC = () => {
  const frame = useCurrentFrame();
  const cut = easeInOutCubic(interpolate(frame, [54, 62], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }));
  const seek = interpolate(frame, [0, 120], [18, 42], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const skipHover = frame >= 36 && frame < 56;
  const skipOp = interpolate(frame, [16, 24], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }) *
                 interpolate(frame, [52, 58], [1, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });

  return (
    <AbsoluteFill style={{ background: '#000', fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <CutFlash strength={0.35} />
      <Img src={staticFile('movie_scene_1.png')} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', transform: `scale(${1 + frame * 0.0008})`, opacity: 1 - cut }} />
      <Img src={staticFile('movie_scene_2.png')} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', transform: `scale(${1 + Math.max(0, frame - 54) * 0.0009})`, opacity: cut }} />
      <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(180deg, rgba(0,0,0,0.75) 0%, transparent 20%, transparent 66%, rgba(0,0,0,0.92) 100%)' }} />

      <BeatTitle sub="FULL-SCREEN PLAYBACK" title="Experience every pixel." top={52} size={68} />

      {skipOp > 0.01 && (
        <div
          style={{
            position: 'absolute',
            right: 72,
            bottom: 168,
            width: 230,
            height: 70,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            background: skipHover ? '#fff' : 'rgba(0,0,0,0.82)',
            border: '2px solid #fff',
            color: skipHover ? '#000' : '#fff',
            fontSize: 26,
            fontWeight: 700,
            opacity: skipOp,
          }}
        >
          Skip Intro
        </div>
      )}

      {/* Exact Valor Cinema Seekbar & Transport */}
      <div style={{ position: 'absolute', left: 36, right: 36, bottom: 118, display: 'flex', alignItems: 'center', gap: 18 }}>
        <div style={{ flex: 1, height: 6, background: '#5a5a5a', position: 'relative' }}>
          <div style={{ width: `${seek}%`, height: '100%', background: COLORS.crimson }} />
          <div style={{ position: 'absolute', left: `${seek}%`, top: '50%', transform: 'translate(-50%,-50%)', width: 20, height: 20, borderRadius: '50%', background: COLORS.crimson }} />
        </div>
        <div style={{ fontFamily: FONT_MONO, fontSize: 20, color: '#fff' }}>21:14 / 53:04</div>
      </div>
      <div style={{ position: 'absolute', left: 36, right: 36, bottom: 32, height: 72, display: 'flex', justifyContent: 'space-between', alignItems: 'center', color: '#fff' }}>
        <div style={{ display: 'flex', gap: 30, fontFamily: FONT_MONO, fontSize: 24, fontWeight: 700 }}>
          <span>❚❚</span><span>↺10</span><span>10↻</span><span>VOL</span>
        </div>
        <div style={{ fontSize: 25, fontWeight: 600 }}>Vigilante <span style={{ color: '#b3b3b3', fontWeight: 400 }}>S01:E08</span></div>
        <div style={{ display: 'flex', gap: 26, fontFamily: FONT_MONO, fontSize: 16, color: '#e2e8f0' }}>
          <span>NEXT</span><span>EPISODES</span><span>SUBS</span><span>SPEED</span><span>FULL</span>
        </div>
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 08 (22–25s, 90f): 4K, HDR & 10-bit decoding split wipe
 * "See it as intended."
 * ───────────────────────────────────────────────────────── */
export const Beat08HdrSplit: React.FC = () => {
  const frame = useCurrentFrame();
  const wipe = easeInOutCubic(interpolate(frame, [10, 74], [0.15, 0.88], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }));

  return (
    <AbsoluteFill style={{ background: '#000', fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <CutFlash strength={0.2} />
      {/* Left / SDR Base */}
      <Img src={staticFile('movie_scene_2.png')} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', filter: 'saturate(0.45) contrast(0.84) brightness(0.82)' }} />
      {/* Right / Vivid 4K HDR 10-bit Reveal */}
      <div style={{ position: 'absolute', inset: 0, clipPath: `inset(0 0 0 ${wipe * 100}%)` }}>
        <Img src={staticFile('movie_scene_2.png')} style={{ width: '100%', height: '100%', objectFit: 'cover', filter: 'saturate(1.38) contrast(1.18) brightness(1.08)' }} />
      </div>
      {/* Glowing divider */}
      <div style={{ position: 'absolute', top: 0, bottom: 0, left: `${wipe * 100}%`, width: 4, background: '#fff', boxShadow: '0 0 28px rgba(232,20,32,0.9)' }} />

      <div style={{ position: 'absolute', left: 56, bottom: 60, padding: '10px 20px', background: 'rgba(0,0,0,0.72)', border: '1px solid rgba(255,255,255,0.2)', fontFamily: FONT_MONO, fontSize: 18, color: '#cbd5e1' }}>
        SDR 8-BIT
      </div>
      <div style={{ position: 'absolute', right: 56, bottom: 60, padding: '10px 20px', background: COLORS.crimson, fontFamily: FONT_MONO, fontSize: 18, color: '#fff', fontWeight: 700 }}>
        4K • HDR10 • 10-BIT • BT.2390
      </div>

      {/* Top scrim so the red kicker reads cleanly */}
      <div style={{ position: 'absolute', top: 0, left: 0, right: 0, height: 220, background: 'linear-gradient(180deg, rgba(0,0,0,0.72), transparent)', pointerEvents: 'none' }} />
      <BeatTitle sub="HARDWARE DECODING" title="See it as intended." top={60} />
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 09 (90f): Live color adjustments with unmistakable visible shifts
 * "Every frame. Your way."
 * ───────────────────────────────────────────────────────── */
export const Beat09ColorGrade: React.FC = () => {
  const frame = useCurrentFrame();
  // Distinct phases: 0-22 Flat/Muted -> 22-48 Vivid Pop -> 48-70 Warm Cinema -> 70-90 Balanced HDR
  const sat = interpolate(frame, [0, 22, 48, 70, 90], [0.18, 0.25, 2.05, 1.55, 1.38], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const con = interpolate(frame, [0, 22, 48, 70, 90], [0.76, 0.82, 1.42, 1.28, 1.18], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const bri = interpolate(frame, [0, 22, 48, 70, 90], [0.74, 0.8, 1.2, 1.1, 1.06], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const sep = interpolate(frame, [0, 22, 48, 70, 90], [0.0, 0.0, 0.0, 0.42, 0.14], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const hue = interpolate(frame, [0, 22, 48, 70, 90], [-22, -16, 12, -10, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const warmTint = interpolate(frame, [0, 48, 70, 90], [0.0, 0.0, 0.22, 0.06], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const coolTint = interpolate(frame, [0, 20, 40], [0.22, 0.18, 0.0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });

  const presetLabel = frame < 24 ? 'COOL / FLAT' : frame < 50 ? 'VIVID BOOST' : frame < 72 ? 'WARM CINEMA' : 'BALANCED HDR';

  const sliders = [
    { name: 'Brightness', val: `${Math.round(bri * 100)}%`, pct: interpolate(bri, [0.7, 1.25], [15, 88]) },
    { name: 'Contrast', val: `${Math.round(con * 100)}%`, pct: interpolate(con, [0.75, 1.45], [14, 90]) },
    { name: 'Saturation', val: `${sat.toFixed(1)}×`, pct: interpolate(sat, [0.15, 2.1], [8, 94]) },
    { name: 'Warmth', val: `${Math.round(sep * 100)}%`, pct: interpolate(sep, [0, 0.45], [12, 86]) },
    { name: 'Hue Shift', val: `${hue >= 0 ? '+' : ''}${Math.round(hue)}°`, pct: interpolate(hue, [-25, 15], [18, 82]) },
  ];

  return (
    <AbsoluteFill style={{ background: '#000', fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <CutFlash strength={0.14} />
      <Img
        src={staticFile('movie_scene_1.png')}
        style={{
          position: 'absolute',
          inset: 0,
          width: '100%',
          height: '100%',
          objectFit: 'cover',
          filter: `saturate(${sat.toFixed(2)}) contrast(${con.toFixed(2)}) brightness(${bri.toFixed(2)}) sepia(${sep.toFixed(2)}) hue-rotate(${hue.toFixed(1)}deg)`,
        }}
      />
      {/* Visible cool/warm color cast overlay tied directly to sliders */}
      <AbsoluteFill style={{ background: `rgba(255, 132, 42, ${warmTint.toFixed(2)})`, mixBlendMode: 'soft-light', pointerEvents: 'none' }} />
      <AbsoluteFill style={{ background: `rgba(48, 128, 255, ${coolTint.toFixed(2)})`, mixBlendMode: 'soft-light', pointerEvents: 'none' }} />
      <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(90deg, rgba(0,0,0,0.04) 55%, rgba(0,0,0,0.68) 100%)', pointerEvents: 'none' }} />
      <BeatTitle sub="LIVE PICTURE CONTROLS" title="Every frame. Your way." align="left" top={56} size={48} />

      <div
        style={{
          position: 'absolute',
          left: 88,
          bottom: 58,
          display: 'inline-flex',
          alignItems: 'center',
          gap: 10,
          padding: '8px 16px',
          borderRadius: 999,
          background: 'rgba(10,10,14,0.78)',
          border: '1px solid rgba(255,255,255,0.2)',
          fontFamily: FONT_MONO,
          fontSize: 13,
          color: '#fff',
        }}
      >
        <span style={{ width: 8, height: 8, borderRadius: '50%', background: COLORS.crimsonBright }} />
        <span>LIVE GRADE · {presetLabel}</span>
      </div>

      <div
        style={{
          position: 'absolute',
          right: 64,
          top: '50%',
          transform: 'translateY(-50%)',
          width: 390,
          padding: '26px 28px',
          borderRadius: 12,
          background: 'rgba(14,14,18,0.86)',
          border: '1px solid rgba(255,255,255,0.16)',
          boxShadow: '0 24px 64px rgba(0,0,0,0.75)',
          display: 'flex',
          flexDirection: 'column',
          gap: 18,
        }}
      >
        <div style={{ fontFamily: FONT_MONO, fontSize: 12, letterSpacing: '2px', color: COLORS.crimsonBright }}>COLOR ENGINE</div>
        {sliders.map((s) => (
          <div key={s.name}>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 15, fontWeight: 500, color: '#fff', marginBottom: 7 }}>
              <span>{s.name}</span>
              <span style={{ fontFamily: FONT_MONO, fontSize: 13, color: '#e2e8f0' }}>{s.val}</span>
            </div>
            <div style={{ height: 5, background: 'rgba(255,255,255,0.2)', borderRadius: 4, position: 'relative' }}>
              <div style={{ width: `${s.pct}%`, height: '100%', background: COLORS.crimsonBright, borderRadius: 4 }} />
              <div style={{ position: 'absolute', left: `${s.pct}%`, top: '50%', transform: 'translate(-50%,-50%)', width: 14, height: 14, borderRadius: '50%', background: '#fff' }} />
            </div>
          </div>
        ))}
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * NEW BEAT — Remote Media Play via Link (90f)
 * "Paste a link. Press play."
 * ───────────────────────────────────────────────────────── */
export const BeatRemoteLink: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const fullUrl = 'https://share.valor.app/w/vigilante-s01e08?exp=24h';
  const typedCount = Math.round(interpolate(frame, [6, 38], [0, fullUrl.length], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }));
  const urlShown = fullUrl.slice(0, typedCount);
  const ready = frame >= 42;
  const playPop = spring({ frame: Math.max(0, frame - 42), fps, config: { damping: 14, stiffness: 160 } });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '72px 110px', justifyContent: 'center', alignItems: 'center' }}>
      <CutFlash strength={0.14} />
      <BeatTitle sub="REMOTE LINK PLAYBACK" title="Paste a link. Press play." top={64} size={52} />

      <div style={{ width: 1120, marginTop: 96, display: 'flex', flexDirection: 'column', gap: 22 }}>
        {/* URL Bar */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 16,
            padding: '16px 20px',
            borderRadius: 12,
            background: 'rgba(18,18,24,0.96)',
            border: `1px solid ${ready ? 'rgba(34,197,94,0.55)' : 'rgba(255,255,255,0.18)'}`,
            boxShadow: '0 24px 64px rgba(0,0,0,0.7)',
          }}
        >
          <span style={{ fontFamily: FONT_MONO, fontSize: 13, color: ready ? '#4ade80' : COLORS.textMuted, padding: '5px 10px', borderRadius: 6, background: ready ? 'rgba(34,197,94,0.16)' : 'rgba(255,255,255,0.08)' }}>
            {ready ? 'ENCRYPTED' : 'LINK'}
          </span>
          <div style={{ flex: 1, fontFamily: FONT_MONO, fontSize: 20, color: '#fff', whiteSpace: 'nowrap', overflow: 'hidden' }}>
            {urlShown}
            <span style={{ opacity: Math.floor(frame / 8) % 2 === 0 ? 1 : 0, color: COLORS.crimsonBright }}>|</span>
          </div>
          <div style={{ padding: '10px 22px', borderRadius: 8, background: ready ? '#fff' : 'rgba(255,255,255,0.14)', color: ready ? '#050507' : '#cbd5e1', fontSize: 15, fontWeight: 600 }}>
            {ready ? 'Playing →' : 'Open'}
          </div>
        </div>

        {/* Instant Remote Playback Preview */}
        <div
          style={{
            borderRadius: 14,
            overflow: 'hidden',
            background: 'rgba(14,14,18,0.96)',
            border: '1px solid rgba(255,255,255,0.14)',
            display: 'grid',
            gridTemplateColumns: '1.35fr 0.65fr',
            opacity: interpolate(playPop, [0, 0.35], [0.25, 1], { extrapolateRight: 'clamp' }),
            transform: `translateY(${interpolate(playPop, [0, 1], [18, 0])}px)`,
          }}
        >
          <div style={{ height: 340, position: 'relative', overflow: 'hidden' }}>
            <Img src={staticFile('movie_scene_2.png')} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
            <div style={{ position: 'absolute', left: 20, bottom: 18, padding: '6px 12px', borderRadius: 6, background: 'rgba(0,0,0,0.72)', fontFamily: FONT_MONO, fontSize: 12, color: '#fff' }}>
              DIRECT PLAY / HLS · 4K HDR · RESUME SYNC
            </div>
          </div>
          <div style={{ padding: '28px 26px', display: 'flex', flexDirection: 'column', justifyContent: 'center', gap: 16 }}>
            <div style={{ fontFamily: FONT_MONO, fontSize: 12, letterSpacing: '2px', color: COLORS.crimsonBright }}>SHARE FROM ANYWHERE</div>
            <div style={{ fontSize: 22, fontWeight: 600, color: '#fff', lineHeight: 1.25 }}>Stream straight from your own machine.</div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10, fontSize: 14, color: '#cbd5e1' }}>
              <span>• One link for desktop, browser, or TV</span>
              <span>• Optional expiry &amp; one-play-only limits</span>
              <span>• No cloud upload or third-party host</span>
            </div>
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * NEW BEAT — Privacy First (90f)
 * "Private by design."
 * ───────────────────────────────────────────────────────── */
export const BeatPrivacy: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const pillars = [
    { badge: 'LOCAL-FIRST', title: 'Stays on your device', desc: 'Library, posters, and watch history live in local SQLite.' },
    { badge: 'NO ACCOUNTS', title: 'Zero tracking', desc: 'No forced sign-in, no telemetry profiles, no ads.' },
    { badge: 'X25519 + AEAD', title: 'End-to-end encrypted', desc: 'Remote share links authenticate every session cleanly.' },
    { badge: 'FULL CONTROL', title: 'Expiring links', desc: 'Set folder scope, time limits, or one-play access.' },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '72px 110px', justifyContent: 'center' }}>
      <CutFlash strength={0.14} />
      <BeatTitle sub="PRIVACY & SECURITY" title="Private by design." top={68} size={54} />

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 22, marginTop: 106 }}>
        {pillars.map((p, idx) => {
          const sp = spring({ frame: Math.max(0, frame - idx * 6), fps, config: { damping: 14, stiffness: 150 } });
          return (
            <div
              key={p.title}
              style={{
                padding: '30px 32px',
                borderRadius: 14,
                background: 'rgba(16,18,24,0.95)',
                border: '1px solid rgba(52,211,153,0.28)',
                opacity: interpolate(sp, [0, 0.3], [0, 1], { extrapolateRight: 'clamp' }),
                transform: `translateY(${interpolate(sp, [0, 1], [24, 0])}px)`,
              }}
            >
              <div style={{ fontFamily: FONT_MONO, fontSize: 12, letterSpacing: '2px', color: '#34d399', marginBottom: 10 }}>
                {p.badge}
              </div>
              <div style={{ fontSize: 26, fontWeight: 600, color: '#fff', marginBottom: 8 }}>{p.title}</div>
              <div style={{ fontSize: 16, color: COLORS.textMuted, lineHeight: 1.45 }}>{p.desc}</div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 10 (28–31s, 90f): Actual integration logos & connected services
 * "Better together."
 * ───────────────────────────────────────────────────────── */
export const Beat10Integrations: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const integrations = [
    { name: 'Trakt.tv', role: 'Scrobble & Ratings', bg: '#5a32b8', content: <Img src={staticFile('trakt.svg')} style={{ width: 64, height: 64 }} /> },
    { name: 'TMDB', role: 'Posters & Metadata', bg: '#0d253f', content: <svg width={64} height={64} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#01b4e4"/><text x="32" y="40" textAnchor="middle" fill="#0d253f" fontSize="18" fontWeight="900" fontFamily="sans-serif">TMDB</text></svg> },
    { name: 'Plex', role: 'Remote Server', bg: '#282a2d', content: <svg width={64} height={64} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1f1f1f"/><polygon points="22,14 36,14 48,32 36,50 22,50 34,32" fill="#e5a00d"/></svg> },
    { name: 'Jellyfin', role: 'Self-Hosted Sync', bg: '#000b25', content: <svg width={64} height={64} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#10182b"/><polygon points="32,12 52,48 12,48" fill="none" stroke="#aa5cc3" strokeWidth="5"/><polygon points="32,26 41,42 23,42" fill="#00a4dc"/></svg> },
    { name: 'Discord', role: 'Rich Presence', bg: '#5865F2', content: <svg width={64} height={64} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#5865F2"/><circle cx="24" cy="34" r="5" fill="#fff"/><circle cx="40" cy="34" r="5" fill="#fff"/><path d="M18 24c8-5 20-5 28 0l4 16c-6 5-12 6-18 6s-12-1-18-6l4-16z" fill="none" stroke="#fff" strokeWidth="3.5"/></svg> },
    { name: 'OpenSubtitles', role: 'Hash-Matched Subs', bg: '#161b22', content: <svg width={64} height={64} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1e293b"/><rect x="12" y="18" width="40" height="28" rx="4" fill="none" stroke="#38bdf8" strokeWidth="4"/><line x1="20" y1="30" x2="44" y2="30" stroke="#fff" strokeWidth="4"/><line x1="20" y1="38" x2="36" y2="38" stroke="#fff" strokeWidth="4"/></svg> },
    { name: 'AirPlay', role: 'Apple Casting', bg: '#111827', content: <svg width={64} height={64} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1f2937"/><path d="M14 40V18h36v22h-8" fill="none" stroke="#fff" strokeWidth="4"/><polygon points="32,32 43,48 21,48" fill="#fff"/></svg> },
    { name: 'Valor Share', role: 'X25519 + AEAD', bg: '#141418', content: <Img src={staticFile('valor.png')} style={{ width: 64, height: 64, borderRadius: 14 }} /> },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '80px 110px', justifyContent: 'center' }}>
      <CutFlash strength={0.18} />
      <BeatTitle sub="CONNECTED ECOSYSTEM" title="Better together." top={68} />

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 22, marginTop: 120 }}>
        {integrations.map((it, idx) => {
          const sp = spring({ frame: Math.max(0, frame - idx * 4), fps, config: { damping: 14, stiffness: 150 } });
          return (
            <div
              key={it.name}
              style={{
                padding: '28px 24px',
                borderRadius: 12,
                background: 'rgba(18,18,22,0.94)',
                border: '1px solid rgba(255,255,255,0.12)',
                display: 'flex',
                alignItems: 'center',
                gap: 18,
                opacity: interpolate(sp, [0, 0.25], [0, 1], { extrapolateRight: 'clamp' }),
                transform: `translateY(${interpolate(sp, [0, 1], [32, 0])}px)`,
              }}
            >
              {it.content}
              <div>
                <div style={{ fontSize: 23, fontWeight: 800, color: '#fff' }}>{it.name}</div>
                <div style={{ fontSize: 14, color: COLORS.textMuted, marginTop: 2 }}>{it.role}</div>
              </div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 11 (31–34s, 90f): Settings page with rapid feature highlights
 * "Powerful by design."
 * ───────────────────────────────────────────────────────── */
export const Beat11Settings: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const items = [
    { name: 'Hardware Decode', sub: 'hwdec=auto-safe', onAt: 6, color: COLORS.crimsonBright },
    { name: 'HDR Tone Mapping', sub: 'BT.2390 / Reinhard', onAt: 16, color: COLORS.amber },
    { name: '200% Peak Limiter', sub: '10-band persistent EQ', onAt: 26, color: COLORS.green },
    { name: 'Live Skin Engine', sub: 'Netflix / Default / VLC', onAt: 36, color: COLORS.crimsonBright },
    { name: 'Background Tray Host', sub: 'Launch Valor Share at login', onAt: 46, color: COLORS.blue },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '80px 120px', justifyContent: 'center' }}>
      <CutFlash strength={0.18} />
      <BeatTitle sub="DEEP CUSTOMIZATION" title="Powerful by design." top={62} />

      <div style={{ maxWidth: 940, width: '100%', margin: '108px auto 0', display: 'flex', flexDirection: 'column', gap: 14 }}>
        {items.map((s) => {
          const on = frame >= s.onAt;
          const t = spring({ frame: Math.max(0, frame - s.onAt), fps, config: { damping: 14, stiffness: 170 } });
          return (
            <div
              key={s.name}
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                padding: '20px 28px',
                borderRadius: 12,
                background: 'rgba(18,18,22,0.94)',
                border: `1px solid ${on ? 'rgba(255,255,255,0.18)' : 'rgba(255,255,255,0.07)'}`,
              }}
            >
              <div>
                <div style={{ fontSize: 22, fontWeight: 600, color: '#fff' }}>{s.name}</div>
                <div style={{ fontFamily: FONT_MONO, fontSize: 13, color: on ? s.color : COLORS.textDim }}>{s.sub}</div>
              </div>
              <div style={{ width: 58, height: 32, borderRadius: 8, background: on ? s.color : '#2c2c34', padding: 4, display: 'flex', alignItems: 'center' }}>
                <div style={{ width: 24, height: 24, borderRadius: 5, background: '#fff', transform: `translateX(${interpolate(t, [0, 1], [0, 26])}px)` }} />
              </div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};

/* ─────────────────────────────────────────────────────────
 * BEAT 12 (34–38s, 120f): Rapid montage + final VALOR logo
 * "Your media. Without compromise."
 * ───────────────────────────────────────────────────────── */
export const Beat12Finale: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const kick = beatPulse(frame);

  const flashImgs = ['movie_scene_1.png', 'poster_sci_fi.png', 'movie_scene_2.png', 'movie_scene_2.png', 'poster_noir.png'];
  const inMontage = frame < 36;
  const logoS = spring({ frame: Math.max(0, frame - 36), fps, config: { damping: 12, stiffness: 120 } });
  const flash = interpolate(frame, [36, 48], [0.65, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });

  return (
    <AbsoluteFill style={{ background: '#050507', fontFamily: FONT_SANS, alignItems: 'center', justifyContent: 'center' }}>
      {inMontage ? (
        <Img src={staticFile(flashImgs[Math.min(flashImgs.length - 1, Math.floor(frame / 7))])} style={{ width: '100%', height: '100%', objectFit: 'cover', transform: `scale(${1.04 + (frame % 7) * 0.01})` }} />
      ) : (
        <>
          <AbsoluteFill style={{ background: '#fff', opacity: flash, pointerEvents: 'none' }} />
          <div style={{ transform: `scale(${interpolate(logoS, [0, 1], [0.65, 1]) + kick * 0.018})`, marginBottom: 28 }}>
            <Img src={staticFile('valor.png')} style={{ width: 174, height: 174, borderRadius: 36, boxShadow: '0 28px 90px rgba(0,0,0,0.85), 0 0 80px rgba(232,20,32,0.5)' }} />
          </div>
          <div style={{ fontSize: 128, fontWeight: 900, letterSpacing: '14px', paddingLeft: 14, color: '#fff', lineHeight: 1, textShadow: '0 0 60px rgba(232,20,32,0.5)' }}>
            VALOR
          </div>
          <div style={{ marginTop: 22, fontSize: 38, fontWeight: 700, color: '#fff', letterSpacing: '-0.8px' }}>
            Your media. <span style={{ color: COLORS.crimsonBright }}>Without compromise.</span>
          </div>
          <div style={{ marginTop: 34, fontFamily: FONT_MONO, fontSize: 20, color: '#cbd5e1', padding: '10px 24px', borderRadius: 7, background: 'rgba(255,255,255,0.06)', border: '1px solid rgba(255,255,255,0.14)' }}>
            github.com/harsheye/valor • v1.0.0 • MIT
          </div>
        </>
      )}
    </AbsoluteFill>
  );
};
