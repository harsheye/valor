import React from 'react';
import { AbsoluteFill, useCurrentFrame, useVideoConfig } from 'remotion';
import { COLORS, beatPulse } from '../theme';

// Obsidian & crimson cinema backdrop breathing subtly at 138 BPM.
export const AmbientBackdrop: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;
  const kick = beatPulse(frame, fps);
  const pulseStrength = 0.13 + kick * 0.11;

  const orb1X = 24 + Math.sin(t * 0.34) * 16;
  const orb1Y = 24 + Math.cos(t * 0.28) * 14;
  const orb2X = 78 + Math.cos(t * 0.25) * 14;
  const orb2Y = 74 + Math.sin(t * 0.31) * 12;

  return (
    <AbsoluteFill style={{ backgroundColor: COLORS.bg, overflow: 'hidden' }}>
      <div
        style={{
          position: 'absolute',
          inset: -240,
          background: `
            radial-gradient(circle 820px at ${orb1X}% ${orb1Y}%, rgba(232, 20, 32, ${pulseStrength}), transparent 62%),
            radial-gradient(circle 680px at ${orb2X}% ${orb2Y}%, rgba(160, 12, 26, ${pulseStrength * 0.62}), transparent 64%),
            radial-gradient(circle 540px at 50% 50%, rgba(192, 200, 214, ${kick * 0.03}), transparent 62%)
          `,
        }}
      />
      <div
        style={{
          position: 'absolute',
          inset: 0,
          background:
            'radial-gradient(ellipse 92% 86% at 50% 50%, transparent 42%, rgba(0, 0, 0, 0.72) 100%)',
        }}
      />
    </AbsoluteFill>
  );
};
