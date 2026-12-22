import { DEFAULT_TMDB_TOKEN } from '../../utils/constants';
import type { VideoItem } from '../../types/media';

export type Title = {
  id: number | string;
  title: string;
  type: 'movie' | 'tv' | 'anime';
  overview?: string;
  posterPath?: string;
  backdropUrl?: string;
  year?: string;
  date?: string;
  rating?: number;
  imdbId?: string;
  watched?: boolean;
  originalVideo?: VideoItem;
  progressPercent?: number;
};

export async function catalog(path: string, key = '') {
  const token = key.trim() || DEFAULT_TMDB_TOKEN;
  if (!token) throw new Error('Missing TMDB key');
  const url = new URL('https://api.themoviedb.org/3/' + path);
  const headers = new Headers();
  if (token.length > 50) headers.set('Authorization', 'Bearer ' + token);
  else url.searchParams.set('api_key', token);
  const response = await fetch(url, { headers });
  if (!response.ok) throw new Error('Could not load titles from TMDB.');
  return response.json();
}

export function artwork(path?: string, size = 'w780') {
  if (!path) return undefined;
  return path.startsWith('/')
    ? 'https://image.tmdb.org/t/p/' + size + path
    : path;
}

export function titleFrom(row: any): Title {
  const date = row.release_date || row.first_air_date || '';
  return {
    id: row.id,
    imdbId: row.imdbId,
    title: row.title || row.name,
    date,
    year: date.slice(0, 4),
    type:
      row.media_type === 'tv' || (!row.media_type && row.name) ? 'tv' : 'movie',
    posterPath: artwork(row.poster_path, 'w500'),
    backdropUrl: artwork(row.backdrop_path),
    rating: row.vote_average,
    overview: row.overview,
  };
}

export function asVideo(item: Title): VideoItem {
  if (item.type === 'anime')
    return {
      id: 'anime-' + item.id,
      title: item.title,
      type: 'online_anime',
      isRemote: true,
      url: '',
      anilistId: Number(item.id),
      posterPath: item.posterPath,
      audioTracks: [],
      subtitleTracks: [],
    };
  return (
    item.originalVideo || {
      id: item.type + '-' + item.id,
      title: item.title,
      tmdbId: Number(item.id) || undefined,
      imdbId: item.imdbId,
      type: item.type === 'movie' ? 'online_movie' : 'online_tv',
      isRemote: true,
      posterPath: item.posterPath,
      backdropUrl: item.backdropUrl,
      url: '',
      audioTracks: [],
      subtitleTracks: [],
    }
  );
}

