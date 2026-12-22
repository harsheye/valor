import { artwork, catalog } from './catalog';
import type { Actor } from './releases';

export type Profile = { photo?: string; instagram?: string; entity?: string };
export async function profileFor(actor: Actor, key?: string): Promise<Profile> {
  if (actor.id > 0) {
    const person = await catalog(
      'person/' + actor.id + '?append_to_response=external_ids',
      key,
    );
    return {
      photo: artwork(person.profile_path, 'h632'),
      instagram: person.external_ids?.instagram_id,
    };
  }
  const summary = await fetch(
    'https://en.wikipedia.org/api/rest_v1/page/summary/' +
      encodeURIComponent(actor.name.replaceAll(' ', '_')),
  ).then((r) => r.json());
  const entity = summary.wikibase_item;
  if (!/^Q\d+$/.test(entity) || summary.title !== actor.name) return {};
  const data = await fetch(
    'https://www.wikidata.org/wiki/Special:EntityData/' + entity + '.json',
  ).then((r) => r.json());
  const claims = data.entities[entity].claims;
  if (
    !claims.P31?.some((c: any) => c.mainsnak.datavalue?.value?.id === 'Q5') ||
    !claims.P106?.some((c: any) =>
      ['Q33999', 'Q10800557', 'Q10798782', 'Q2405480', 'Q2259451'].includes(
        c.mainsnak.datavalue?.value?.id,
      ),
    )
  )
    return {};
  return {
    entity,
    photo: summary.thumbnail?.source || summary.originalimage?.source,
    instagram: claims.P2003?.find((c: any) => c.rank !== 'deprecated')?.mainsnak
      .datavalue?.value,
  };
}

// P161 and P162 identify cast members and producers. Use IMDb IDs to
// join the filmography to the catalog without matching on translated titles.
export async function filmography(entity: string) {
  if (!/^Q\d+$/.test(entity)) return [];
  const query = `SELECT DISTINCT ?work ?title ?imdb ?movie ?series ?date WHERE {
 ?work (wdt:P161|wdt:P162) wd:${entity}; wdt:P345 ?imdb; rdfs:label ?title.
 FILTER(LANG(?title)="en")
 OPTIONAL { ?work wdt:P4947 ?movie }
 OPTIONAL { ?work wdt:P4983 ?series }
 OPTIONAL { ?work wdt:P577 ?date }
 } ORDER BY ?date`;
  const res = await fetch(
    'https://query.wikidata.org/sparql?' +
      new URLSearchParams({ format: 'json', query }),
    { signal: AbortSignal.timeout(15000) },
  );
  const rows = (await res.json()).results.bindings;
  const seen = new Set<string>();
  return rows.flatMap((r: any) => {
    const imdb = r.imdb.value;
    if (!/^tt\d+$/.test(imdb) || seen.has(imdb)) return [];
    seen.add(imdb);
    const series = !!r.series;
    return [
      {
        id: Number(r.series?.value || r.movie?.value) || imdb,
        imdbId: imdb,
        media_type: series ? 'tv' : 'movie',
        title: r.title.value,
        release_date: r.date?.value?.slice(0, 10),
        poster_path:
          'https://images.metahub.space/poster/medium/' + imdb + '/img',
        backdrop_path:
          'https://images.metahub.space/background/medium/' + imdb + '/img',
      },
    ];
  });
}
