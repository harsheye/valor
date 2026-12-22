import test from 'node:test';
import assert from 'node:assert/strict';
import { playerForTheme } from '../src/utils/playerTheme.ts';
import { nextTrackIndex } from '../src/components/player/trackCycle.ts';

test('OLED Special locks Type 2 without replacing the preference for other themes', () => {
  assert.equal(playerForTheme(undefined, 'netflix'), 'classic');
  assert.equal(playerForTheme('oled-black', 'netflix'), 'classic');
  assert.equal(playerForTheme('cnx', 'netflix'), 'netflix');
  assert.equal(playerForTheme('cnx', 'classic'), 'classic');
});

test('cycle tracks by stream identity, including index zero, custom tracks and wraparound', () => {
  const options = [
    { type: 'off' },
    { type: 'embedded', streamIndex: 0, language: 'eng' },
    { type: 'embedded', streamIndex: 4, language: 'eng' },
    { type: 'custom', track: { id: 'external' } },
  ];
  assert.equal(nextTrackIndex(options, null), 1);
  assert.equal(nextTrackIndex(options, null, 0), 2);
  assert.equal(nextTrackIndex(options, { id: 'remote-sub-0' }), 2);
  assert.equal(nextTrackIndex(options, { id: 'track', streamIndex: 4 }), 3);
  assert.equal(nextTrackIndex(options, { id: 'external' }), 0);
});
