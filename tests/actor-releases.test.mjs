import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  creditsOf,
  newReleases,
} from '../src/components/streaming/releases.ts';

const movie = {
  media_type: 'movie',
  id: 42,
  title: 'Movie',
  release_date: '2026-12-21',
};
const show = {
  media_type: 'tv',
  id: 42,
  name: 'Series',
  first_air_date: '2026-12-22',
};
const actor = { id: 1, name: 'Actor', since: '2026-12-20', seen: [] };
test('acting and producing credits are unique per title and media type', () => {
  const credits = creditsOf({
    cast: [movie, { ...movie, id: 43, adult: true }],
    crew: [
      { ...movie, job: 'Producer' },
      { ...show, job: 'Executive Producer' },
      { ...show, id: 44, job: 'Editor' },
    ],
  });
  assert.deepEqual(
    credits.map((c) => c.media_type),
    ['movie', 'tv'],
  );
});
test('alerts include releases since following, excluding future and previously seen titles', () => {
  const credits = [
    movie,
    show,
    { ...movie, id: 43, release_date: actor.since },
    { ...show, id: 44, first_air_date: '' },
  ];
  assert.deepEqual(newReleases(actor, credits, '2026-12-21'), [movie]);
  assert.deepEqual(
    newReleases({ ...actor, seen: ['movie-42'] }, credits, '2026-12-22'),
    [show],
  );
});
