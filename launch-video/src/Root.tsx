import React from 'react';
import { Composition } from 'remotion';
import { ValorLaunch } from './ValorLaunch';

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="ValorLaunch"
      component={ValorLaunch}
      durationInFrames={4500}
      fps={60}
      width={1920}
      height={1080}
    />
  );
};
