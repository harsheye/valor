import { TRAKT_CLIENT_ID } from '../utils/constants';
import { useState, useEffect } from 'react';
import { Bell, Link2, Info, Play, Search } from 'lucide-react';
import type { VideoItem } from '../types/media';
import { asVideo, browse, anime, type Title } from './streaming/catalog';
import { Tiles } from './streaming/Views';
import { useFollowing } from './streaming/Following';
import type { Actor } from './streaming/releases';

interface Props {
  onSelectMedia: (video: VideoItem) => void;
  onPlayVideo: (video: VideoItem) => void;
  onSelectActor: (actor: Actor) => void;
  onStream: (url: string) => void;
  videos: VideoItem[];
  tmdbApiKey?: string;
  traktAccessToken?: string;
}
export function OnlineSearchTab({
  onSelectMedia: open,
  onPlayVideo,
  onStream,
  onSelectActor,
  videos,
  traktAccessToken,
  tmdbApiKey,
}: Props) {
  const [filter, setFilter] = useState('All');
  const [query, setQuery] = useState('');
  const [link, setLink] = useState(false);
  const [items, setItems] = useState<Title[]>([]);
  const [status, setStatus] = useState('Loading…');
  const { state, error, markRead } = useFollowing();
  const unread = state.alerts.filter((a) => !a.read).length;
  const inbox = filter === 'My actors';
  const animated = filter === 'Anime';
  useEffect(() => {
    let active = true;
    setStatus('Loading…');
    const timer = setTimeout(
      async () => {
        try {
          const result = animated
            ? await anime(query.trim())
            : await browse(query.trim(), tmdbApiKey);
          if (active) {
            setItems(result);
            setStatus('');
          }
        } catch {
          if (active)
            setStatus(
              'Unable to load the catalog. Check your connection and try again.',
            );
        }
      },
      query ? 350 : 0,
    );
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [query, tmdbApiKey, animated]);
  const [watched, setWatched] = useState(new Set<string>());
  useEffect(() => {
    if (!traktAccessToken || !TRAKT_CLIENT_ID) {
      setWatched(new Set());
      return;
    }
    const controller = new AbortController();
    const headers = {
      Authorization: 'Bearer ' + traktAccessToken,
      'trakt-api-version': '2',
      'trakt-api-key': TRAKT_CLIENT_ID,
    };
    Promise.all(
      ['movie', 'show'].map(async (kind) => {
        const response = await fetch(
          'https://api.trakt.tv/sync/watched/' + kind + 's',
          { headers, signal: controller.signal },
        );
        if (!response.ok) return [];
        return (await response.json()).map(
          (r: any) => (kind === 'movie' ? 'movie' : 'tv') + r[kind]?.ids?.tmdb,
        );
      }),
    )
      .then((rows) => {
        if (!controller.signal.aborted) setWatched(new Set(rows.flat()));
      })
      .catch(() => {});
    return () => controller.abort();
  }, [traktAccessToken]);
  const list = items
    .map((t) => ({ ...t, watched: watched.has(t.type + t.id) }))
    .filter(
      (t) =>
        filter === 'All' ||
        animated ||
        t.type === (filter === 'Movies' ? 'movie' : 'tv'),
    );
  const hero =
    list.find((t) => t.backdropUrl && t.overview && Number(t.id)) || list[0];
  const recent = videos
    .filter((v) => v.type.startsWith('online_') && v.currentTime)
    .sort((a, b) =>
      (b.lastPlayedDate || '').localeCompare(a.lastPlayedDate || ''),
    )
    .map((v): Title => {
      const seconds = v.duration
        ?.split(':')
        .reduce((a, b) => 60 * a + Number(b), 0);
      return {
        id: v.id + '-' + v.season + '-' + v.episode,
        type: v.type === 'online_movie' ? 'movie' : 'tv',
        title:
          v.title + (v.episode ? ' · S' + v.season + ' E' + v.episode : ''),
        originalVideo: v,
        posterPath: v.posterPath,
        backdropUrl: v.backdropUrl,
        progressPercent: seconds ? (100 * v.currentTime!) / seconds : 0,
      };
    })
    .filter((t) => !t.progressPercent || t.progressPercent < 96);
  return (
    <div className="sm-home">
      <nav>
        <b>Online Stream</b>
        {['All', 'Movies', 'Series', 'Anime'].map((f) => (
          <button
            key={f}
            aria-pressed={filter === f}
            onClick={() => setFilter(f)}
          >
            {f}
          </button>
        ))}
        <label>
          <Search size={17} />
          <input
            type="search"
            placeholder="Search titles"
            aria-label="Search titles"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              if (inbox) setFilter('All');
            }}
          />
        </label>
        <button
          title="Stream URL"
          aria-label="Stream URL"
          aria-expanded={link}
          onClick={() => setLink(!link)}
        >
          <Link2 size={20} />
        </button>
        <button
          aria-pressed={inbox}
          onClick={() => setFilter(inbox ? 'All' : 'My actors')}
        >
          <Bell size={18} /> My actors {unread > 0 && <em>{unread}</em>}
        </button>
      </nav>
      {link && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            onStream(String(new FormData(e.currentTarget).get('url')).trim());
          }}
        >
          <input
            type="url"
            name="url"
            placeholder="Paste a stream URL"
            required
          />
          <button className="sm-play">Play</button>
        </form>
      )}
      {inbox ? (
        <div className="sm-body">
          <h1>My actors</h1>
          <div className="sm-actions">
            {state.actors.map((a) => (
              <button key={a.id} onClick={() => onSelectActor(a)}>
                {a.name}
              </button>
            ))}
          </div>
          <p>
            Save actors from a title’s cast to see new releases here. Alerts are
            saved on this device.
          </p>
          {state.actors.some((a) => a.id < 0) && (
            <p>
              Without TMDB, alerts cover a limited catalog with matching cast
              names only.
            </p>
          )}
          {error && <p role="alert">{error}</p>}
          <h2>New releases</h2>
          {!!unread && <button onClick={markRead}>Mark all read</button>}
          {!state.alerts.length && <p>No new releases yet.</p>}
          {state.alerts.map(({ actor, item, read }) => (
            <button
              className="sm-alert"
              key={actor.id + item.type + item.id}
              onClick={() => open(asVideo(item))}
            >
              {!read && <em>New</em>}
              {item.title} · {actor.name} · {item.date}
            </button>
          ))}
        </div>
      ) : status || !hero ? (
        <p className="sm-body" role="status">
          {status || 'No titles found.'}
        </p>
      ) : query.trim() ? (
        <Tiles grid items={list} name="Search results" open={open} />
      ) : (
        <>
          <div
            className="sm-hero"
            style={{ backgroundImage: 'url("' + hero.backdropUrl + '")' }}
          >
            <div>
              <small>
                {hero.type === 'movie'
                  ? 'MOVIE'
                  : animated
                    ? 'ANIME'
                    : 'SERIES'}
                　{hero.year}
              </small>
              <h1>{hero.title}</h1>
              <p>{hero.overview}</p>
              <div className="sm-actions">
                <button
                  className="sm-play"
                  onClick={() =>
                    onPlayVideo({
                      ...asVideo(hero),
                      ...(hero.type === 'movie'
                        ? {}
                        : { season: 1, episode: 1 }),
                    })
                  }
                >
                  <Play fill="currentColor" /> Play
                </button>
                <button onClick={() => open(asVideo(hero))}>
                  <Info /> More Info
                </button>
              </div>
            </div>
          </div>
          {filter === 'All' && (
            <Tiles name="Continue Watching" items={recent} open={onPlayVideo} />
          )}
          <Tiles name="Trending Now" items={list.slice(0, 10)} open={open} />
          {['movie', 'tv', 'anime'].map((kind, i) => (
            <Tiles
              key={kind}
              name={['Popular Movies', 'Popular Series', 'More Anime'][i]}
              items={list.filter(
                (t) => t.type === kind && !list.slice(0, 10).includes(t),
              )}
              open={open}
            />
          ))}
        </>
      )}
    </div>
  );
}