async function cinemeta(path: string) {
  const res = await fetch('https://v3-cinemeta.strem.io/' + path + '.json');
  if (!res.ok) throw Error('Catalog unavailable');
  return res.json();
}
function normalize(m: any) {
  return {
    ...m,
    id: Number(m.moviedb_id) || m.id,
    imdbId: m.imdb_id || m.id,
    media_type: m.type === 'series' ? 'tv' : 'movie',
    release_date: (m.released || m.releaseInfo || '').slice(0, 10),
    vote_average: Number(m.imdbRating),
    poster_path: m.poster,
    backdrop_path: m.background,
    overview: m.description,
  };
}
let cached: Promise<any[]> | undefined;
let expires = 0;
function popular() {
  if (!cached || Date.now() > expires) {
    expires = Date.now() + 900000;
    cached = Promise.all(
      ['movie', 'series'].map(async (kind) =>
        (await cinemeta('catalog/' + kind + '/top')).metas.map(normalize),
      ),
    )
      .then((rows) => rows.flat())
      .catch((e) => {
        cached = undefined;
        throw e;
      });
  }
  return cached;
}
export async function browse(
  query: string,
  key?: string,
  page = 1,
): Promise<Title[]> {
  try {
    const data = await catalog(
      query
        ? 'search/multi?query=' + encodeURIComponent(query) + '&page=' + page
        : 'trending/all/week?page=' + page,
      key,
    );
    return data.results
      .filter((m: any) => !m.adult && ['movie', 'tv'].includes(m.media_type))
      .map(titleFrom);
  } catch {
    const rows =
      query || page > 1
        ? (
            await Promise.all(
              ['movie', 'series'].map(async (kind) =>
                (
                  await cinemeta(
                    'catalog/' +
                      kind +
                      '/top/' +
                      (query ? 'search=' + encodeURIComponent(query) : '') +
                      (page > 1
                        ? (query ? '&' : '') +
                          'skip=' +
                          (page - 1) * (query ? 20 : 50)
                        : ''),
                  )
                ).metas.map(normalize),
              ),
            )
          ).flat()
        : await popular();
    if (query) return rows.map(titleFrom);
    const movies = rows.filter((r) => r.media_type === 'movie');
    const shows = rows.filter((r) => r.media_type === 'tv');
    return Array.from(
      { length: Math.max(movies.length, shows.length) },
      (_, i) => [movies[i], shows[i]],
    )
      .flat()
      .filter(Boolean)
      .map(titleFrom);
  }
}
function byName(name: string) {
  let hash = 0;
  for (const char of name)
    hash = (Math.imul(hash, 31) + char.charCodeAt(0)) | 0;
  return { name, id: -Math.abs(hash || 1) };
}
export async function actorCredits(
  actor: { name: string; id: number },
  key?: string,
  expanded = false,
) {
  if (actor.id > 0)
    return catalog('person/' + actor.id + '/combined_credits', key);
  const rows = await popular();
  const known = rows.filter((m) => m.cast?.includes(actor.name));
  // Search hits can include unrelated titles. Only accept verified cast matches.
  const results = await Promise.allSettled(
    ['movie', 'series'].map(async (kind) => {
      const hits = (
        await cinemeta(
          'catalog/' + kind + '/top/search=' + encodeURIComponent(actor.name),
        )
      ).metas;
      const missing = hits
        .filter((m: any) => !rows.some((r) => r.imdbId === m.id))
        .slice(0, expanded ? hits.length : 4);
      const verified = [];
      for (let i = 0; i < missing.length; i += 4) {
        verified.push(
          ...(await Promise.allSettled(
            missing
              .slice(i, i + 4)
              .map(async (m: any) =>
                normalize((await cinemeta('meta/' + kind + '/' + m.id)).meta),
              ),
          )),
        );
      }
      return verified;
    }),
  );
  for (const group of results)
    if (group.status === 'fulfilled') {
      for (const result of group.value)
        if (
          result.status === 'fulfilled' &&
          result.value.cast?.includes(actor.name)
        )
          known.push(result.value);
    }
  return { cast: known, limited: true };
}
export async function detailsFor(video: VideoItem, key?: string) {
  if (video.type === 'online_anime') {
    const m: any = (await anime('', video.anilistId))[0];
    return {
      ...m,
      limited: true,
      seasons: [{ season_number: 1 }],
      videos: Array.from({ length: m.episodes || 0 }, (_, i) => ({
        season: 1,
        number: i + 1,
      })),
    };
  }
  const kind = video.type === 'online_movie' ? 'movie' : 'tv';
  try {
    if (!video.tmdbId) throw Error();
    const m = await catalog(
      kind +
        '/' +
        video.tmdbId +
        '?append_to_response=credits,recommendations,similar',
      key,
    );
    return {
      ...m,
      cast: m.credits?.cast || [],
      related:
        (m.recommendations?.results?.length
          ? m.recommendations
          : m.similar
        )?.results?.map(titleFrom) || [],
    };
  } catch {
    const rows = await popular();
    const imdb =
      video.imdbId ||
      rows.find((m) => m.media_type === kind && m.id === video.tmdbId)?.imdbId;
    if (!imdb) throw Error();
    const m = normalize(
      (
        await cinemeta(
          'meta/' + (kind === 'movie' ? 'movie' : 'series') + '/' + imdb,
        )
      ).meta,
    );
    const related = rows
      .filter(
        (r) =>
          r.imdbId !== imdb &&
          r.genres?.some((g: string) => m.genres?.includes(g)),
      )
      .sort(
        (a, b) => Number(b.media_type === kind) - Number(a.media_type === kind),
      )
      .map(titleFrom);
    const seasons = Array.from(
      new Set<number>(
        (m.videos || []).map((v: any) => v.season).filter((s: number) => s > 0),
      ),
    )
      .sort((a, b) => a - b)
      .map((season_number) => ({ season_number }));
    return {
      ...m,
      cast: (m.cast || []).map(byName),
      related,
      seasons,
      limited: true,
    };
  }
}

export async function anime(
  search: string,
  id?: number,
  page = 1,
): Promise<Title[]> {
  const result = await fetch('https://graphql.anilist.co', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      query:
        'query($search:String,$id:Int,$page:Int){Page(perPage:30,page:$page){media(type:ANIME,isAdult:false,search:$search,id:$id,sort:POPULARITY_DESC){id title{english romaji} description(asHtml:false) episodes seasonYear bannerImage coverImage{large}}}}',
      variables: { search: search || undefined, id, page },
    }),
  });
  return (await result.json()).data.Page.media.map((m: any) => ({
    id: m.id,
    type: 'anime',
    title: m.title.english || m.title.romaji,
    overview: m.description?.replace(/<[^>]+>/g, ''),
    year: m.seasonYear,
    posterPath: m.coverImage.large,
    backdropUrl: m.bannerImage,
    episodes: m.episodes,
  }));
}
