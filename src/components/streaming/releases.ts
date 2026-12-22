export type Actor = { id: number; name: string };
export type Credit = {
  id: number;
  media_type: 'movie' | 'tv';
  title?: string;
  name?: string;
  first_air_date?: string;
  release_date?: string;
  adult?: boolean;
  job?: string;
};
export type Follow = Actor & { since: string; seen: string[] };

export function creditsOf(data: { cast?: Credit[]; crew?: Credit[] }) {
  const produced = (data.crew || []).filter((c) =>
    /producer/i.test(c.job || ''),
  );
  const unique = new Map<string, Credit>();
  for (const credit of [...(data.cast || []), ...produced]) {
    if (
      !credit.adult &&
      ['movie', 'tv'].includes(credit.media_type) &&
      (credit.title || credit.name)
    ) {
      unique.set(credit.media_type + '-' + credit.id, credit);
    }
  }
  return [...unique.values()];
}

export function newReleases(actor: Follow, credits: Credit[], today: string) {
  return credits.filter((c) => {
    const date = c.release_date || c.first_air_date;
    return (
      date &&
      date > actor.since &&
      date <= today &&
      !actor.seen.includes(c.media_type + '-' + c.id)
    );
  });
}
