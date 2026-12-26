import React from 'react';
import { AbsoluteFill, Audio, Sequence, staticFile } from 'remotion';
import { AmbientBackdrop } from './components/AmbientBackdrop';
import {
  Act01Revolution,
  Act02Discover,
  Act03Intelligence,
  Act04PureCinema,
  Act05TotalControl,
  Act06Ecosystem,
  Act07BeyondDesktop,
  Act08Engineering,
  Act09Finale,
} from './scenes/LaunchFilm';

// Exact 75-second (4500 frames @ 60fps) dark cinematic launch film (138 BPM)
export const ValorLaunch: React.FC = () => {
  return (
    <AbsoluteFill style={{ backgroundColor: '#050507' }}>
      <AmbientBackdrop />
      <Audio src={staticFile('soundtrack_75s.wav')} volume={0.95} />

      <Sequence from={0} durationInFrames={300}><Act01Revolution /></Sequence>
      <Sequence from={300} durationInFrames={480}><Act02Discover /></Sequence>
      <Sequence from={780} durationInFrames={540}><Act03Intelligence /></Sequence>
      <Sequence from={1320} durationInFrames={780}><Act04PureCinema /></Sequence>
      <Sequence from={2100} durationInFrames={480}><Act05TotalControl /></Sequence>
      <Sequence from={2580} durationInFrames={540}><Act06Ecosystem /></Sequence>
      <Sequence from={3120} durationInFrames={720}><Act07BeyondDesktop /></Sequence>
      <Sequence from={3840} durationInFrames={360}><Act08Engineering /></Sequence>
      <Sequence from={4200} durationInFrames={300}><Act09Finale /></Sequence>
    </AbsoluteFill>
  );
};
