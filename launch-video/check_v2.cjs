const fs = require('node:fs');
const { bundle } = require('@remotion/bundler');
const { selectComposition, renderStill } = require('@remotion/renderer');

(async () => {
  fs.mkdirSync('out/check_v2', { recursive: true });
  const serveUrl = await bundle({ entryPoint: require.resolve('./src/FilmV2.tsx') });
  const composition = await selectComposition({ serveUrl, id: 'ValorDemoV2' });
  const frames = [
    45,   // Act 0 vortex
    115,  // Act 0 logo reveal
    240,  // Act 1 Netflix tab 0
    340,  // Act 1 Netflix tab 1 + side resume pill
    495,  // Act 2 Browse This PC
    610,  // Act 2 Find Night Tide
    672,  // Act 3 ZIP shimmer skeleton
    792,  // Act 3 ZIP morphed + search + suggestion + green watched
    960,  // Act 4 15x engine ramp
    1024, // Act 4 SEEK cancel flash!
    1205, // Act 5 Magnet constellation
    1300, // Act 5 Magnet live playback
    1460, // Act 6 Netflix Next Episode end screen
    1605, // Act 7 Jellyfin protocol
    1675, // Act 7 Plex protocol
    1735, // Act 7 Server grid
    1845, // Act 8 TMDB/IntroDB + link toast
    1960, // Act 9 Theme morph Netflix
    2060, // Act 9 Theme morph VLC
    2165, // Act 10 HDR split wipe
    2225, // Act 10 10-band EQ
    2290, // Act 10 Cast & SyncPlay
    2350, // Act 10 Stats & Music
    2440, // Act 11 What's New in v1.1.4
    2560, // Act 11 Finale
  ];
  for (const [i, frame] of frames.entries()) {
    const out = `out/check_v2/${String(i).padStart(2, '0')}.png`;
    await renderStill({ serveUrl, composition, frame, scale: 0.4, output: out, imageFormat: 'png' });
    process.stdout.write(`${i + 1}/${frames.length} `);
  }
  console.log('\nDone.');
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
