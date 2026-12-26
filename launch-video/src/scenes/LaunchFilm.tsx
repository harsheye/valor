import React from 'react';
import {
  AbsoluteFill,
  Img,
  interpolate,
  spring,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from 'remotion';
import { COLORS, FONT_MONO, FONT_SANS, beatPulse, easeInOutCubic, easeOutCubic } from '../theme';

/* ── Shared refined header & transition helpers ─────────────────────────── */
const KickerTitle: React.FC<{
  kicker?: string;
  title: string;
  sub?: string;
  align?: 'center' | 'left';
  top?: number;
  size?: number;
}> = ({ kicker, title, sub, align = 'center', top = 56, size = 48 }) => {
  const frame = useCurrentFrame();
  const op = interpolate(frame, [0, 20], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const y = interpolate(frame, [0, 26], [18, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic });
  return (
    <div
      style={{
        position: 'absolute',
        left: align === 'left' ? 88 : 64,
        right: align === 'left' ? 'auto' : 64,
        top,
        textAlign: align,
        opacity: op,
        transform: `translateY(${y}px)`,
        fontFamily: FONT_SANS,
        zIndex: 25,
      }}
    >
      {kicker && (
        <div
          style={{
            fontFamily: FONT_MONO,
            fontSize: 12,
            letterSpacing: '2.8px',
            color: COLORS.crimsonBright,
            textTransform: 'uppercase',
            marginBottom: 8,
            fontWeight: 500,
          }}
        >
          {kicker}
        </div>
      )}
      <div
        style={{
          fontSize: size,
          fontWeight: 500,
          color: '#f8fafc',
          letterSpacing: '-1.1px',
          lineHeight: 1.1,
          textShadow: '0 6px 28px rgba(0,0,0,0.85)',
        }}
      >
        {title}
      </div>
      {sub && (
        <div style={{ fontSize: 18, color: '#cbd5e1', fontWeight: 400, marginTop: 8 }}>
          {sub}
        </div>
      )}
    </div>
  );
};

const LightSweep: React.FC<{ color?: string; strength?: number }> = ({
  color = '#ffffff',
  strength = 0.16,
}) => {
  const frame = useCurrentFrame();
  const op = interpolate(frame, [0, 14], [strength, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  return <AbsoluteFill style={{ background: color, opacity: op, pointerEvents: 'none', zIndex: 60 }} />;
};

const PhaseWrap: React.FC<{
  children: React.ReactNode;
  start: number;
  end: number;
  fade?: number;
}> = ({ children, start, end, fade = 14 }) => {
  const frame = useCurrentFrame();
  if (frame < start || frame >= end) return null;
  const op =
    interpolate(frame, [start, start + fade], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }) *
    interpolate(frame, [end - fade, end], [1, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  return <AbsoluteFill style={{ opacity: op }}>{children}</AbsoluteFill>;
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 01 (00–05s, 300f): The Revolution
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act01Revolution: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const kick = beatPulse(frame, fps);

  const montage = [
    'theme-netflix.png',
    'movie_scene_1.png',
    'poster_sci_fi.png',
    'movie_scene_2.png',
    'movie_scene_2.png',
  ];
  const imgIdx = Math.min(montage.length - 1, Math.floor(frame / 22));
  const showBrand = frame >= 105;
  const brandS = spring({ frame: Math.max(0, frame - 105), fps, config: { damping: 16, stiffness: 110 } });

  return (
    <AbsoluteFill style={{ background: '#050507', fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <LightSweep strength={0.22} />
      <Img
        src={staticFile(montage[imgIdx])}
        style={{
          position: 'absolute',
          inset: 0,
          width: '100%',
          height: '100%',
          objectFit: 'cover',
          filter: showBrand ? 'brightness(0.24) blur(10px)' : 'brightness(0.45)',
          transform: `scale(${1.02 + (frame % 22) * 0.0025})`,
        }}
      />
      <AbsoluteFill
        style={{
          background:
            'radial-gradient(circle at 50% 48%, rgba(232,20,32,0.22), rgba(5,5,7,0.86) 72%)',
        }}
      />

      {!showBrand ? (
        <AbsoluteFill style={{ alignItems: 'center', justifyContent: 'center', padding: '0 120px' }}>
          <div
            style={{
              fontFamily: FONT_MONO,
              fontSize: 13,
              letterSpacing: '3.6px',
              color: '#cbd5e1',
              marginBottom: 16,
            }}
          >
            A NEW ERA OF PERSONAL ENTERTAINMENT
          </div>
          <div
            style={{
              fontSize: 56,
              fontWeight: 500,
              color: '#fff',
              letterSpacing: '-1.5px',
              textAlign: 'center',
            }}
          >
            Entertainment. <span style={{ color: COLORS.crimsonBright }}>Engineered differently.</span>
          </div>
        </AbsoluteFill>
      ) : (
        <AbsoluteFill
          style={{
            alignItems: 'center',
            justifyContent: 'center',
            transform: `scale(${interpolate(brandS, [0, 1], [0.92, 1]) + kick * 0.012})`,
            opacity: interpolate(brandS, [0, 0.4], [0, 1], { extrapolateRight: 'clamp' }),
          }}
        >
          <Img
            src={staticFile('valor.png')}
            style={{
              width: 118,
              height: 118,
              borderRadius: 26,
              boxShadow: '0 22px 70px rgba(0,0,0,0.85), 0 0 54px rgba(232,20,32,0.38)',
              marginBottom: 22,
            }}
          />
          <div
            style={{
              fontSize: 76,
              fontWeight: 600,
              letterSpacing: '20px',
              paddingLeft: 20,
              color: '#f8fafc',
              lineHeight: 1,
            }}
          >
            VALOR
          </div>
          <div style={{ marginTop: 18, fontSize: 24, fontWeight: 400, color: '#e2e8f0', letterSpacing: '-0.2px' }}>
            Your library. Your cinema. <span style={{ color: COLORS.crimsonBright }}>Your rules.</span>
          </div>
          <div
            style={{
              marginTop: 22,
              fontFamily: FONT_MONO,
              fontSize: 12,
              letterSpacing: '3.2px',
              color: '#94a3b8',
              padding: '7px 18px',
              borderRadius: 999,
              border: '1px solid rgba(255,255,255,0.16)',
              background: 'rgba(10,10,14,0.6)',
            }}
          >
            NATIVE · PRIVATE · POWERFUL
          </div>
        </AbsoluteFill>
      )}
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 02 (05–13s, 480f): Discover Everything
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act02Discover: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const kick = beatPulse(frame, fps);

  const sources = [
    { group: 'THIS PC', name: 'NVMe Media (D:)', meta: '4.0 TB · 1,428 videos', status: 'INDEXED', color: COLORS.crimsonBright },
    { group: 'THIS PC', name: '~/Movies & Series', meta: 'Local SSD · Live folder watch', status: 'WATCHING', color: COLORS.crimsonBright },
    { group: 'NETWORK', name: 'SMB / NAS Share', meta: '192.168.1.40 · Direct mount', status: 'MOUNTED', color: '#60a5fa' },
    { group: 'NETWORK', name: 'SFTP / WebDAV', meta: 'Encrypted remote storage', status: 'CONNECTED', color: '#34d399' },
    { group: 'VALOR PEER', name: 'Living Room PC', meta: 'LAN UDP :9473 · X25519', status: 'ENCRYPTED', color: COLORS.amber },
    { group: 'REMOTE LIBRARY', name: 'Plex & Jellyfin', meta: 'Unified posters & resume sync', status: 'SYNCED', color: '#a78bfa' },
  ];

  const tilt = interpolate(frame, [0, 480], [2.4, -1.2], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '80px 120px', justifyContent: 'center' }}>
      <LightSweep strength={0.14} />
      <KickerTitle kicker="UNIFIED DISCOVERY" title="Every drive. Every folder. Every screen." sub="Connected inside one native workspace." top={60} size={46} />

      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(3, 1fr)',
          gap: 22,
          marginTop: 118,
          transform: `perspective(1800px) rotateX(${tilt}deg) translateY(${interpolate(frame, [0, 480], [8, -8])}px)`,
        }}
      >
        {sources.map((s, idx) => {
          const sp = spring({ frame: Math.max(0, frame - idx * 20), fps, config: { damping: 16, stiffness: 120 } });
          const pulseOn = frame > idx * 20 + 60;
          return (
            <div
              key={s.name}
              style={{
                padding: '26px 28px',
                borderRadius: 14,
                background: 'rgba(15,16,22,0.92)',
                border: `1px solid ${pulseOn ? s.color + '66' : 'rgba(255,255,255,0.1)'}`,
                boxShadow: `0 22px 54px rgba(0,0,0,0.65), 0 0 ${pulseOn ? kick * 14 : 0}px ${s.color}22`,
                opacity: interpolate(sp, [0, 0.35], [0, 1], { extrapolateRight: 'clamp' }),
                transform: `translateY(${interpolate(sp, [0, 1], [32, 0])}px)`,
              }}
            >
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
                <span style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: s.color }}>{s.group}</span>
                <span style={{ fontFamily: FONT_MONO, fontSize: 10, color: pulseOn ? '#e2e8f0' : '#64748b', display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                  <span style={{ width: 6, height: 6, borderRadius: '50%', background: pulseOn ? s.color : '#475569' }} />
                  {pulseOn ? s.status : 'DISCOVERING'}
                </span>
              </div>
              <div style={{ fontSize: 23, fontWeight: 500, color: '#f8fafc', letterSpacing: '-0.3px' }}>{s.name}</div>
              <div style={{ fontSize: 14, color: COLORS.textMuted, marginTop: 6 }}>{s.meta}</div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 03 (13–22s, 540f): Intelligence in Motion
 * A: Chaos -> Cinema + 1,000+/s scan + instant search
 * B: BLAKE3 Rename/Move -> Resume 21:14 survives
 * C: New episode ready -> Watch Now
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act03Intelligence: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  // Phase A values
  const scanCount = Math.round(interpolate(frame, [10, 155], [140, 20480], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic }));
  const scanPct = interpolate(frame, [10, 155], [6, 100], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic });
  const searchQuery = 'Vigilante';
  const typedLen = Math.round(interpolate(frame, [95, 150], [0, searchQuery.length], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }));

  const parsed = [
    { raw: 'Vigilante.S01E08.2160p.HDR10.WEB-DL.mkv', clean: 'Vigilante · S01 E08', badge: '4K HDR10', img: 'movie_scene_1.png' },
    { raw: 'Orbital.Horizon.2026.UHD.x265.mkv', clean: 'Orbital Horizon (2026)', badge: '4K UHD', img: 'poster_sci_fi.png' },
    { raw: 'Night.Alley.S02E03.1080p.FLAC.mkv', clean: 'Night Alley · S02 E03', badge: 'FLAC', img: 'poster_noir.png' },
    { raw: 'Coastline.Doc.2160p.Atmos.mkv', clean: 'Coastline', badge: 'ATMOS', img: 'movie_scene_2.png' },
  ];

  // Phase B values (BLAKE3 rename/move test)
  const localB = Math.max(0, frame - 200);
  const moved = localB >= 70;
  const moveT = spring({ frame: Math.max(0, localB - 70), fps, config: { damping: 16, stiffness: 120 } });

  // Phase C values (New episode detected)
  const localC = Math.max(0, frame - 390);
  const popC = spring({ frame: Math.max(0, localC - 16), fps, config: { damping: 14, stiffness: 140 } });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <LightSweep strength={0.14} />

      {/* Phase A: Chaos to Cinema */}
      <PhaseWrap start={0} end={206} fade={14}>
        <KickerTitle kicker="FROM CHAOS TO CINEMA" title="Your files. Finally understood." top={52} size={46} />
        <div style={{ position: 'absolute', left: 120, right: 120, top: 170 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 18 }}>
            <div style={{ fontFamily: FONT_MONO, fontSize: 13, color: '#cbd5e1', display: 'flex', gap: 22 }}>
              <span><strong style={{ color: '#fff', fontSize: 22, fontWeight: 500 }}>1,000+</strong> files/sec</span>
              <span><strong style={{ color: COLORS.crimsonBright, fontSize: 22, fontWeight: 500 }}>{scanCount.toLocaleString()}</strong> indexed</span>
            </div>
            <div style={{ padding: '8px 16px', borderRadius: 8, background: 'rgba(18,18,26,0.94)', border: '1px solid rgba(255,255,255,0.16)', fontFamily: FONT_MONO, fontSize: 14, color: '#fff', minWidth: 260 }}>
              <span style={{ color: '#64748b', marginRight: 8 }}>Search:</span>
              {searchQuery.slice(0, typedLen)}
              <span style={{ color: COLORS.crimsonBright }}>|</span>
            </div>
          </div>
          <div style={{ height: 5, background: 'rgba(255,255,255,0.1)', borderRadius: 4, overflow: 'hidden', marginBottom: 26 }}>
            <div style={{ width: `${scanPct}%`, height: '100%', background: `linear-gradient(90deg, ${COLORS.crimson}, #ff4d57)` }} />
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 22 }}>
            {parsed.map((item, idx) => {
              const p = interpolate(frame, [20 + idx * 18, 56 + idx * 18], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic });
              const dimmed = typedLen >= 3 && idx !== 0;
              return (
                <div
                  key={item.raw}
                  style={{
                    borderRadius: 12,
                    overflow: 'hidden',
                    background: 'rgba(16,16,22,0.96)',
                    border: `1px solid ${idx === 0 && typedLen >= 3 ? COLORS.crimsonBright : 'rgba(255,255,255,0.12)'}`,
                    opacity: dimmed ? 0.32 : 1,
                    transform: `translateY(${interpolate(p, [0, 1], [16, 0])}px)`,
                  }}
                >
                  <div style={{ height: 340, position: 'relative', overflow: 'hidden', background: '#0b0c12' }}>
                    <Img src={staticFile(item.img)} style={{ width: '100%', height: '100%', objectFit: 'cover', opacity: p }} />
                    {p < 0.7 && (
                      <div style={{ position: 'absolute', inset: 18, display: 'flex', alignItems: 'center', fontFamily: FONT_MONO, fontSize: 12, color: '#94a3b8', opacity: 1 - p }}>
                        {item.raw}
                      </div>
                    )}
                  </div>
                  <div style={{ padding: '14px 16px' }}>
                    <div style={{ fontSize: 18, fontWeight: 500, color: '#fff' }}>{item.clean}</div>
                    <div style={{ fontFamily: FONT_MONO, fontSize: 11, color: '#4ade80', marginTop: 4 }}>{item.badge}</div>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </PhaseWrap>

      {/* Phase B: Move anything. Lose nothing. (BLAKE3) */}
      <PhaseWrap start={198} end={396} fade={14}>
        <KickerTitle kicker="BLAKE3 FINGERPRINTING" title="Move anything. Lose nothing." sub="Rename or move files — your exact resume point stays intact." top={62} size={46} />
        <div style={{ position: 'absolute', left: 160, right: 160, top: 245, display: 'grid', gridTemplateColumns: '1fr 120px 1fr', gap: 20, alignItems: 'center' }}>
          {/* Old path */}
          <div style={{ padding: '28px 30px', borderRadius: 14, background: 'rgba(16,16,22,0.92)', border: '1px solid rgba(255,255,255,0.12)', opacity: moved ? 0.45 : 1 }}>
            <div style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: '#94a3b8', marginBottom: 10 }}>BEFORE</div>
            <div style={{ fontFamily: FONT_MONO, fontSize: 15, color: '#e2e8f0', marginBottom: 16 }}>D:\Downloads\Vigilante_08_final.mkv</div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontFamily: FONT_MONO, fontSize: 12, color: COLORS.crimsonBright }}>
              <span>HASH · b3:9f4a…82c1</span>
              <span>RESUME 21:14</span>
            </div>
          </div>

          {/* Arrow */}
          <div style={{ textAlign: 'center', fontFamily: FONT_MONO, fontSize: 28, color: moved ? '#34d399' : '#64748b' }}>
            →
          </div>

          {/* New path */}
          <div
            style={{
              padding: '28px 30px',
              borderRadius: 14,
              background: 'rgba(16,20,24,0.96)',
              border: `1px solid ${moved ? 'rgba(52,211,153,0.65)' : 'rgba(255,255,255,0.1)'}`,
              transform: `scale(${moved ? interpolate(moveT, [0, 1], [0.96, 1]) : 0.96})`,
              opacity: moved ? 1 : 0.35,
            }}
          >
            <div style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: '#34d399', marginBottom: 10 }}>
              {moved ? 'MOVED & RENAMED · MATCHED' : 'RE-LOCATING…'}
            </div>
            <div style={{ fontFamily: FONT_MONO, fontSize: 15, color: '#fff', marginBottom: 16 }}>E:\Cinema\Vigilante\S01E08.mkv</div>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontFamily: FONT_MONO, fontSize: 12, color: '#34d399' }}>
              <span>HASH · b3:9f4a…82c1</span>
              <span>RESUME 21:14 ✓</span>
            </div>
          </div>
        </div>
        <div style={{ position: 'absolute', left: 0, right: 0, bottom: 92, display: 'flex', justifyContent: 'center' }}>
          <div style={{ width: 680, padding: '18px 24px', borderRadius: 12, background: 'rgba(16,16,22,0.92)', border: '1px solid rgba(255,255,255,0.12)', display: 'flex', alignItems: 'center', gap: 18 }}>
            <Img src={staticFile('movie_scene_1.png')} style={{ width: 120, height: 68, borderRadius: 8, objectFit: 'cover' }} />
            <div style={{ flex: 1 }}>
              <div style={{ fontSize: 17, fontWeight: 500, color: '#fff' }}>Vigilante · S01 E08</div>
              <div style={{ height: 4, background: 'rgba(255,255,255,0.14)', borderRadius: 3, marginTop: 8, overflow: 'hidden' }}>
                <div style={{ width: '40%', height: '100%', background: COLORS.crimsonBright }} />
              </div>
            </div>
            <div style={{ fontFamily: FONT_MONO, fontSize: 12, color: '#cbd5e1' }}>21:14 / 53:04</div>
          </div>
        </div>
      </PhaseWrap>

      {/* Phase C: New Episode Ready */}
      <PhaseWrap start={388} end={540} fade={14}>
        <Img src={staticFile('movie_scene_2.png')} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', filter: 'brightness(0.28) blur(10px)' }} />
        <KickerTitle kicker="LIVE WATCHER" title="Your next episode awaits." sub="Detected in the background while you browse." top={68} size={46} />
        <div
          style={{
            position: 'absolute',
            left: '50%',
            top: '56%',
            transform: `translate(-50%, -50%) scale(${interpolate(popC, [0, 1], [0.94, 1])})`,
            width: 980,
            display: 'grid',
            gridTemplateColumns: '400px 1fr',
            gap: 32,
            padding: 28,
            borderRadius: 16,
            background: 'rgba(14,14,20,0.95)',
            border: '1px solid rgba(52,211,153,0.45)',
            boxShadow: '0 32px 90px rgba(0,0,0,0.85)',
            alignItems: 'center',
          }}
        >
          <Img src={staticFile('movie_scene_2.png')} style={{ width: '100%', height: 226, borderRadius: 10, objectFit: 'cover' }} />
          <div>
            <div style={{ display: 'inline-block', padding: '5px 11px', borderRadius: 6, background: 'rgba(52,211,153,0.16)', color: '#34d399', fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '1.5px', marginBottom: 12 }}>
              ✓ DETECTED · READY TO WATCH
            </div>
            <div style={{ fontSize: 32, fontWeight: 500, color: '#fff' }}>Vigilante · S01 E09</div>
            <div style={{ fontSize: 16, color: COLORS.textMuted, marginTop: 6 }}>“Coastline” — 53m · 2160p · HDR10 · Atmos</div>
            <div style={{ marginTop: 22, display: 'inline-flex', alignItems: 'center', gap: 10, padding: '11px 24px', borderRadius: 8, background: '#fff', color: '#082430', fontSize: 15, fontWeight: 600 }}>
              ▶ Watch Now
            </div>
          </div>
        </div>
      </PhaseWrap>
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 04 (22–35s, 780f): Pure Cinema
 * A: Full-screen playback & transport chrome (0–210f)
 * B: HDR Tone Mapping wipe (210–450f)
 * C: Dramatic LIVE Color Engine grading (450–780f)
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act04PureCinema: React.FC = () => {
  const frame = useCurrentFrame();

  // Phase A playback
  const seek = interpolate(frame, [0, 210], [20, 44], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const skipOp = interpolate(frame, [28, 48], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }) *
                 interpolate(frame, [130, 150], [1, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });

  // Phase B HDR split wipe
  const localB = Math.max(0, frame - 210);
  const wipe = easeInOutCubic(interpolate(localB, [20, 195], [0.14, 0.88], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }));
  const modes = ['BT.2390', 'BT.2446a', 'Hable', 'Reinhard', 'HDR Boost'];
  const activeMode = modes[Math.min(modes.length - 1, Math.floor(localB / 44))];

  // Phase C dramatic live color grading
  const localC = Math.max(0, frame - 450);
  const sat = interpolate(localC, [0, 80, 175, 255, 330], [0.18, 0.22, 2.05, 1.55, 1.38], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const con = interpolate(localC, [0, 80, 175, 255, 330], [0.76, 0.8, 1.42, 1.28, 1.18], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const bri = interpolate(localC, [0, 80, 175, 255, 330], [0.74, 0.78, 1.2, 1.1, 1.06], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const sep = interpolate(localC, [0, 80, 175, 255, 330], [0.0, 0.0, 0.0, 0.42, 0.14], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const hue = interpolate(localC, [0, 80, 175, 255, 330], [-22, -16, 12, -9, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const warmTint = interpolate(localC, [0, 175, 255, 330], [0.0, 0.0, 0.22, 0.06], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const coolTint = interpolate(localC, [0, 75, 145], [0.22, 0.18, 0.0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const presetLabel = localC < 88 ? 'COOL / FLAT' : localC < 185 ? 'VIVID BOOST' : localC < 265 ? 'WARM CINEMA' : 'BALANCED HDR';

  const sliders = [
    { name: 'Brightness', val: `${Math.round(bri * 100)}%`, pct: interpolate(bri, [0.7, 1.25], [14, 88]) },
    { name: 'Contrast', val: `${Math.round(con * 100)}%`, pct: interpolate(con, [0.75, 1.45], [14, 90]) },
    { name: 'Saturation', val: `${sat.toFixed(1)}×`, pct: interpolate(sat, [0.15, 2.1], [8, 94]) },
    { name: 'Warmth', val: `${Math.round(sep * 100)}%`, pct: interpolate(sep, [0, 0.45], [12, 86]) },
    { name: 'Hue Shift', val: `${hue >= 0 ? '+' : ''}${Math.round(hue)}°`, pct: interpolate(hue, [-25, 15], [18, 82]) },
  ];

  return (
    <AbsoluteFill style={{ background: '#000', fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <LightSweep strength={0.18} />

      {/* Phase A: Full-screen playback */}
      <PhaseWrap start={0} end={218} fade={14}>
        <Img src={staticFile('movie_scene_1.png')} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', transform: `scale(${1 + frame * 0.0002})` }} />
        <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(180deg, rgba(0,0,0,0.68) 0%, transparent 24%, transparent 66%, rgba(0,0,0,0.88) 100%)' }} />
        <KickerTitle kicker="4K · HDR10 · GPU ACCELERATION" title="The filmmaker created it. VALOR respects it." top={52} size={46} />
        {skipOp > 0.01 && (
          <div style={{ position: 'absolute', right: 72, bottom: 162, padding: '14px 32px', background: 'rgba(10,10,14,0.82)', border: '1.5px solid #fff', color: '#fff', fontSize: 19, fontWeight: 500, opacity: skipOp }}>
            Skip Intro
          </div>
        )}
        <div style={{ position: 'absolute', left: 48, right: 48, bottom: 112, display: 'flex', alignItems: 'center', gap: 18 }}>
          <div style={{ flex: 1, height: 5, background: 'rgba(255,255,255,0.28)', position: 'relative' }}>
            <div style={{ width: `${seek}%`, height: '100%', background: COLORS.crimson }} />
            <div style={{ position: 'absolute', left: `${seek}%`, top: '50%', transform: 'translate(-50%,-50%)', width: 16, height: 16, borderRadius: '50%', background: COLORS.crimson }} />
          </div>
          <div style={{ fontFamily: FONT_MONO, fontSize: 16, color: '#fff' }}>21:14 / 53:04</div>
        </div>
        <div style={{ position: 'absolute', left: 48, right: 48, bottom: 38, display: 'flex', justifyContent: 'space-between', alignItems: 'center', color: '#fff' }}>
          <div style={{ display: 'flex', gap: 26, fontFamily: FONT_MONO, fontSize: 17 }}>
            <span>❚❚</span><span>↺10</span><span>10↻</span><span>VOL</span>
          </div>
          <div style={{ fontSize: 20, fontWeight: 500 }}>Vigilante <span style={{ color: '#cbd5e1', fontWeight: 400 }}>S01:E08</span></div>
          <div style={{ display: 'flex', gap: 22, fontFamily: FONT_MONO, fontSize: 13, color: '#e2e8f0' }}>
            <span>HWDEC</span><span>AUDIO</span><span>SUBS</span><span>FULL</span>
          </div>
        </div>
      </PhaseWrap>

      {/* Phase B: HDR Tone Mapping Split */}
      <PhaseWrap start={204} end={458} fade={14}>
        <Img src={staticFile('movie_scene_2.png')} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', filter: 'saturate(0.42) contrast(0.84) brightness(0.82)' }} />
        <div style={{ position: 'absolute', inset: 0, clipPath: `inset(0 0 0 ${wipe * 100}%)` }}>
          <Img src={staticFile('movie_scene_2.png')} style={{ width: '100%', height: '100%', objectFit: 'cover', filter: 'saturate(1.38) contrast(1.18) brightness(1.08)' }} />
        </div>
        <div style={{ position: 'absolute', top: 0, bottom: 0, left: `${wipe * 100}%`, width: 3, background: '#fff', boxShadow: '0 0 24px rgba(232,20,32,0.9)' }} />
        <div style={{ position: 'absolute', top: 0, left: 0, right: 0, height: 220, background: 'linear-gradient(180deg, rgba(0,0,0,0.72), transparent)', pointerEvents: 'none' }} />
        <KickerTitle kicker="HDR TONE MAPPING" title="Every highlight. Every shadow." top={54} size={46} />
        <div style={{ position: 'absolute', left: 56, bottom: 56, padding: '8px 16px', background: 'rgba(0,0,0,0.74)', border: '1px solid rgba(255,255,255,0.2)', fontFamily: FONT_MONO, fontSize: 14, color: '#cbd5e1' }}>
          STANDARD SDR
        </div>
        <div style={{ position: 'absolute', right: 56, bottom: 56, display: 'flex', gap: 8 }}>
          {modes.map((m) => (
            <div key={m} style={{ padding: '8px 14px', borderRadius: 6, background: m === activeMode ? COLORS.crimson : 'rgba(10,10,14,0.8)', border: `1px solid ${m === activeMode ? COLORS.crimson : 'rgba(255,255,255,0.18)'}`, fontFamily: FONT_MONO, fontSize: 13, color: '#fff' }}>
              {m}
            </div>
          ))}
        </div>
      </PhaseWrap>

      {/* Phase C: Dramatic Live Color Engine */}
      <PhaseWrap start={444} end={780} fade={14}>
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
        <AbsoluteFill style={{ background: `rgba(255, 132, 42, ${warmTint.toFixed(2)})`, mixBlendMode: 'soft-light', pointerEvents: 'none' }} />
        <AbsoluteFill style={{ background: `rgba(48, 128, 255, ${coolTint.toFixed(2)})`, mixBlendMode: 'soft-light', pointerEvents: 'none' }} />
        <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(90deg, rgba(0,0,0,0.04) 55%, rgba(0,0,0,0.68) 100%)', pointerEvents: 'none' }} />
        <KickerTitle kicker="LIVE COLOR ENGINE" title="You control every frame." align="left" top={56} size={44} />

        <div style={{ position: 'absolute', left: 88, bottom: 58, display: 'inline-flex', alignItems: 'center', gap: 10, padding: '8px 16px', borderRadius: 999, background: 'rgba(10,10,14,0.8)', border: '1px solid rgba(255,255,255,0.2)', fontFamily: FONT_MONO, fontSize: 13, color: '#fff' }}>
          <span style={{ width: 8, height: 8, borderRadius: '50%', background: COLORS.crimsonBright }} />
          <span>LIVE GRADE · {presetLabel}</span>
        </div>

        <div style={{ position: 'absolute', right: 64, top: '50%', transform: 'translateY(-50%)', width: 390, padding: '26px 28px', borderRadius: 12, background: 'rgba(14,14,18,0.86)', border: '1px solid rgba(255,255,255,0.16)', boxShadow: '0 24px 64px rgba(0,0,0,0.75)', display: 'flex', flexDirection: 'column', gap: 18 }}>
          <div style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: COLORS.crimsonBright }}>COLOR ENGINE</div>
          {sliders.map((s) => (
            <div key={s.name}>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 14, fontWeight: 500, color: '#fff', marginBottom: 7 }}>
                <span>{s.name}</span>
                <span style={{ fontFamily: FONT_MONO, fontSize: 12, color: '#e2e8f0' }}>{s.val}</span>
              </div>
              <div style={{ height: 5, background: 'rgba(255,255,255,0.2)', borderRadius: 4, position: 'relative' }}>
                <div style={{ width: `${s.pct}%`, height: '100%', background: COLORS.crimsonBright, borderRadius: 4 }} />
                <div style={{ position: 'absolute', left: `${s.pct}%`, top: '50%', transform: 'translate(-50%,-50%)', width: 14, height: 14, borderRadius: '50%', background: '#fff' }} />
              </div>
            </div>
          ))}
        </div>
      </PhaseWrap>
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 05 (35–43s, 480f): Total Control
 * Skins morph + Audio/Subs + 10-band EQ + Watch Heatmap
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act05TotalControl: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const skinIdx = Math.min(2, Math.floor(frame / 160));
  const skins = [
    { name: 'Cinema Skin', accent: '#e81420', note: 'Netflix-inspired shelves & resume' },
    { name: 'Default Skin', accent: '#3b82f6', note: 'Clean desktop library layout' },
    { name: 'Classic Skin', accent: '#f59e0b', note: 'Familiar minimalist transport' },
  ];
  const curSkin = skins[skinIdx];
  const eqBands = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];

  // Deterministic heatmap activity
  const heatCells = Array.from({ length: 42 }, (_, i) => {
    const rev = Math.min(1, Math.max(0, (frame - i * 4) / 36));
    const v = ((Math.sin(i * 1.7) + Math.cos(i * 0.9)) * 0.5 + 0.5);
    return { rev, v };
  });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '64px 100px', justifyContent: 'center' }}>
      <LightSweep strength={0.14} />
      <KickerTitle kicker="TOTAL CONTROL" title="Switch your style. Shape your sound." sub="Live skins, dual tracks, 10-band EQ, bookmarks & watch heatmap." top={52} size={44} />

      <div style={{ display: 'grid', gridTemplateColumns: '1.15fr 0.85fr', gap: 24, marginTop: 122 }}>
        {/* Left: Skin switcher + Track selector */}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
          <div style={{ padding: 24, borderRadius: 14, background: 'rgba(15,16,22,0.95)', border: `1px solid ${curSkin.accent}66` }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 14 }}>
              <span style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: curSkin.accent }}>LIVE SKIN ENGINE</span>
              <div style={{ display: 'flex', gap: 8 }}>
                {skins.map((sk, i) => (
                  <span key={sk.name} style={{ padding: '4px 10px', borderRadius: 6, fontSize: 12, background: i === skinIdx ? sk.accent : 'rgba(255,255,255,0.08)', color: '#fff' }}>
                    {sk.name.replace(' Skin', '')}
                  </span>
                ))}
              </div>
            </div>
            <Img
              src={staticFile(skinIdx === 1 ? 'theme-default.png' : 'theme-netflix.png')}
              style={{ width: '100%', height: 260, objectFit: 'cover', borderRadius: 10, border: '1px solid rgba(255,255,255,0.1)' }}
            />
            <div style={{ marginTop: 10, fontSize: 13, color: COLORS.textMuted }}>{curSkin.note} — switches live without interrupting playback.</div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 16 }}>
            <div style={{ padding: '18px 20px', borderRadius: 12, background: 'rgba(15,16,22,0.94)', border: '1px solid rgba(255,255,255,0.1)' }}>
              <div style={{ fontFamily: FONT_MONO, fontSize: 11, color: '#94a3b8', marginBottom: 8 }}>AUDIO TRACKS</div>
              <div style={{ fontSize: 14, color: '#fff', padding: '5px 0' }}>✓ Original [5.1]</div>
              <div style={{ fontSize: 14, color: '#94a3b8', padding: '5px 0' }}>English [Atmos]</div>
            </div>
            <div style={{ padding: '18px 20px', borderRadius: 12, background: 'rgba(15,16,22,0.94)', border: '1px solid rgba(255,255,255,0.1)' }}>
              <div style={{ fontFamily: FONT_MONO, fontSize: 11, color: '#94a3b8', marginBottom: 8 }}>SUBTITLES &amp; BOOKMARKS</div>
              <div style={{ fontSize: 14, color: '#fff', padding: '5px 0' }}>✓ English (ASS / libass)</div>
              <div style={{ fontSize: 14, color: '#f59e0b', padding: '5px 0' }}>★ 3 Scene Markers</div>
            </div>
          </div>
        </div>

        {/* Right: 10-band EQ + Watch Heatmap */}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
          <div style={{ padding: 24, borderRadius: 14, background: 'rgba(15,16,22,0.95)', border: '1px solid rgba(255,255,255,0.12)' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 18 }}>
              <span style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: COLORS.crimsonBright }}>10-BAND EQ · 200% LIMITER</span>
              <span style={{ fontFamily: FONT_MONO, fontSize: 11, color: '#94a3b8' }}>FLAC / OPUS</span>
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(10, 1fr)', gap: 10, height: 158, alignItems: 'end' }}>
              {eqBands.map((hz, i) => {
                const wave = 0.25 + 0.7 * (0.5 + 0.5 * Math.sin(frame * 0.08 + i * 0.65));
                const h = Math.round(wave * 100);
                return (
                  <div key={hz} style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', height: '100%', justifyContent: 'flex-end', gap: 8 }}>
                    <div style={{ width: '100%', height: 130, background: 'rgba(255,255,255,0.08)', borderRadius: 4, display: 'flex', alignItems: 'flex-end', overflow: 'hidden' }}>
                      <div style={{ width: '100%', height: `${h}%`, background: `linear-gradient(180deg, #ff4d57, ${COLORS.crimson})`, borderRadius: 4 }} />
                    </div>
                    <span style={{ fontFamily: FONT_MONO, fontSize: 10, color: '#94a3b8' }}>{hz}</span>
                  </div>
                );
              })}
            </div>
          </div>

          <div style={{ padding: 24, borderRadius: 14, background: 'rgba(15,16,22,0.95)', border: '1px solid rgba(255,255,255,0.12)' }}>
            <div style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: '#34d399', marginBottom: 14 }}>WATCH HISTORY HEATMAP</div>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(14, 1fr)', gap: 6 }}>
              {heatCells.map((c, idx) => {
                const alpha = 0.1 + c.v * 0.8 * c.rev;
                return (
                  <div
                    key={idx}
                    style={{
                      height: 22,
                      borderRadius: 4,
                      background: c.v > 0.35 ? `rgba(232,20,32,${alpha.toFixed(2)})` : 'rgba(255,255,255,0.08)',
                    }}
                  />
                );
              })}
            </div>
            <div style={{ marginTop: 12, fontSize: 13, color: COLORS.textMuted }}>
              Local-only viewing insights stored on your device.
            </div>
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 06 (43–52s, 540f): Everything Connected — Orbital Ecosystem Hub
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act06Ecosystem: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const nodes = [
    { name: 'Plex', role: 'Remote Server', angle: -155, icon: <svg width={44} height={44} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1f1f1f"/><polygon points="22,14 36,14 48,32 36,50 22,50 34,32" fill="#e5a00d"/></svg> },
    { name: 'Jellyfin', role: 'Self-Hosted Sync', angle: -105, icon: <svg width={44} height={44} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#10182b"/><polygon points="32,12 52,48 12,48" fill="none" stroke="#aa5cc3" strokeWidth="5"/><polygon points="32,26 41,42 23,42" fill="#00a4dc"/></svg> },
    { name: 'Trakt', role: 'Scrobble & Ratings', angle: -55, icon: <Img src={staticFile('trakt.svg')} style={{ width: 44, height: 44 }} /> },
    { name: 'TMDB', role: 'Posters & Metadata', angle: -12, icon: <svg width={44} height={44} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#01b4e4"/><text x="32" y="39" textAnchor="middle" fill="#0d253f" fontSize="17" fontWeight="800" fontFamily="sans-serif">TMDB</text></svg> },
    { name: 'OMDb', role: 'IMDb Ratings', angle: 28, icon: <svg width={44} height={44} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#f5c518"/><text x="32" y="39" textAnchor="middle" fill="#111" fontSize="17" fontWeight="800" fontFamily="sans-serif">OMDb</text></svg> },
    { name: 'SMB / SFTP', role: 'Network Storage', angle: 78, icon: <svg width={44} height={44} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1e293b"/><rect x="14" y="20" width="36" height="24" rx="4" fill="none" stroke="#34d399" strokeWidth="4"/><circle cx="23" cy="32" r="3" fill="#34d399"/><circle cx="33" cy="32" r="3" fill="#34d399"/></svg> },
    { name: 'OpenSubtitles', role: 'Hash-Matched Subs', angle: 128, icon: <svg width={44} height={44} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1e293b"/><rect x="12" y="18" width="40" height="28" rx="4" fill="none" stroke="#38bdf8" strokeWidth="4"/><line x1="20" y1="30" x2="44" y2="30" stroke="#fff" strokeWidth="4"/><line x1="20" y1="38" x2="36" y2="38" stroke="#fff" strokeWidth="4"/></svg> },
    { name: 'AirPlay', role: 'Cast to TV', angle: 172, icon: <svg width={44} height={44} viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1f2937"/><path d="M14 40V18h36v22h-8" fill="none" stroke="#fff" strokeWidth="4"/><polygon points="32,32 43,48 21,48" fill="#fff"/></svg> },
  ];

  const cx = 960;
  const cy = 580;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <LightSweep strength={0.14} />
      <KickerTitle kicker="CONNECTED ECOSYSTEM" title="Bring your libraries together." sub="Connect your servers, metadata, subtitles & network storage." top={52} size={46} />

      {/* Connecting SVG spokes */}
      <svg width={1920} height={1080} style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}>
        {nodes.map((n, idx) => {
          const rad = (n.angle * Math.PI) / 180;
          const sp = spring({ frame: Math.max(0, frame - idx * 14), fps, config: { damping: 16, stiffness: 90 } });
          const tx = cx + Math.cos(rad) * 430;
          const ty = cy + Math.sin(rad) * 290;
          return (
            <line
              key={n.name}
              x1={cx}
              y1={cy}
              x2={interpolate(sp, [0, 1], [cx, tx])}
              y2={interpolate(sp, [0, 1], [cy, ty])}
              stroke="rgba(255,255,255,0.18)"
              strokeWidth={1.5}
              strokeDasharray="6 6"
            />
          );
        })}
      </svg>

      {/* Center VALOR Hub */}
      <div
        style={{
          position: 'absolute',
          left: cx,
          top: cy,
          transform: 'translate(-50%, -50%)',
          width: 152,
          height: 152,
          borderRadius: 34,
          background: 'rgba(14,14,20,0.98)',
          border: '1.5px solid rgba(232,20,32,0.55)',
          boxShadow: '0 0 80px rgba(232,20,32,0.32), 0 24px 60px rgba(0,0,0,0.85)',
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          justifyContent: 'center',
          gap: 6,
          zIndex: 10,
        }}
      >
        <Img src={staticFile('valor.png')} style={{ width: 68, height: 68, borderRadius: 14 }} />
        <span style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '3px', color: '#fff' }}>VALOR</span>
      </div>

      {/* Orbiting integration cards */}
      {nodes.map((n, idx) => {
        const rad = (n.angle * Math.PI) / 180;
        const sp = spring({ frame: Math.max(0, frame - idx * 14), fps, config: { damping: 16, stiffness: 95 } });
        const dist = interpolate(sp, [0, 1], [1.42, 1]);
        const x = cx + Math.cos(rad) * 430 * dist;
        const y = cy + Math.sin(rad) * 290 * dist;
        return (
          <div
            key={n.name}
            style={{
              position: 'absolute',
              left: x,
              top: y,
              transform: 'translate(-50%, -50%)',
              padding: '12px 18px',
              borderRadius: 12,
              background: 'rgba(16,17,24,0.96)',
              border: '1px solid rgba(255,255,255,0.14)',
              display: 'flex',
              alignItems: 'center',
              gap: 12,
              opacity: interpolate(sp, [0, 0.3], [0, 1], { extrapolateRight: 'clamp' }),
              boxShadow: '0 16px 40px rgba(0,0,0,0.7)',
            }}
          >
            {n.icon}
            <div>
              <div style={{ fontSize: 16, fontWeight: 500, color: '#fff' }}>{n.name}</div>
              <div style={{ fontSize: 11, color: COLORS.textMuted }}>{n.role}</div>
            </div>
          </div>
        );
      })}
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 07 (52–64s, 720f): Beyond Your Desktop
 * A: Remote Media Play via Link (0–240f)
 * B: Privacy & Encrypted Control (240–480f)
 * C: Casting + SyncPlay Across Every Screen (480–720f)
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act07BeyondDesktop: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  // Phase A: URL paste
  const fullUrl = 'https://share.valor.app/w/vigilante-s01e08?exp=24h';
  const typedCount = Math.round(interpolate(frame, [16, 95], [0, fullUrl.length], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }));
  const urlReady = frame >= 104;
  const playPop = spring({ frame: Math.max(0, frame - 104), fps, config: { damping: 14, stiffness: 140 } });

  // Phase B: Privacy pillars
  const localB = Math.max(0, frame - 240);
  const pillars = [
    { badge: 'LOCAL-FIRST', title: 'Stays on your device', desc: 'Library, posters & watch history live in local SQLite.' },
    { badge: 'NO ACCOUNTS', title: 'Zero tracking', desc: 'No forced sign-in, no telemetry profiles, no ads.' },
    { badge: 'X25519 + AEAD', title: 'Encrypted sessions', desc: 'End-to-end authenticated links between every device.' },
    { badge: 'FULL CONTROL', title: 'Expiring & one-play links', desc: 'Per-folder scope, time limits & instant revocation.' },
  ];

  // Phase C: Casting + SyncPlay
  const localC = Math.max(0, frame - 480);
  const syncTime = interpolate(localC, [0, 240], [1274, 1278], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });
  const fmt = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const screens = [
    { label: 'MacBook Pro · Host', route: 'Local Direct Play', img: 'movie_scene_1.png' },
    { label: 'Living Room TV', route: 'AirPlay / Chromecast', img: 'movie_scene_1.png' },
    { label: 'Remote Peer Link', route: 'Encrypted HLS Stream', img: 'movie_scene_1.png' },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, overflow: 'hidden' }}>
      <LightSweep strength={0.14} />

      {/* Phase A: Remote Media Play via Link */}
      <PhaseWrap start={0} end={248} fade={14}>
        <KickerTitle kicker="REMOTE LINK PLAYBACK" title="Paste a link. Press play." sub="Stream directly from your own machine — no cloud upload required." top={58} size={46} />
        <div style={{ position: 'absolute', left: '50%', top: 215, transform: 'translateX(-50%)', width: 1120, display: 'flex', flexDirection: 'column', gap: 22 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 16, padding: '15px 20px', borderRadius: 12, background: 'rgba(18,18,24,0.96)', border: `1px solid ${urlReady ? 'rgba(52,211,153,0.55)' : 'rgba(255,255,255,0.18)'}` }}>
            <span style={{ fontFamily: FONT_MONO, fontSize: 12, color: urlReady ? '#34d399' : '#94a3b8', padding: '5px 10px', borderRadius: 6, background: urlReady ? 'rgba(52,211,153,0.16)' : 'rgba(255,255,255,0.08)' }}>
              {urlReady ? 'ENCRYPTED' : 'LINK'}
            </span>
            <div style={{ flex: 1, fontFamily: FONT_MONO, fontSize: 19, color: '#fff', whiteSpace: 'nowrap', overflow: 'hidden' }}>
              {fullUrl.slice(0, typedCount)}
              <span style={{ color: COLORS.crimsonBright }}>|</span>
            </div>
            <div style={{ padding: '9px 20px', borderRadius: 8, background: urlReady ? '#fff' : 'rgba(255,255,255,0.14)', color: urlReady ? '#082430' : '#cbd5e1', fontSize: 14, fontWeight: 600 }}>
              {urlReady ? 'Playing →' : 'Open'}
            </div>
          </div>
          <div style={{ borderRadius: 14, overflow: 'hidden', background: 'rgba(14,14,20,0.96)', border: '1px solid rgba(255,255,255,0.14)', display: 'grid', gridTemplateColumns: '1.35fr 0.65fr', opacity: interpolate(playPop, [0, 0.35], [0.28, 1], { extrapolateRight: 'clamp' }), transform: `translateY(${interpolate(playPop, [0, 1], [16, 0])}px)` }}>
            <div style={{ height: 350, position: 'relative' }}>
              <Img src={staticFile('movie_scene_2.png')} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
              <div style={{ position: 'absolute', left: 18, bottom: 16, padding: '6px 12px', borderRadius: 6, background: 'rgba(0,0,0,0.72)', fontFamily: FONT_MONO, fontSize: 11, color: '#fff' }}>
                DIRECT PLAY / HLS · 4K HDR · RESUME SYNC
              </div>
            </div>
            <div style={{ padding: '28px 26px', display: 'flex', flexDirection: 'column', justifyContent: 'center', gap: 14 }}>
              <div style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: COLORS.crimsonBright }}>SHARE FROM ANYWHERE</div>
              <div style={{ fontSize: 22, fontWeight: 500, color: '#fff', lineHeight: 1.25 }}>One link for desktop, browser, or TV.</div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 9, fontSize: 14, color: '#cbd5e1' }}>
                <span>• Instant remote link playback</span>
                <span>• Optional expiry &amp; one-play limits</span>
                <span>• Keep full ownership of your files</span>
              </div>
            </div>
          </div>
        </div>
      </PhaseWrap>

      {/* Phase B: Privacy & Control */}
      <PhaseWrap start={234} end={488} fade={14}>
        <KickerTitle kicker="PRIVACY & SECURITY" title="Share the experience. Keep the control." sub="Your media stays yours — encrypted between your own devices." top={62} size={46} />
        <div style={{ position: 'absolute', left: 130, right: 130, top: 235, display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 22 }}>
          {pillars.map((p, idx) => {
            const sp = spring({ frame: Math.max(0, localB - idx * 14), fps, config: { damping: 16, stiffness: 130 } });
            return (
              <div key={p.title} style={{ padding: '28px 32px', borderRadius: 14, background: 'rgba(15,18,24,0.95)', border: '1px solid rgba(52,211,153,0.32)', opacity: interpolate(sp, [0, 0.3], [0, 1], { extrapolateRight: 'clamp' }), transform: `translateY(${interpolate(sp, [0, 1], [22, 0])}px)` }}>
                <div style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: '#34d399', marginBottom: 10 }}>{p.badge}</div>
                <div style={{ fontSize: 24, fontWeight: 500, color: '#fff', marginBottom: 8 }}>{p.title}</div>
                <div style={{ fontSize: 15, color: COLORS.textMuted, lineHeight: 1.45 }}>{p.desc}</div>
              </div>
            );
          })}
        </div>
      </PhaseWrap>

      {/* Phase C: Casting & SyncPlay */}
      <PhaseWrap start={474} end={720} fade={14}>
        <KickerTitle kicker="CASTING & SYNCPLAY" title="One library. Every screen." sub="Smart route selection and synchronized playback across peers." top={62} size={46} />
        <div style={{ position: 'absolute', left: 100, right: 100, top: 235, display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 24 }}>
          {screens.map((sc, idx) => {
            const sp = spring({ frame: Math.max(0, localC - idx * 16), fps, config: { damping: 16, stiffness: 120 } });
            return (
              <div key={sc.label} style={{ borderRadius: 14, overflow: 'hidden', background: 'rgba(15,16,22,0.95)', border: '1px solid rgba(255,255,255,0.14)', opacity: interpolate(sp, [0, 0.3], [0, 1], { extrapolateRight: 'clamp' }), transform: `translateY(${interpolate(sp, [0, 1], [24, 0])}px)` }}>
                <div style={{ height: 220, position: 'relative' }}>
                  <Img src={staticFile(sc.img)} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
                  <div style={{ position: 'absolute', right: 12, top: 12, padding: '4px 10px', borderRadius: 999, background: 'rgba(0,0,0,0.75)', border: '1px solid rgba(52,211,153,0.45)', fontFamily: FONT_MONO, fontSize: 11, color: '#34d399' }}>
                    SYNCED · {fmt(syncTime)}
                  </div>
                </div>
                <div style={{ padding: '16px 20px' }}>
                  <div style={{ fontSize: 18, fontWeight: 500, color: '#fff' }}>{sc.label}</div>
                  <div style={{ fontFamily: FONT_MONO, fontSize: 12, color: COLORS.textMuted, marginTop: 4 }}>{sc.route}</div>
                </div>
              </div>
            );
          })}
        </div>
        <div style={{ position: 'absolute', left: 0, right: 0, bottom: 86, display: 'flex', justifyContent: 'center' }}>
          <div style={{ padding: '10px 22px', borderRadius: 999, background: 'rgba(15,16,22,0.9)', border: '1px solid rgba(255,255,255,0.16)', fontFamily: FONT_MONO, fontSize: 13, color: '#e2e8f0' }}>
            SMART ROUTE: Direct Play → Remux → Adaptive HLS
          </div>
        </div>
      </PhaseWrap>
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 08 (64–70s, 360f): Engineering Without Compromise
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act08Engineering: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const scan = Math.round(interpolate(frame, [10, 140], [0, 1000], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic }));
  const cap = Math.round(interpolate(frame, [20, 160], [0, 20000], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic }));
  const cpu = interpolate(frame, [25, 165], [1.4, 0.05], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp', easing: easeOutCubic });

  const stats = [
    { val: `${scan.toLocaleString()}+`, label: 'FILES / SEC SCAN', sub: 'Incremental BLAKE3 indexing' },
    { val: `${cpu.toFixed(2)}%`, label: 'PAUSED IDLE CPU', sub: 'Native event-driven loop' },
    { val: `${cap.toLocaleString()}+`, label: 'LIBRARY CAPACITY', sub: 'SQLite WAL + FTS5 search' },
    { val: 'DIRECT', label: 'OPENGL + LIBMPV', sub: 'Pure Rust · Zero frame copy' },
  ];

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, padding: '80px 120px', justifyContent: 'center' }}>
      <LightSweep strength={0.18} />
      <KickerTitle kicker="NATIVE ARCHITECTURE" title="Engineered in Rust. Built for entertainment." top={68} size={48} />

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 22, marginTop: 120 }}>
        {stats.map((st, idx) => {
          const sp = spring({ frame: Math.max(0, frame - idx * 14), fps, config: { damping: 16, stiffness: 120 } });
          return (
            <div
              key={st.label}
              style={{
                padding: '34px 26px',
                borderRadius: 14,
                background: 'rgba(15,16,22,0.95)',
                border: '1px solid rgba(255,255,255,0.12)',
                textAlign: 'center',
                opacity: interpolate(sp, [0, 0.3], [0, 1], { extrapolateRight: 'clamp' }),
                transform: `translateY(${interpolate(sp, [0, 1], [22, 0])}px)`,
              }}
            >
              <div style={{ fontSize: 48, fontWeight: 500, color: idx === 3 ? COLORS.crimsonBright : '#fff', letterSpacing: '-1.5px', fontVariantNumeric: 'tabular-nums' }}>
                {st.val}
              </div>
              <div style={{ fontFamily: FONT_MONO, fontSize: 11, letterSpacing: '2px', color: '#cbd5e1', marginTop: 12 }}>{st.label}</div>
              <div style={{ fontSize: 13, color: COLORS.textDim, marginTop: 6 }}>{st.sub}</div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};

/* ═══════════════════════════════════════════════════════════════════════════
 * ACT 09 (70–75s, 300f): The Finale
 * ═══════════════════════════════════════════════════════════════════════════ */
export const Act09Finale: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const kick = beatPulse(frame, fps);

  const montage = ['movie_scene_1.png', 'poster_sci_fi.png', 'movie_scene_2.png', 'movie_scene_2.png', 'poster_noir.png'];
  const inMontage = frame < 72;
  const logoS = spring({ frame: Math.max(0, frame - 72), fps, config: { damping: 14, stiffness: 110 } });
  const flash = interpolate(frame, [72, 102], [0.45, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' });

  return (
    <AbsoluteFill style={{ background: '#050507', fontFamily: FONT_SANS, alignItems: 'center', justifyContent: 'center' }}>
      {inMontage ? (
        <Img src={staticFile(montage[Math.min(montage.length - 1, Math.floor(frame / 14))])} style={{ width: '100%', height: '100%', objectFit: 'cover', transform: `scale(${1.02 + (frame % 14) * 0.003})` }} />
      ) : (
        <>
          <AbsoluteFill style={{ background: '#fff', opacity: flash, pointerEvents: 'none' }} />
          <div style={{ transform: `scale(${interpolate(logoS, [0, 1], [0.85, 1]) + kick * 0.012})`, marginBottom: 24 }}>
            <Img src={staticFile('valor.png')} style={{ width: 138, height: 138, borderRadius: 30, boxShadow: '0 24px 80px rgba(0,0,0,0.85), 0 0 64px rgba(232,20,32,0.42)' }} />
          </div>
          <div style={{ fontSize: 88, fontWeight: 600, letterSpacing: '18px', paddingLeft: 18, color: '#fff', lineHeight: 1 }}>
            VALOR
          </div>
          <div style={{ marginTop: 18, fontSize: 28, fontWeight: 400, color: '#e2e8f0', letterSpacing: '-0.4px' }}>
            Not just a player. <span style={{ color: COLORS.crimsonBright }}>Your entire cinema.</span>
          </div>
          <div style={{ marginTop: 28, fontFamily: FONT_MONO, fontSize: 13, letterSpacing: '2.4px', color: '#cbd5e1', padding: '9px 22px', borderRadius: 999, background: 'rgba(255,255,255,0.06)', border: '1px solid rgba(255,255,255,0.14)' }}>
            FREE · OPEN SOURCE · NATIVE RUST · streamiteasy.xyz
          </div>
        </>
      )}
    </AbsoluteFill>
  );
};
