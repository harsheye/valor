import React from 'react';
import {
  AbsoluteFill,
  Audio,
  Composition,
  Img,
  registerRoot,
  useCurrentFrame,
} from 'remotion';
import {
  C,
  CinemaBackdrop,
  CropPhoto,
  CropVideo,
  CursorFX,
  FocusRing,
  FPS,
  GlassChip,
  HeroTitle,
  ImpactFlare,
  ScanBeam,
  Stage3D,
  ValorLogo,
  asset,
  beatPulse,
  clamp,
  easeOutCubic,
  easeOutExpo,
  pop,
  pos,
  rootAsset,
  smooth,
} from './vfx';

// Exact frame boundaries synced 1:1 with score_v2.mjs CUTS (45.0s @ 60fps = 2700 frames)
const CUT_SEC = [0, 3.2, 7.6, 10.8, 14.8, 19.2, 22.6, 26.2, 29.4, 32.2, 35.6, 39.8];
const STARTS = CUT_SEC.map((s) => Math.round(s * FPS));
const TOTAL_FRAMES = 2700;

const PALETTE: [string, string][] = [
  ['#9b112f', '#24124a'], // 0 Cold open
  ['#a80f24', '#161b3a'], // 1 Netflix redesign
  ['#6e3410', '#1e1638'], // 2 Browse & Search
  ['#4f28a8', '#14244a'], // 3 ZIP Episode Picker
  ['#096b8f', '#3b185f'], // 4 15x Parallel Engine
  ['#065a7a', '#162848'], // 5 Magnet constellation
  ['#8c1430', '#1b1636'], // 6 Next Episode end screen
  ['#3c2485', '#0b4a6e'], // 7 Servers & Share
  ['#5f2378', '#0d4e5f'], // 8 TMDB & Smart Links
  ['#801638', '#42207a'], // 9 Theme Morph
  ['#7c2c14', '#18406b'], // 10 Rapid Pro Suite
  ['#980e28', '#22143e'], // 11 What's New & Finale
];

/* ── Small vector icons ────────────────────────────────────────────────── */
const IconSvg: React.FC<{ kind: 'zip' | 'magnet' | 'folder' | 'play' | 'spark'; color: string; size?: number }> = ({
  kind,
  color,
  size = 26,
}) => {
  const paths: Record<string, string> = {
    zip: 'M6 2h9l5 5v15H6z M14 2v6h6 M11 8v2m0 2v2m0 2v2',
    magnet: 'M6 4v9a6 6 0 0012 0V4h-4v9a2 2 0 01-4 0V4z M6 8h4m4 0h4',
    folder: 'M3 7a2 2 0 012-2h5l2 2h7a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2z',
    play: 'M7 4l13 8-13 8z',
    spark: 'M12 2l2.4 7.2L22 12l-7.6 2.8L12 22l-2.4-7.2L2 12l7.6-2.8z',
  };
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none">
      <path
        d={paths[kind]}
        stroke={color}
        strokeWidth={2.2}
        strokeLinecap="round"
        strokeLinejoin="round"
        fill={kind === 'play' || kind === 'spark' ? color : 'none'}
      />
    </svg>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 0 (0.0 – 3.2s, 192f): Cold Open Vortex → Valor v1.1.4 Reveal
 * ══════════════════════════════════════════════════════════════════════════ */
const Act0Open: React.FC<{ t: number }> = ({ t }) => {
  const kick = beatPulse(t);
  const collapse = smooth(t - 62, 24);
  const reveal = pop(t - 78, 14, 210);
  const chips = [
    { label: '4K HDR', col: C.amber, ang: -0.6, r: 530 },
    { label: 'ZIP STREAM', col: C.red, ang: 0.35, r: 560 },
    { label: 'MAGNET', col: C.cyan, ang: 1.55, r: 440 },
    { label: 'PLEX', col: C.purple, ang: 2.55, r: 550 },
    { label: 'JELLYFIN', col: '#5aaeff', ang: 3.45, r: 560 },
    { label: 'MKV · DV', col: C.green, ang: 4.55, r: 455 },
  ];

  return (
    <AbsoluteFill>
      {/* Subtle rotating orbital rings */}
      <svg width={1920} height={1080} style={{ position: 'absolute', inset: 0 }}>
        {[0, 1, 2].map((j) => (
          <ellipse
            key={j}
            cx={960}
            cy={430}
            rx={(410 + j * 155) * (1 - collapse * 0.25) + kick * 18}
            ry={(150 + j * 55) * (1 - collapse * 0.25) + kick * 6}
            fill="none"
            stroke={j === 1 ? 'rgba(76,232,255,0.22)' : 'rgba(255,82,104,0.28)'}
            strokeWidth={j === 0 ? 2.5 : 1.5}
            transform={`rotate(${-14 + t * (0.2 + j * 0.08)} 960 430)`}
          />
        ))}
      </svg>

      {/* Shockwave burst when logo locks in */}
      {t >= 76 && t < 150 && (
        <div
          style={{
            ...pos(960 - 400, 430 - 400),
            width: 800,
            height: 800,
            borderRadius: '50%',
            border: `4px solid ${C.red}`,
            boxShadow: `0 0 80px ${C.red}`,
            transform: `scale(${0.22 + easeOutExpo(t - 76, 48) * 2.1})`,
            opacity: Math.max(0, 1 - (t - 76) / 48) * 0.9,
          }}
        />
      )}

      {/* Orbiting source chips collapsing into the Valor mark */}
      {chips.map((ch, idx) => {
        const a = ch.ang + t * 0.018 + collapse * 1.4;
        const rad = ch.r * (1 - collapse * 0.92);
        const cx = 960 + Math.cos(a) * rad;
        const cy = 430 + Math.sin(a) * (rad * 0.42);
        const op = smooth(t - idx * 3, 9) * (1 - collapse);
        return (
          <div
            key={ch.label}
            style={{
              ...pos(cx - 88, cy - 26),
              width: 176,
              height: 52,
              borderRadius: 16,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              gap: 9,
              background: 'rgba(14,14,24,0.88)',
              border: `1.5px solid ${ch.col}88`,
              boxShadow: `0 0 28px ${ch.col}33, 0 14px 30px rgba(0,0,0,0.6)`,
              fontSize: 17,
              fontWeight: 750,
              letterSpacing: '0.09em',
              color: '#fff',
              opacity: op,
              transform: `scale(${(1 - collapse * 0.65) * (0.9 + 0.1 * pop(t - idx * 3))})`,
            }}
          >
            <span style={{ width: 8, height: 8, borderRadius: 99, background: ch.col, boxShadow: `0 0 12px ${ch.col}` }} />
            {ch.label}
          </div>
        );
      })}

      {/* Center hero logo */}
      <div
        style={{
          ...pos(960 - 115, 392 - 115),
          transform: `scale(${pop(t - 10, 14, 190) * 0.72 + reveal * 0.34 + kick * 0.025})`,
          opacity: smooth(t - 8, 10),
        }}
      >
        <ValorLogo size={230} glow={0.62 + kick * 0.25} />
      </div>

      {/* Headline & version badge */}
      <HeroTitle
        t={t - 14}
        kicker="VALOR DESKTOP  ·  v1.1.4"
        text="Your library. Your cinema."
        sub="Local files, remote ZIPs, magnets & servers — rebuilt in Rust."
        top={608}
        size={106}
        accent={C.red}
      />

      <ImpactFlare t={t - 88} color={C.red} y={392} strength={0.8} />
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 1 (3.2 – 7.6s, 264f): Redesigned Netflix Pages
 * Gliding underline tabs, scrolling hero backdrop, ambient wash, side resume pill
 * ══════════════════════════════════════════════════════════════════════════ */
const Act1Netflix: React.FC<{ t: number }> = ({ t }) => {
  const tabIdx = t < 75 ? 0 : t < 150 ? 1 : 2;
  const tabX = [0, 118, 240][tabIdx];
  const tabTarget = tabIdx * 120;
  const slidePos = (t < 75 ? 0 : t < 150 ? easeOutExpo(t - 75, 18) : 1 + easeOutExpo(t - 150, 18)) * 120;
  const heroes = [
    { src: 'movie_scene_1.png', title: 'ORBITAL DRIFT', meta: '2026  ·  4K DV  ·  Sci-Fi', desc: 'A deep-city salvage pilot intercepts a ghost broadcast above the rain line.', wash: '#2b1218', progress: 0.64 },
    { src: 'movie_scene_2.png', title: 'COASTAL LINE', meta: '2026  ·  HDR10+  ·  Thriller', desc: 'One midnight run along the ridge before the border closes at dawn.', wash: '#102438', progress: 0.38 },
    { src: 'theme-netflix.png', title: 'VIGILANTE', meta: 'Series  ·  8.5 ★  ·  Action', desc: 'Resume where you left off with subtitles, audio tracks and warm cache ready.', wash: '#2b1015', progress: 0.78 },
  ];
  const curHero = heroes[tabIdx];
  const heroPan = -((t % 120) / 120) * 60;
  const pillIn = pop(t - 122, 14, 230);

  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="NEW IN v1.1.4  ·  REDESIGN"
        text="Netflix pages, reborn."
        sub="Gliding underline tabs, scrolling hero backdrops, ambient washes & side resume pill."
        top={44}
        size={82}
        accent={C.red}
      />

      <Stage3D x={175} y={248} w={1570} h={735} t={t} rx={4.5} ry={-3.5} glow={C.red} radius={26}>
        {/* Ambient wash matching active hero */}
        <div style={{ position: 'absolute', inset: 0, background: `linear-gradient(145deg, ${curHero.wash}, #06060b 62%)` }} />

        {/* Scrolling hero backdrop */}
        <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: 500, overflow: 'hidden' }}>
          <Img
            src={rootAsset(curHero.src)}
            style={{
              width: '112%',
              height: '112%',
              objectFit: 'cover',
              transform: `translate(${heroPan}px, -12px) scale(${1.03 + 0.04 * smooth(t % 90, 90)})`,
              filter: 'brightness(0.86) contrast(1.06)',
            }}
          />
          {/* Smooth side & bottom fades */}
          <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(90deg, #06060b 0%, rgba(6,6,11,0.72) 28%, transparent 64%, rgba(6,6,11,0.82) 100%)' }} />
          <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(180deg, rgba(6,6,11,0.68) 0%, transparent 22%, transparent 52%, #06060b 100%)' }} />
        </div>

        {/* Redesigned top header with gliding underline tabs */}
        <div style={{ ...pos(0, 0), right: 0, height: 78, display: 'flex', alignItems: 'center', padding: '0 44px', gap: 38, zIndex: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
            <Img src={rootAsset('valor.png')} style={{ width: 32, height: 32, borderRadius: 8 }} />
            <span style={{ fontSize: 22, fontWeight: 800, letterSpacing: '-0.03em' }}>Valor</span>
          </div>
          <div style={{ position: 'relative', display: 'flex', alignItems: 'center', gap: 0, marginLeft: 18 }}>
            {['Home', 'Movies', 'Series', 'Playlists'].map((tab, i) => (
              <div
                key={tab}
                style={{
                  width: 120,
                  textAlign: 'center',
                  fontSize: 19,
                  fontWeight: tabIdx === i ? 750 : 500,
                  color: tabIdx === i ? '#fff' : '#a8acb8',
                  paddingBottom: 10,
                }}
              >
                {tab}
              </div>
            ))}
            {/* Gliding crimson underline indicator */}
            <div
              style={{
                position: 'absolute',
                left: slidePos + 20,
                bottom: 0,
                width: 80,
                height: 3.5,
                borderRadius: 99,
                background: C.red,
                boxShadow: `0 0 16px ${C.red}`,
              }}
            />
          </div>
          <div style={{ marginLeft: 'auto', display: 'flex', gap: 10 }}>
            <div style={{ padding: '7px 14px', borderRadius: 999, background: 'rgba(255,255,255,0.1)', fontSize: 14, fontWeight: 600, color: '#ddd' }}>⌘K Search</div>
          </div>
        </div>

        {/* Hero text overlay */}
        <div style={{ ...pos(60, 214), width: 690, zIndex: 10 }}>
          <div style={{ fontSize: 15, fontWeight: 700, letterSpacing: '0.16em', color: C.red, marginBottom: 10 }}>FEATURED · {curHero.meta}</div>
          <div style={{ fontSize: 66, fontWeight: 850, letterSpacing: '-0.04em', lineHeight: 0.98, color: '#fff', textShadow: '0 8px 32px rgba(0,0,0,0.85)' }}>
            {curHero.title}
          </div>
          <div style={{ fontSize: 20, color: '#d4d8e4', marginTop: 14, lineHeight: 1.4, maxWidth: 580 }}>{curHero.desc}</div>
          <div style={{ display: 'flex', gap: 14, marginTop: 24, alignItems: 'center' }}>
            <div style={{ padding: '13px 30px', borderRadius: 10, background: '#fff', color: '#090910', fontSize: 19, fontWeight: 800, display: 'inline-flex', alignItems: 'center', gap: 10 }}>
              <IconSvg kind="play" color="#090910" size={18} /> Resume
            </div>
            <div style={{ padding: '13px 24px', borderRadius: 10, background: 'rgba(255,255,255,0.14)', border: '1px solid rgba(255,255,255,0.2)', fontSize: 18, fontWeight: 650 }}>
              Details
            </div>
          </div>
        </div>

        {/* Side Resume Pill sliding in from right */}
        <div
          style={{
            position: 'absolute',
            right: 26,
            top: 235,
            display: 'flex',
            alignItems: 'center',
            gap: 12,
            padding: '12px 20px',
            borderRadius: 999,
            background: 'rgba(18,18,26,0.92)',
            border: '1.5px solid rgba(48,209,88,0.6)',
            boxShadow: '0 14px 38px rgba(0,0,0,0.75), 0 0 28px rgba(48,209,88,0.25)',
            transform: `translateX(${(1 - pillIn) * 260}px)`,
            opacity: smooth(t - 122, 10),
            zIndex: 20,
          }}
        >
          <span style={{ width: 10, height: 10, borderRadius: 99, background: C.green, boxShadow: `0 0 12px ${C.green}` }} />
          <div>
            <div style={{ fontSize: 12, color: C.green, fontWeight: 700, letterSpacing: '0.1em' }}>RESUME READY</div>
            <div style={{ fontSize: 17, fontWeight: 750, color: '#fff' }}>S01E03 · 18:42 left</div>
          </div>
        </div>

        {/* Bottom borderless poster cards row */}
        <div style={{ ...pos(60, 495), right: 40, zIndex: 10 }}>
          <div style={{ fontSize: 20, fontWeight: 750, color: '#eef', marginBottom: 14 }}>Continue watching</div>
          <div style={{ display: 'flex', gap: 18 }}>
            {[
              { img: 'movie_scene_1.png', isBoard: false, label: 'Orbital Drift', prog: 0.64 },
              { img: 'movie_scene_2.png', isBoard: false, label: 'Coastal Line', prog: 0.38 },
              { img: 'night.png', isBoard: true, label: 'Night Tide', prog: 0.82 },
              { img: 'poster_sci_fi.png', isBoard: false, label: 'Solstice', prog: 0.45 },
              { img: 'poster_noir.png', isBoard: false, label: 'Night Alley', prog: 0.2 },
            ].map((card, i) => {
              const cp = pop(t - 10 - i * 4, 15, 220);
              return (
                <div
                  key={card.label}
                  style={{
                    position: 'relative',
                    width: 280,
                    height: 158,
                    borderRadius: 14,
                    overflow: 'hidden',
                    transform: `translateY(${(1 - cp) * 32}px)`,
                    boxShadow: i === tabIdx ? `0 0 0 2.5px ${C.red}, 0 18px 36px rgba(0,0,0,0.8)` : '0 14px 30px rgba(0,0,0,0.6)',
                  }}
                >
                  <Img src={card.isBoard ? asset(card.img) : rootAsset(card.img)} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
                  <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(180deg, transparent 48%, rgba(0,0,0,0.88))' }} />
                  <div style={{ ...pos(14, 118), fontSize: 16, fontWeight: 700 }}>{card.label}</div>
                  <div style={{ position: 'absolute', left: 14, right: 14, bottom: 10, height: 3.5, borderRadius: 99, background: 'rgba(255,255,255,0.2)' }}>
                    <div style={{ width: `${card.prog * 100}%`, height: '100%', borderRadius: 99, background: C.red }} />
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </Stage3D>

      {/* Subtle cursor tap moving between tabs */}
      {t >= 48 && t < 170 && (
        <CursorFX
          x={t < 110 ? 375 + 120 * smooth(t - 52, 20) : 495 + 120 * smooth(t - 125, 20)}
          y={292}
          clickT={t < 110 ? t - 75 : t - 150}
          color={C.red}
        />
      )}
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 2 (7.6 – 10.8s, 192f): Browse This PC & Instant Search
 * ══════════════════════════════════════════════════════════════════════════ */
const Act2BrowseFind: React.FC<{ t: number; start: number }> = ({ t, start }) => {
  const switchFind = t >= 82;
  const q = smooth(t - 134, 24);
  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="LOCAL LIBRARY"
        text={switchFind ? 'Scan it. Find it.' : 'Browse This PC.'}
        sub={switchFind ? 'Instant fuzzy search across thousands of local & remote titles.' : 'Point Valor at any drive or folder — instant thumbnails & metadata.'}
        top={52}
        size={88}
        accent={C.amber}
      />

      {!switchFind ? (
        <>
          <Stage3D x={250} y={258} w={1420} h={740} t={t} rx={4} ry={-4} glow={C.amber}>
            <CropPhoto src="devices2" l={58} top={58} z={1.98} />
          </Stage3D>
          <FocusRing x={275} y={482} w={575} h={382} t={t - 22} color={C.amber} radius={22} />
          <CursorFX x={1150 - 520 * smooth(t - 6, 34)} y={840 - 155 * smooth(t - 6, 34)} clickT={t - 44} color={C.amber} />
        </>
      ) : (
        <>
          <Stage3D x={198} y={266} w={1524} h={710} t={t - 82} rx={3.5} ry={3.5} glow={C.red} enterDir="right">
            <CropVideo src="find" from={start + 82} seek={0.55} rate={1.95} l={43 + 272 * q} top={0} z={1.99 + 0.36 * q} />
            <ScanBeam x={0} y={0} w={1524} h={710} p={clamp((t - 84) / 28)} color={C.amber} />
          </Stage3D>
          <FocusRing x={338} y={698} w={1242} h={108} t={t - 138} color={C.red} />
          <GlassChip x={1500} y={196} label="MATCH" value="18 ms" color={C.green} t={t - 130} />
        </>
      )}
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 3 (10.8 – 14.8s, 240f): Compact ZIP Episode Picker (v1.1.4 Hero!)
 * Shimmer skeleton morph → borderless TMDB poster, live search + spelling fix,
 * green watched tiles, multi-link selector with URL + "Last used" badge
 * ══════════════════════════════════════════════════════════════════════════ */
const Act3ZipPicker: React.FC<{ t: number }> = ({ t }) => {
  const morphed = t >= 42;
  const searchStr = 'solstce';
  const typed = searchStr.slice(0, Math.floor(clamp((t - 78) / 34) * searchStr.length));
  const showSuggest = t >= 122;
  const shimmerX = ((t * 14) % 900) - 200;

  const episodes = [
    { ep: 'S01E01', title: 'First Signal', size: '1.84 GB', watched: true },
    { ep: 'S01E02', title: 'Low Orbit', size: '2.12 GB', watched: true },
    { ep: 'S01E03', title: 'Red Horizon', size: '1.95 GB', watched: true },
    { ep: 'S01E04', title: 'Cold Burn', size: '2.08 GB', watched: false },
    { ep: 'S01E05', title: 'Breakwater', size: '2.31 GB', watched: false },
  ];

  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="NEW IN v1.1.4  ·  ZIP EPISODE PICKER"
        text="Compact. Instant. Smart."
        sub="Shimmer morph, borderless TMDB poster, spelling suggestions & green watched tiles."
        top={44}
        size={84}
        accent={C.purple}
      />

      <Stage3D x={170} y={248} w={1580} h={735} t={t} rx={4} ry={-2.5} glow={C.purple} radius={26}>
        <div style={{ position: 'absolute', inset: 0, background: 'radial-gradient(circle at 18% 25%, #2a1858, #0c0c14 58%, #07070c)' }} />

        {/* Left: Borderless TMDB poster card morphing from shimmer skeleton */}
        <div style={{ ...pos(48, 48), width: 390, height: 638, borderRadius: 22, overflow: 'hidden', background: '#161622', boxShadow: '0 24px 60px rgba(0,0,0,0.75)' }}>
          {!morphed ? (
            <div style={{ position: 'absolute', inset: 0, background: '#1b1b28' }}>
              <div
                style={{
                  position: 'absolute',
                  inset: 0,
                  background: `linear-gradient(105deg, transparent ${shimmerX - 180}px, rgba(255,255,255,0.12) ${shimmerX}px, transparent ${shimmerX + 180}px)`,
                }}
              />
              <div style={{ ...pos(28, 460), width: 220, height: 28, borderRadius: 8, background: 'rgba(255,255,255,0.08)' }} />
              <div style={{ ...pos(28, 504), width: 310, height: 18, borderRadius: 6, background: 'rgba(255,255,255,0.06)' }} />
              <div style={{ ...pos(28, 534), width: 170, height: 18, borderRadius: 6, background: 'rgba(255,255,255,0.06)' }} />
            </div>
          ) : (
            <div style={{ position: 'absolute', inset: 0, opacity: smooth(t - 42, 12), transform: `scale(${1.06 - 0.06 * easeOutExpo(t - 42, 18)})` }}>
              <Img src={rootAsset('poster_sci_fi.png')} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
              <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(180deg, transparent 42%, rgba(8,8,14,0.94) 90%)' }} />
              <div style={{ ...pos(26, 48), padding: '6px 12px', borderRadius: 8, background: 'rgba(138,92,255,0.9)', fontSize: 13, fontWeight: 800, letterSpacing: '0.1em' }}>TMDB MATCH</div>
              <div style={{ ...pos(26, 492), fontSize: 40, fontWeight: 850, letterSpacing: '-0.03em' }}>Solstice</div>
              <div style={{ ...pos(26, 542), fontSize: 16, color: '#cbd2e2' }}>2026 · 1080p WEB-DL · 12 Episodes</div>
              <div style={{ ...pos(26, 578), display: 'flex', gap: 10 }}>
                <span style={{ padding: '6px 12px', borderRadius: 99, background: 'rgba(48,209,88,0.22)', border: '1px solid rgba(48,209,88,0.6)', fontSize: 13, fontWeight: 700, color: C.green }}>3 watched</span>
                <span style={{ padding: '6px 12px', borderRadius: 99, background: 'rgba(255,255,255,0.12)', fontSize: 13, fontWeight: 600 }}>NO EXTRACT</span>
              </div>
            </div>
          )}
        </div>

        {/* Right: Search bar + spelling suggestion + episode tiles + multi-link card */}
        <div style={{ ...pos(480, 48), width: 1052 }}>
          {/* Search box */}
          <div style={{ height: 64, borderRadius: 16, background: 'rgba(255,255,255,0.06)', border: `1.5px solid ${t >= 78 ? C.purple : 'rgba(255,255,255,0.14)'}`, display: 'flex', alignItems: 'center', padding: '0 22px', gap: 14, boxShadow: t >= 78 ? `0 0 28px ${C.purple}33` : 'none' }}>
            <svg width={22} height={22} viewBox="0 0 24 24" fill="none"><circle cx={11} cy={11} r={7} stroke={C.purple} strokeWidth={2.4} /><path d="M16.5 16.5L21 21" stroke={C.purple} strokeWidth={2.4} strokeLinecap="round" /></svg>
            <span style={{ fontSize: 23, fontWeight: 600, color: typed ? '#fff' : '#6c7288', fontFamily: 'Menlo, monospace' }}>
              {typed || 'Search episodes in archive...'}
              {t >= 75 && Math.floor(t / 12) % 2 === 0 && <span style={{ color: C.purple }}>|</span>}
            </span>
            {showSuggest && (
              <div style={{ marginLeft: 'auto', padding: '6px 14px', borderRadius: 99, background: 'rgba(157,109,255,0.22)', border: '1px solid rgba(157,109,255,0.65)', fontSize: 15, color: '#e6d8ff', fontWeight: 650 }}>
                Did you mean <strong style={{ color: '#fff' }}>Solstice</strong>?
              </div>
            )}
          </div>

          {/* Episode grid tiles — shimmering skeleton before morph, green watched tiles after! */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12, marginTop: 22 }}>
            {!morphed
              ? [0, 1, 2, 3, 4].map((idx) => (
                  <div
                    key={idx}
                    style={{
                      position: 'relative',
                      height: 76,
                      borderRadius: 15,
                      overflow: 'hidden',
                      background: 'rgba(255,255,255,0.045)',
                      border: '1px solid rgba(255,255,255,0.08)',
                    }}
                  >
                    <div
                      style={{
                        position: 'absolute',
                        inset: 0,
                        background: `linear-gradient(105deg, transparent ${shimmerX - 180}px, rgba(157,109,255,0.14) ${shimmerX}px, transparent ${shimmerX + 180}px)`,
                      }}
                    />
                    <div style={{ ...pos(22, 16), width: 44, height: 44, borderRadius: 12, background: 'rgba(255,255,255,0.08)' }} />
                    <div style={{ ...pos(84, 20), width: 260 + (idx % 2) * 90, height: 18, borderRadius: 6, background: 'rgba(255,255,255,0.09)' }} />
                    <div style={{ ...pos(84, 46), width: 150, height: 12, borderRadius: 5, background: 'rgba(255,255,255,0.05)' }} />
                  </div>
                ))
              : episodes.map((ep, idx) => {
              const epPop = pop(t - 48 - idx * 5, 16, 220);
              const greenLit = ep.watched && t >= 66 + idx * 8;
              return (
                <div
                  key={ep.ep}
                  style={{
                    height: 76,
                    borderRadius: 15,
                    padding: '0 22px',
                    display: 'flex',
                    alignItems: 'center',
                    gap: 18,
                    background: greenLit
                      ? 'linear-gradient(90deg, rgba(48,209,88,0.22), rgba(48,209,88,0.06))'
                      : idx === 3 && t >= 150
                        ? 'rgba(157,109,255,0.2)'
                        : 'rgba(255,255,255,0.045)',
                    border: greenLit
                      ? '1.5px solid rgba(48,209,88,0.68)'
                      : idx === 3 && t >= 150
                        ? `1.5px solid ${C.purple}`
                        : '1px solid rgba(255,255,255,0.1)',
                    transform: `translateX(${(1 - epPop) * 50}px)`,
                    opacity: smooth(t - 46 - idx * 4, 8),
                    boxShadow: greenLit ? '0 0 24px rgba(48,209,88,0.14)' : 'none',
                  }}
                >
                  <div
                    style={{
                      width: 44,
                      height: 44,
                      borderRadius: 12,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      background: greenLit ? C.green : idx === 3 ? C.purple : 'rgba(255,255,255,0.09)',
                    }}
                  >
                    {greenLit ? (
                      <svg width={22} height={22} viewBox="0 0 24 24" fill="none"><path d="M5 12.5l4.5 4.5L19 7" stroke="#06140a" strokeWidth={3} strokeLinecap="round" strokeLinejoin="round" /></svg>
                    ) : (
                      <IconSvg kind="play" color="#fff" size={18} />
                    )}
                  </div>
                  <div style={{ flex: 1 }}>
                    <div style={{ fontSize: 21, fontWeight: 750, color: '#fff' }}>{ep.ep} · {ep.title}</div>
                    <div style={{ fontSize: 14, color: greenLit ? '#8ef5a8' : '#8b92a8', fontWeight: 600 }}>
                      {greenLit ? 'Watched' : 'Ready to stream'} · {ep.size}
                    </div>
                  </div>
                  {greenLit && (
                    <span style={{ padding: '5px 12px', borderRadius: 99, background: 'rgba(48,209,88,0.2)', color: C.green, fontSize: 13, fontWeight: 800 }}>WATCHED</span>
                  )}
                </div>
              );
            })}
          </div>

          {/* Multi-link selector bar with URL + Last used badge */}
          <div
            style={{
              marginTop: 22,
              padding: '16px 22px',
              borderRadius: 16,
              background: 'rgba(12,13,22,0.9)',
              border: '1.5px solid rgba(76,232,255,0.38)',
              display: 'flex',
              alignItems: 'center',
              gap: 16,
              opacity: smooth(t - 102, 12),
              transform: `translateY(${(1 - pop(t - 102)) * 22}px)`,
            }}
          >
            <IconSvg kind="zip" color={C.cyan} size={24} />
            <div style={{ flex: 1, fontFamily: 'Menlo, monospace', fontSize: 17, color: '#cdeeff', overflow: 'hidden', whiteSpace: 'nowrap' }}>
              https://cdn.example/archives/solstice-s01-full.zip
            </div>
            <span style={{ padding: '6px 14px', borderRadius: 99, background: 'rgba(76,232,255,0.18)', border: '1px solid rgba(76,232,255,0.55)', fontSize: 14, fontWeight: 750, color: C.cyan }}>
              Last used · 2m ago
            </span>
          </div>
        </div>
      </Stage3D>
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 4 (14.8 – 19.2s, 264f): 15× Parallel Engine + 5-Min Warm Cache + Seek Cancel
 * ══════════════════════════════════════════════════════════════════════════ */
const Act4Engine: React.FC<{ t: number; start: number }> = ({ t, start }) => {
  const seekHit = t >= 126; // Exact SUB_HITS @ 16.9s
  const conns = Math.min(15, 1 + Math.floor(easeOutCubic(t - 12, 66) * 14));
  const cacheMin = Math.min(5.0, (easeOutCubic(t - 18, 120) * 5.0));
  const speed = seekHit ? 94.6 : 12.4 + conns * 4.8;

  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="NEW IN v1.1.4  ·  REMOTE ENGINE"
        text="15× parallel. Zero wait."
        sub="32 MiB coalesced spans, 5-min warm cache, instant seek cancellation & restart resume."
        top={44}
        size={84}
        accent={C.cyan}
      />

      {/* Left: Live streaming video in 3D frame */}
      <Stage3D x={96} y={266} w={760} h={432} t={t} rx={4} ry={6} glow={seekHit ? C.red : C.cyan} radius={24}>
        <CropVideo src="sunset" from={start} seek={0} rate={0.55} w={760} h={432} />
        <div style={{ ...pos(18, 18), display: 'flex', gap: 10 }}>
          <span style={{ padding: '7px 14px', borderRadius: 99, background: 'rgba(6,8,14,0.82)', border: `1px solid ${C.cyan}88`, fontSize: 15, fontWeight: 750, color: C.cyan }}>
            ● {conns} / 15 CONNS
          </span>
          <span style={{ padding: '7px 14px', borderRadius: 99, background: 'rgba(6,8,14,0.82)', border: '1px solid rgba(48,209,88,0.65)', fontSize: 15, fontWeight: 750, color: C.green }}>
            {speed.toFixed(1)} MB/s
          </span>
        </div>
        {seekHit && t < 164 && (
          <div style={{ ...pos(20, 326), padding: '10px 18px', borderRadius: 12, background: 'rgba(255,52,75,0.92)', fontSize: 17, fontWeight: 800, boxShadow: `0 0 32px ${C.red}` }}>
            ⚡ SEEK → CANCELLED STALE REQUESTS (0 ms)
          </div>
        )}
      </Stage3D>

      {/* Bottom-left metric chips aligned cleanly 2×2 to 760px width */}
      <div style={{ ...pos(96, 732), width: 760, display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 16 }}>
        {[
          { label: 'Coalesced spans', value: '32 MiB', color: C.cyan, d: 18 },
          { label: '403 fallback', value: 'Bounded', color: C.amber, d: 26 },
          { label: 'Restart resume', value: 'Warm ZIP', color: C.green, d: 34 },
          { label: 'Range header', value: 'If-Range', color: C.purple, d: 42 },
        ].map((chip) => {
          const cp = pop(t - chip.d, 15, 240);
          return (
            <div
              key={chip.label}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                padding: '15px 22px',
                borderRadius: 15,
                background: 'rgba(13, 14, 22, 0.88)',
                border: `1px solid ${chip.color}66`,
                boxShadow: `0 12px 32px rgba(0,0,0,0.6), 0 0 24px ${chip.color}1e`,
                opacity: smooth(t - chip.d, 6),
                transform: `translateY(${(1 - cp) * 20}px)`,
              }}
            >
              <span style={{ display: 'flex', alignItems: 'center', gap: 10, fontSize: 18, fontWeight: 650, color: '#fff' }}>
                <span style={{ width: 9, height: 9, borderRadius: 99, background: chip.color, boxShadow: `0 0 12px ${chip.color}` }} />
                {chip.label}
              </span>
              <span style={{ fontSize: 17, fontWeight: 800, color: chip.color }}>{chip.value}</span>
            </div>
          );
        })}
      </div>

      {/* Right: Animated 15-lane parallel HTTP byte-range visualizer */}
      <Stage3D x={900} y={266} w={924} h={610} t={t} rx={3.5} ry={-5} glow={C.cyan} radius={24} enterDir="right">
        <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(155deg, #0b1426, #070912 65%)', padding: '26px 30px' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 18 }}>
            <div style={{ fontSize: 22, fontWeight: 800, color: '#fff' }}>HTTP Byte-Range Lanes</div>
            <div style={{ fontFamily: 'Menlo, monospace', fontSize: 16, color: C.cyan }}>
              {seekHit ? 'bytes=418,900,000–452,454,431' : 'bytes=5,084,749–38,639,181'}
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 11 }}>
            {Array.from({ length: 15 }, (_, lane) => {
              const active = lane < conns;
              const canceled = seekHit && t < 146 && lane >= 4 && lane % 2 === 0;
              const baseStart = seekHit ? ((lane * 5.2 + 34) % 72) : (lane * 5.7) % 68;
              const fill = active ? clamp(((t - 10 - lane * 3) % 85) / 48) * (16 + (lane % 3) * 6) : 0;
              const col = canceled ? C.red : lane < 2 ? C.green : C.cyan;
              return (
                <div key={lane} style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                  <span style={{ width: 32, fontFamily: 'Menlo, monospace', fontSize: 13, color: active ? col : '#47506a', fontWeight: 700 }}>
                    #{String(lane + 1).padStart(2, '0')}
                  </span>
                  <div style={{ flex: 1, height: 15, borderRadius: 99, background: 'rgba(255,255,255,0.06)', position: 'relative', overflow: 'hidden' }}>
                    {active && (
                      <div
                        style={{
                          position: 'absolute',
                          left: `${baseStart}%`,
                          width: `${fill}%`,
                          top: 0,
                          bottom: 0,
                          borderRadius: 99,
                          background: canceled ? C.red : `linear-gradient(90deg, ${col}55, ${col})`,
                          boxShadow: `0 0 14px ${col}aa`,
                        }}
                      />
                    )}
                  </div>
                </div>
              );
            })}
          </div>

          {/* 5-minute warm cache gauge */}
          <div style={{ marginTop: 26 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 8 }}>
              <span style={{ fontSize: 17, fontWeight: 700, color: '#dce8f5' }}>Persistent Warm Cache</span>
              <span style={{ fontFamily: 'Menlo, monospace', fontSize: 17, fontWeight: 800, color: C.green }}>
                {cacheMin.toFixed(1)} / 5.0 min warm
              </span>
            </div>
            <div style={{ height: 16, borderRadius: 99, background: 'rgba(255,255,255,0.08)', overflow: 'hidden' }}>
              <div
                style={{
                  width: `${(cacheMin / 5) * 100}%`,
                  height: '100%',
                  borderRadius: 99,
                  background: `linear-gradient(90deg, ${C.cyan}, ${C.green})`,
                  boxShadow: `0 0 22px ${C.green}88`,
                }}
              />
            </div>
          </div>
        </div>
      </Stage3D>

      <ImpactFlare t={t - 126} color={C.red} y={480} strength={0.7} />
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 5 (19.2 – 22.6s, 204f): Magnet to Episode Constellation
 * ══════════════════════════════════════════════════════════════════════════ */
const Act5Magnet: React.FC<{ t: number; start: number }> = ({ t, start }) => {
  const play = t >= 96;
  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="PEER STREAMING"
        text="Magnet to episode."
        sub="Stream directly from peers with instant playback handoff."
        top={48}
        size={88}
        accent={C.cyan}
      />

      {!play ? (
        <>
          <Stage3D x={108} y={260} w={680} h={690} t={t} rx={4} ry={5} glow={C.cyan} enterDir="left">
            <CropPhoto src="nestedpick" l={324} top={30} z={1.08} />
          </Stage3D>

          {/* Animated glowing peer constellation streams */}
          <svg width={1920} height={1080} style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}>
            {[0, 1, 2, 3, 4, 5].map((j) => {
              const sy = 310 + j * 106;
              return (
                <g key={j}>
                  <path
                    d={`M 830 ${sy} C 1100 ${sy}, 1220 600, 1525 600`}
                    stroke="rgba(76,232,255,0.34)"
                    strokeWidth={3}
                    fill="none"
                  />
                  <circle cx={830} cy={sy} r={14} fill={C.cyan} style={{ filter: 'drop-shadow(0 0 12px #4ce8ff)' }} />
                  {[0, 1, 2, 3].map((p) => {
                    const u = ((t * 1.45 + j * 13 + p * 22) % 88) / 88;
                    const x = 830 + 695 * u;
                    const ease = u * u * (3 - 2 * u);
                    const y = sy + (600 - sy) * ease;
                    return (
                      <rect
                        key={p}
                        x={x - 10}
                        y={y - 6}
                        width={20}
                        height={12}
                        rx={4}
                        fill="#8af2ff"
                        opacity={Math.sin(u * Math.PI)}
                      />
                    );
                  })}
                </g>
              );
            })}
          </svg>

          <div
            style={{
              ...pos(1485, 515),
              width: 170,
              height: 170,
              borderRadius: 34,
              background: 'rgba(10,16,28,0.9)',
              border: `2px solid ${C.cyan}`,
              boxShadow: `0 0 55px ${C.cyan}55`,
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'center',
              gap: 10,
              transform: `scale(${0.92 + 0.08 * beatPulse(t)})`,
            }}
          >
            <IconSvg kind="zip" color={C.cyan} size={58} />
            <span style={{ fontSize: 18, fontWeight: 750 }}>Solstice.zip</span>
          </div>
          <GlassChip x={930} y={880} label="Local test seed · Public speeds depend on available peers" color={C.cyan} t={t - 10} />
        </>
      ) : (
        <Stage3D x={200} y={248} w={1520} h={740} t={t - 96} rx={3} ry={0} glow={C.cyan} enterDir="zoom">
          <CropVideo src="moon" from={start + 96} seek={0} rate={0.45} w={1520} h={740} />
          <div style={{ ...pos(28, 28), padding: '10px 20px', borderRadius: 99, background: 'rgba(4,8,16,0.78)', border: `1px solid ${C.cyan}88`, fontSize: 18, fontWeight: 700, color: C.cyan }}>
            ● STREAMING LIVE · NIGHT TIDE
          </div>
        </Stage3D>
      )}
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 6 (22.6 – 26.2s, 216f): Netflix Next-Episode End Screen
 * Top-left live PiP cutout, circular 5s countdown ring, Watch Credits, 5-star rating
 * ══════════════════════════════════════════════════════════════════════════ */
const Act6EndScreen: React.FC<{ t: number; start: number }> = ({ t, start }) => {
  const secLeft = Math.max(0, 5 - (t / 42));
  const ringFrac = clamp(1 - t / 210);
  const circ = 2 * Math.PI * 24;
  const starsLit = Math.min(5, Math.floor(Math.max(0, t - 72) / 14) + (t >= 72 ? 1 : 0));

  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="NEW  ·  NEXT EPISODE EXPERIENCE"
        text="Binge, uninterrupted."
        sub="Live credits PiP, circular 5s countdown & instant star rating."
        top={44}
        size={84}
        accent={C.red}
      />

      <Stage3D x={175} y={248} w={1570} h={735} t={t} rx={4} ry={-2.5} glow={C.red} radius={26}>
        {/* Dimmed background video */}
        <CropVideo src="sunset" from={start} seek={0} rate={0.6} w={1570} h={735} filter="brightness(0.28) blur(7px) saturate(0.85)" />
        <div style={{ position: 'absolute', inset: 0, background: 'radial-gradient(circle at 74% 55%, rgba(229,9,20,0.18), rgba(6,6,10,0.82) 65%)' }} />

        {/* Top-left live video PiP cutout */}
        <div
          style={{
            ...pos(58, 52),
            width: 470,
            height: 266,
            borderRadius: 18,
            overflow: 'hidden',
            border: '2px solid rgba(255,255,255,0.28)',
            boxShadow: '0 22px 54px rgba(0,0,0,0.82)',
            transform: `scale(${0.88 + 0.12 * pop(t - 4, 15, 220)})`,
          }}
        >
          <CropVideo src="sunset" from={start} seek={0} rate={0.6} w={470} h={266} />
          <div style={{ ...pos(14, 198), padding: '5px 12px', borderRadius: 99, background: 'rgba(0,0,0,0.78)', border: '1px solid rgba(255,255,255,0.22)', fontSize: 13, fontWeight: 700 }}>Credits playing · Click to expand</div>
        </div>

        {/* Watch Credits button under PiP */}
        <div style={{ ...pos(58, 338), padding: '11px 22px', borderRadius: 10, background: 'rgba(255,255,255,0.12)', border: '1px solid rgba(255,255,255,0.22)', fontSize: 18, fontWeight: 650 }}>
          Watch Credits
        </div>

        {/* Right: Next Episode hero card */}
        <div style={{ ...pos(600, 142), width: 900 }}>
          <div style={{ fontSize: 16, fontWeight: 800, letterSpacing: '0.16em', color: C.red, marginBottom: 12 }}>UP NEXT · PRE-DECODED IN STANDBY</div>
          <div style={{ fontSize: 58, fontWeight: 850, letterSpacing: '-0.035em', lineHeight: 1.05 }}>
            S01E02 · Horizon
          </div>
          <div style={{ fontSize: 22, color: '#cbd2e2', marginTop: 14, lineHeight: 1.45, maxWidth: 740 }}>
            With the outer relay silent, Mara pushes into the midnight corridor to recover the last encrypted frame before orbit decay.
          </div>

          {/* Action button with animated circular 5s countdown ring */}
          <div style={{ display: 'flex', alignItems: 'center', gap: 22, marginTop: 34 }}>
            <div
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 16,
                padding: '14px 32px 14px 16px',
                borderRadius: 14,
                background: '#fff',
                color: '#090910',
                boxShadow: '0 14px 40px rgba(255,255,255,0.18)',
              }}
            >
              <svg width={58} height={58} viewBox="0 0 58 58">
                <circle cx={29} cy={29} r={24} stroke="rgba(0,0,0,0.14)" strokeWidth={5} fill="none" />
                <circle
                  cx={29}
                  cy={29}
                  r={24}
                  stroke={C.red}
                  strokeWidth={5}
                  fill="none"
                  strokeLinecap="round"
                  strokeDasharray={circ}
                  strokeDashoffset={circ * (1 - ringFrac)}
                  transform="rotate(-90 29 29)"
                />
                <text x={29} y={35} textAnchor="middle" fontSize={20} fontWeight={850} fill="#090910">
                  {Math.max(1, Math.ceil(secLeft))}
                </text>
              </svg>
              <span style={{ fontSize: 25, fontWeight: 850 }}>Next Episode</span>
            </div>

            <div style={{ fontSize: 18, color: '#a8b0c4', fontWeight: 600 }}>Instant standby swap · 0 ms reload</div>
          </div>

          {/* Interactive 0–5 Star rating */}
          <div style={{ marginTop: 48, display: 'flex', alignItems: 'center', gap: 18 }}>
            <span style={{ fontSize: 20, fontWeight: 650, color: '#c4cada' }}>Rate this episode</span>
            <div style={{ display: 'flex', gap: 10 }}>
              {[1, 2, 3, 4, 5].map((st) => {
                const lit = st <= starsLit;
                const sp = pop(t - 72 - (st - 1) * 14, 12, 280);
                return (
                  <svg
                    key={st}
                    width={42}
                    height={42}
                    viewBox="0 0 24 24"
                    style={{
                      transform: `scale(${lit ? 0.85 + 0.25 * sp : 1})`,
                      filter: lit ? `drop-shadow(0 0 12px ${C.amber})` : 'none',
                    }}
                  >
                    <path
                      d="M12 2.5l2.9 6.2 6.8.9-5 4.8 1.2 6.7L12 17.8 6.1 21.1l1.2-6.7-5-4.8 6.8-.9z"
                      fill={lit ? C.amber : 'rgba(255,255,255,0.14)'}
                      stroke={lit ? '#ffe28f' : 'rgba(255,255,255,0.28)'}
                      strokeWidth={1.3}
                    />
                  </svg>
                );
              })}
            </div>
          </div>
        </div>
      </Stage3D>
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 7 (26.2 – 29.4s, 192f): Servers & Valor Share
 * ══════════════════════════════════════════════════════════════════════════ */
const Act7Servers: React.FC<{ t: number; start: number }> = ({ t, start }) => {
  const plex = t >= 72 && t < 142;
  const grid = t >= 142;
  const sub = plex ? t - 72 : t;
  const rows = plex
    ? [['GET /library/sections', 'Plex libraries'], ['GET /library/sections/{id}/all', 'All titles']]
    : [['POST /Users/AuthenticateByName', 'AccessToken'], ['GET /Users/{id}/Items', 'Items[]']];

  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="ECOSYSTEM  ·  VALOR SHARE"
        text="Your servers, one player."
        sub="Connect Jellyfin, Plex, or share folders directly across your home network."
        top={48}
        size={84}
        accent={C.purple}
      />

      {!grid ? (
        <>
          <Stage3D x={100} y={286} w={820} h={555} t={sub} rx={4} ry={5} glow={plex ? C.amber : C.purple}>
            {sub < 46 ? (
              <CropVideo src={plex ? 'plex' : 'jelly'} from={plex ? start + 72 : start} seek={0.54} rate={1.85} l={149} top={293} z={1.54} />
            ) : (
              <CropPhoto src={plex ? 'pdone' : 'jdone'} l={149} top={293} z={1.54} />
            )}
          </Stage3D>
          <div style={{ ...pos(970, 326), width: 850, padding: '32px 38px', borderRadius: 24, background: 'rgba(12,13,24,0.88)', border: `1.5px solid ${plex ? C.amber : C.purple}66`, boxShadow: '0 24px 60px rgba(0,0,0,0.68)', fontFamily: 'Menlo, monospace' }}>
            <div style={{ fontSize: 16, fontWeight: 700, color: plex ? C.amber : C.cyan, marginBottom: 22, letterSpacing: '0.12em' }}>
              {plex ? '● PLEX PROTOCOL' : '● JELLYFIN PROTOCOL'}
            </div>
            {rows.map(([req, res], j) => (
              <div key={req} style={{ marginBottom: 38 }}>
                <div style={{ fontSize: 30, color: '#fff', fontWeight: 700, whiteSpace: 'nowrap' }}>
                  {req.slice(0, Math.floor(clamp((sub - 3 - j * 14) / 12) * req.length))}
                </div>
                <div style={{ fontSize: 27, color: plex ? C.amber : '#c69bff', marginTop: 10, opacity: smooth(sub - 12 - j * 14, 7) }}>
                  → {res}
                </div>
              </div>
            ))}
          </div>
          <GlassChip x={970} y={718} label="Valor Share compatibility mode" value="LAN READY" color={C.green} t={t - 8} />
        </>
      ) : (
        <Stage3D x={280} y={260} w={1360} h={640} t={t - 142} rx={3} ry={0} glow={C.purple} enterDir="zoom">
          <CropPhoto src="servergrid" l={58} top={0} z={2.56} />
        </Stage3D>
      )}
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 8 (29.4 – 32.2s, 168f): TMDB, IntroDB & Smart Direct-Link Toast
 * ══════════════════════════════════════════════════════════════════════════ */
const Act8Integrations: React.FC<{ t: number }> = ({ t }) => (
  <AbsoluteFill>
    <HeroTitle
      t={t}
      kicker="METADATA & SMART LINKS"
      text="TMDB, IntroDB & auto-tag."
      sub="Compact link toast + direct-link TMDB matcher right when playback starts."
      top={48}
      size={82}
      accent={C.purple}
    />
    <Stage3D x={110} y={258} w={1700} h={625} t={t} rx={4} ry={-2} glow={C.purple}>
      <CropPhoto src="integrations" l={64} top={58} z={1.48} />
      <ScanBeam x={0} y={0} w={1700} h={625} p={clamp((t - 8) / 48)} color={C.purple} />
    </Stage3D>
    <FocusRing x={130} y={544} w={808} h={88} t={t - 14} color={C.purple} />
    <FocusRing x={978} y={634} w={804} h={92} t={t - 42} color={C.cyan} />

    {/* Compact "Playing from link" toast (v1.1.2 polish!) */}
    <div
      style={{
        ...pos(130, 916),
        display: 'inline-flex',
        alignItems: 'center',
        gap: 14,
        padding: '12px 22px',
        borderRadius: 16,
        background: 'rgba(15,16,26,0.94)',
        border: '1.5px solid rgba(76,232,255,0.55)',
        boxShadow: '0 14px 40px rgba(0,0,0,0.7)',
        opacity: smooth(t - 58, 10),
        transform: `translateY(${(1 - pop(t - 58)) * 22}px)`,
      }}
    >
      <div style={{ width: 32, height: 32, borderRadius: 9, background: `${C.cyan}28`, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <IconSvg kind="play" color={C.cyan} size={16} />
      </div>
      <span style={{ fontSize: 20, fontWeight: 700, color: '#fff' }}>Playing from link</span>
      <span style={{ fontSize: 16, color: C.cyan, fontWeight: 700 }}>· Tag with TMDB?</span>
    </div>
    <GlassChip x={980} y={916} label="IntroDB" value="Skip Intro Ready" color={C.purple} t={t - 70} />
  </AbsoluteFill>
);

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 9 (32.2 – 35.6s, 204f): Theme Morph Studio (4 rapid prism wipes)
 * ══════════════════════════════════════════════════════════════════════════ */
const Act9Themes: React.FC<{ t: number; start: number }> = ({ t, start }) => {
  const idx = Math.min(3, Math.floor(t / 51));
  const local = t - idx * 51;
  const themes = [
    { name: 'Theme Studio', color: C.purple, kind: 'photo' as const, src: 'themes' },
    { name: 'Netflix', color: C.red, kind: 'photo' as const, src: 'skin4' },
    { name: 'VLC Classic', color: C.amber, kind: 'photo' as const, src: 'skin8' },
    { name: 'Custom Default', color: C.cyan, kind: 'photo' as const, src: 'skin2' },
  ];
  const cur = themes[idx];

  return (
    <AbsoluteFill>
      <HeroTitle
        t={t}
        kicker="MAKE IT YOURS"
        text="Switch your theme."
        sub="Instant skin morphing across every panel, accent & player bar."
        top={44}
        size={86}
        accent={cur.color}
      />
      <Stage3D x={256} y={248} w={1408} h={726} t={local} rx={3.5} ry={idx % 2 === 0 ? -3.5 : 3.5} glow={cur.color} enterDir={idx % 2 === 0 ? 'left' : 'right'}>
        <Img src={asset(cur.src + '.png')} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
        <ScanBeam x={0} y={0} w={1408} h={726} p={clamp(local / 22)} color={cur.color} />
      </Stage3D>

      {/* Bottom theme indicator pills */}
      <div style={{ ...pos(0, 998), width: 1920, display: 'flex', justifyContent: 'center', gap: 18 }}>
        {themes.map((th, i) => (
          <div
            key={th.name}
            style={{
              padding: '9px 22px',
              borderRadius: 999,
              background: i === idx ? `${th.color}30` : 'rgba(255,255,255,0.06)',
              border: `1.5px solid ${i === idx ? th.color : 'rgba(255,255,255,0.14)'}`,
              color: i === idx ? '#fff' : '#8c93a8',
              fontSize: 20,
              fontWeight: 750,
              boxShadow: i === idx ? `0 0 24px ${th.color}55` : 'none',
            }}
          >
            {th.name}
          </div>
        ))}
      </div>
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 10 (35.6 – 39.8s, 252f): Rapid-Fire Pro Suite (4 × 63f snappy beats!)
 * HDR Tone Mapping → 10-Band EQ → Cast & SyncPlay → 4K DV Stats & Music
 * ══════════════════════════════════════════════════════════════════════════ */
const Act10ProSuite: React.FC<{ t: number; start: number }> = ({ t, start }) => {
  const beat = Math.min(3, Math.floor(t / 63));
  const u = t - beat * 63;
  const kick = beatPulse(t);

  if (beat === 0) {
    // HDR Tone Mapping with live vibrant split-screen wipe
    const split = 0.25 + 0.55 * easeOutCubic(u, 48);
    return (
      <AbsoluteFill>
        <HeroTitle t={u} kicker="PRO VIDEO" text="HDR tone mapping." sub="Reinhard, Hable & BT.2390 — live." top={52} size={88} accent={C.amber} />
        <Stage3D x={256} y={268} w={1408} h={700} t={u} rx={4} ry={-3} glow={C.amber}>
          <CropPhoto src="controls" l={0} top={0} z={1.1} filter="saturate(0.45) contrast(0.88) brightness(0.9)" />
          <div style={{ position: 'absolute', inset: 0, clipPath: `inset(0 ${100 - split * 100}% 0 0)` }}>
            <CropPhoto src="controls" l={0} top={0} z={1.1} filter="saturate(1.38) contrast(1.16) brightness(1.06)" />
          </div>
          <div style={{ ...pos(1408 * split - 2, 0), width: 4, height: 700, background: C.amber, boxShadow: `0 0 28px ${C.amber}` }} />
          <GlassChip x={36} y={626} label="BT.2390 HDR" color={C.amber} t={u} />
          <GlassChip x={1185} y={626} label="SDR Flat" color="#8c93a8" t={u} />
        </Stage3D>
      </AbsoluteFill>
    );
  }
  if (beat === 1) {
    // 10-Band EQ with live beat-reactive neon visualizer
    return (
      <AbsoluteFill>
        <HeroTitle t={u} kicker="PRO AUDIO" text="10-band EQ." sub="Custom curves & built-in peak limiter." top={52} size={88} accent={C.purple} />
        <Stage3D x={260} y={268} w={1400} h={640} t={u} rx={4} ry={3} glow={C.purple}>
          <CropPhoto src="eq" l={490} top={96} z={1.78} />
          <div style={{ ...pos(40, 492), display: 'flex', alignItems: 'flex-end', gap: 14, height: 112, padding: '12px 22px', borderRadius: 18, background: 'rgba(8,8,16,0.82)', border: `1px solid ${C.purple}66` }}>
            {Array.from({ length: 14 }, (_, i) => {
              const h = 18 + Math.abs(Math.sin(t * 0.24 + i * 0.65)) * 54 + kick * 20;
              return (
                <div
                  key={i}
                  style={{
                    width: 18,
                    height: Math.min(88, h),
                    borderRadius: 5,
                    background: `linear-gradient(180deg, ${C.cyan}, ${C.purple})`,
                    boxShadow: `0 0 16px ${C.purple}88`,
                  }}
                />
              );
            })}
          </div>
        </Stage3D>
      </AbsoluteFill>
    );
  }
  if (beat === 2) {
    // Cast to a screen & SyncPlay
    return (
      <AbsoluteFill>
        <HeroTitle t={u} kicker="WATCH TOGETHER" text="Cast & SyncPlay." sub="Chromecast, AirPlay, Roku & synced rooms." top={52} size={88} accent={C.cyan} />
        <Stage3D x={140} y={286} w={790} h={570} t={u} rx={4} ry={5} glow={C.purple} enterDir="left">
          <CropPhoto src="cast2" l={440} top={22} z={1.14} />
        </Stage3D>
        <Stage3D x={990} y={286} w={790} h={570} t={u} rx={4} ry={-5} glow={C.cyan} enterDir="right">
          <CropPhoto src="form4.6" l={118} top={196} z={1.08} />
        </Stage3D>
        <ImpactFlare t={u} color={C.cyan} y={560} strength={0.55} />
      </AbsoluteFill>
    );
  }
  // 4K DV Stream Stats & Music Player
  return (
    <AbsoluteFill>
      <HeroTitle t={u} kicker="TRANSPARENT TELEMETRY" text="Stats & music." sub="4K Dolby Vision readout + full music deck." top={52} size={88} accent={C.green} />
      <Stage3D x={140} y={272} w={580} h={650} t={u} rx={3} ry={6} glow={C.red} enterDir="left">
        <Img src={asset('player-stats.png')} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
      </Stage3D>
      <Stage3D x={768} y={272} w={1012} h={560} t={u} rx={4} ry={-4} glow={C.green} enterDir="right">
        <CropVideo src="media" from={start + 189} seek={6.1} rate={1.7} l={56} top={58} z={1.32} />
      </Stage3D>
      <GlassChip x={768} y={860} label="HEVC · DV · HDR · 3840×2160" color={C.green} t={u} />
    </AbsoluteFill>
  );
};

/* ══════════════════════════════════════════════════════════════════════════
 * ACT 11 (39.8 – 45.0s, 312f): What's New in v1.1.4 Card → Iconic Finale
 * ══════════════════════════════════════════════════════════════════════════ */
const Act11Finale: React.FC<{ t: number }> = ({ t }) => {
  const showLogo = t >= 108; // Exact finale chord @ 41.6s!
  const kick = beatPulse(t);
  const notes = [
    { title: 'Automatic updates', desc: 'GitHub release checks with live Settings toggle.', tag: 'NEW', col: C.green },
    { title: 'Redesigned Netflix pages', desc: 'Gliding underline tabs, hero backdrops & resume pill.', tag: 'REDESIGN', col: C.red },
    { title: 'Compact ZIP Episode Picker', desc: 'Shimmer morph, TMDB poster, search & watched tiles.', tag: 'UPDATED', col: C.purple },
    { title: '15-conn 5-min warm cache', desc: 'Coalesced spans, instant seeks & restart resume.', tag: 'FASTER', col: C.cyan },
  ];

  if (!showLogo) {
    return (
      <AbsoluteFill>
        <HeroTitle t={t} kicker="VALOR v1.1.4" text="What's new." top={52} size={90} accent={C.red} />
        <Stage3D x={340} y={248} w={1240} h={690} t={t} rx={4} ry={0} glow={C.red} radius={28}>
          <div style={{ position: 'absolute', inset: 0, background: 'linear-gradient(155deg, #16131d, #0a0a10 65%)', padding: '44px 48px' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 30 }}>
              <div>
                <div style={{ fontSize: 15, fontWeight: 800, letterSpacing: '0.16em', color: C.red }}>● RELEASE HIGHLIGHTS</div>
                <div style={{ fontSize: 40, fontWeight: 850, marginTop: 4 }}>Built for pure playback speed</div>
              </div>
              <div style={{ padding: '10px 22px', borderRadius: 99, background: `${C.red}28`, border: `1.5px solid ${C.red}`, fontSize: 20, fontWeight: 800, color: '#ff8a96' }}>v1.1.4</div>
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 20 }}>
              {notes.map((n, i) => {
                const np = pop(t - 6 - i * 6, 15, 220);
                return (
                  <div
                    key={n.title}
                    style={{
                      padding: '28px 28px',
                      borderRadius: 20,
                      background: 'rgba(255,255,255,0.045)',
                      border: `1.5px solid ${n.col}55`,
                      transform: `translateY(${(1 - np) * 26}px)`,
                      opacity: smooth(t - 6 - i * 6, 8),
                      boxShadow: `0 0 28px ${n.col}16`,
                    }}
                  >
                    <div style={{ display: 'inline-block', padding: '5px 12px', borderRadius: 99, background: `${n.col}24`, color: n.col, fontSize: 13, fontWeight: 800, letterSpacing: '0.1em', marginBottom: 14 }}>
                      {n.tag}
                    </div>
                    <div style={{ fontSize: 28, fontWeight: 800, color: '#fff' }}>{n.title}</div>
                    <div style={{ fontSize: 19, color: '#b4bad0', marginTop: 8, lineHeight: 1.38 }}>{n.desc}</div>
                  </div>
                );
              })}
            </div>
          </div>
        </Stage3D>
      </AbsoluteFill>
    );
  }

  const ft = t - 108;
  return (
    <AbsoluteFill>
      {/* Massive crimson shockwave rings */}
      {[0, 1].map((j) => (
        <div
          key={j}
          style={{
            ...pos(960 - 380, 310 - 380),
            width: 760,
            height: 760,
            borderRadius: '50%',
            border: `3.5px solid ${j === 0 ? C.red : 'rgba(255,255,255,0.35)'}`,
            transform: `scale(${0.2 + easeOutExpo(ft - j * 8, 56) * (2.1 + j * 0.4)})`,
            opacity: Math.max(0, 1 - (ft - j * 8) / 62) * 0.72,
          }}
        />
      ))}

      <div
        style={{
          ...pos(0, 178),
          width: 1920,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          gap: 34,
          transform: `translateY(${(1 - pop(ft, 14, 190)) * 52}px) scale(${0.92 + 0.08 * pop(ft) + kick * 0.015})`,
          opacity: smooth(ft, 8),
        }}
      >
        <ValorLogo size={162} glow={0.75} />
        <div style={{ fontSize: 146, fontWeight: 880, letterSpacing: '-0.06em', lineHeight: 1 }}>
          Valor
        </div>
        <span style={{ alignSelf: 'flex-start', marginTop: 18, padding: '8px 18px', borderRadius: 99, background: `${C.red}28`, border: `1.5px solid ${C.red}`, color: '#ff8a96', fontSize: 22, fontWeight: 800 }}>
          v1.1.4
        </span>
      </div>

      <HeroTitle t={ft - 8} text="Free and open source." top={412} size={118} accent={C.red} />

      <div
        style={{
          ...pos(0, 622),
          width: 1920,
          textAlign: 'center',
          fontSize: 44,
          fontWeight: 600,
          color: '#dadce8',
          letterSpacing: '-0.02em',
          opacity: smooth(ft - 18, 12),
          transform: `translateY(${(1 - easeOutCubic(ft - 18, 16)) * 28}px)`,
        }}
      >
        Windows · macOS · Linux (from source)
      </div>

      <div
        style={{
          ...pos(0, 750),
          width: 1920,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 20,
          opacity: smooth(ft - 26, 12),
          transform: `translateY(${(1 - pop(ft - 26)) * 30}px)`,
        }}
      >
        <div
          style={{
            padding: '22px 62px',
            borderRadius: 999,
            background: 'linear-gradient(135deg, rgba(255,52,75,0.28), rgba(157,109,255,0.22))',
            border: `2px solid ${C.red}`,
            boxShadow: `0 0 54px ${C.red}55, 0 20px 50px rgba(0,0,0,0.6)`,
            fontSize: 54,
            fontWeight: 800,
            letterSpacing: '-0.02em',
            color: '#fff',
          }}
        >
          valorplayer.site
        </div>
        <div style={{ fontSize: 22, color: '#9ca3b8', fontWeight: 550, letterSpacing: '0.06em' }}>
          MIT LICENSE  ·  BUILT IN RUST WITH libmpv &amp; egui
        </div>
      </div>

      <ImpactFlare t={ft} color={C.red} y={260} strength={1.0} />
    </AbsoluteFill>
  );
};

/* ── Root Composition ──────────────────────────────────────────────────── */
const FilmV2: React.FC = () => {
  const f = useCurrentFrame();
  const idx = STARTS.filter((s) => s <= f).length - 1;
  const start = STARTS[idx];
  const t = f - start;
  const [c1, c2] = PALETTE[idx];
  const fadeEnd = 1 - smooth(f - (TOTAL_FRAMES - 18), 18);

  const act = () => {
    switch (idx) {
      case 0: return <Act0Open t={t} />;
      case 1: return <Act1Netflix t={t} />;
      case 2: return <Act2BrowseFind t={t} start={start} />;
      case 3: return <Act3ZipPicker t={t} />;
      case 4: return <Act4Engine t={t} start={start} />;
      case 5: return <Act5Magnet t={t} start={start} />;
      case 6: return <Act6EndScreen t={t} start={start} />;
      case 7: return <Act7Servers t={t} start={start} />;
      case 8: return <Act8Integrations t={t} />;
      case 9: return <Act9Themes t={t} start={start} />;
      case 10: return <Act10ProSuite t={t} start={start} />;
      default: return <Act11Finale t={t} />;
    }
  };

  return (
    <AbsoluteFill style={{ background: C.bg, fontFamily: 'InterV2, -apple-system, BlinkMacSystemFont, sans-serif', color: '#fff', overflow: 'hidden' }}>
      <style>{`@font-face{font-family:InterV2;src:url("${asset('Inter.ttf')}");font-weight:100 900;}`}</style>
      <Audio src={asset('score_v2.wav')} />
      <CinemaBackdrop primary={c1} secondary={c2} globalFrame={f} fadeOut={fadeEnd} />
      <AbsoluteFill
        key={idx}
        style={{
          opacity: fadeEnd,
          transform: `scale(${1 + 0.012 * (t / ((STARTS[idx + 1] ?? TOTAL_FRAMES) - start))})`,
        }}
      >
        {act()}
      </AbsoluteFill>
      {/* Crisp anamorphic light flare on every cut */}
      {idx > 0 && <ImpactFlare t={t} color={idx === 4 || idx === 5 ? C.cyan : idx === 3 || idx === 7 ? C.purple : C.red} y={idx === 1 ? 250 : 540} strength={0.55} />}
      {/* Thin glowing progress bar along bottom edge */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          bottom: 0,
          height: 4,
          width: `${(f / TOTAL_FRAMES) * 100}%`,
          background: `linear-gradient(90deg, ${C.red}, ${C.purple}, ${C.cyan})`,
          boxShadow: `0 0 16px ${C.red}`,
          opacity: 0.72 * fadeEnd,
          zIndex: 99,
        }}
      />
    </AbsoluteFill>
  );
};

registerRoot(() => (
  <Composition
    id="ValorDemoV2"
    component={FilmV2}
    durationInFrames={TOTAL_FRAMES}
    fps={FPS}
    width={1920}
    height={1080}
  />
));
