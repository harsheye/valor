import { StreamMenu } from './streaming/StreamMenu';
import React, { useState, useEffect } from 'react';
import type { VideoItem } from '../types/media';
import { Play, Plus, Check, Copy } from 'lucide-react';
import { catalog, artwork, detailsFor } from './streaming/catalog';
import type { Actor } from './streaming/releases';
import { Modal, Tiles } from './streaming/Views';
interface OnlineDetailsPageProps {
  onBack?: () => void;
  video: VideoItem;
  onClose: () => void;
  onPlay: (video: VideoItem, season?: number, episode?: number) => void;
  onSelectMedia?: (video: VideoItem) => void;
  onSelectActor?: (actor: {
    id: number;
    name: string;
    profilePath?: string;
  }) => void;
  tmdbApiKey?: string;
  videos?: VideoItem[];
  setVideos?: React.Dispatch<React.SetStateAction<VideoItem[]>>;
  addToast?: (
    text: string,
    type?: 'success' | 'error' | 'warning',
    action?: any,
  ) => void;
}

export function OnlineDetailsPage({
  video,
  onClose,
  onBack,
  onPlay,
  onSelectMedia,
  onSelectActor,
  tmdbApiKey,
  videos = [],
  setVideos,
}: OnlineDetailsPageProps) {
  const [data, setData] = useState<any>();
  const [error, setError] = useState('');
  const [copy, setCopy] = useState('Copy TMDB ID');
  const [castLimit, setCastLimit] = useState(8);
  const [season, setSeason] = useState(video.season || 1);
  const [episodes, setEpisodes] = useState<any[]>([]);
  const series = video.type !== 'online_movie';
  useEffect(() => {
    let active = true;
    detailsFor(video, tmdbApiKey)
      .then((m) => {
        if (active) {
          setData(m);
          if (!video.season)
            setSeason(
              m.seasons?.find((s: any) => s.season_number > 0)?.season_number ||
                1,
            );
        }
      })
      .catch(() => {
        if (active) setError('Details unavailable for this title.');
      });
    return () => {
      active = false;
    };
  }, [video, tmdbApiKey]);
  useEffect(() => {
    if (!series || !data) return;
    if (data.limited) {
      setEpisodes(
        (data.videos || [])
          .filter((e: any) => e.season === season)
          .sort((a: any, b: any) => a.number - b.number),
      );
      return;
    }
    let active = true;
    setEpisodes([]);
    setError('');
    catalog('tv/' + video.tmdbId + '/season/' + season, tmdbApiKey)
      .then((m) => {
        if (active) setEpisodes(m.episodes || []);
      })
      .catch(() => {
        if (active) setError('Episodes unavailable.');
      });
    return () => {
      active = false;
    };
  }, [season, data, series, tmdbApiKey, video.tmdbId]);
  const tmdbId =
    video.type === 'online_anime'
      ? undefined
      : video.tmdbId || Number(data?.id) || undefined;
  const current = {
    ...video,
    tmdbId,
    id: tmdbId ? (series ? 'tv-' : 'movie-') + tmdbId : video.id,
  };
  const matches = (v: VideoItem) =>
    v.type === current.type &&
    (v.id === current.id || (!!tmdbId && v.tmdbId === tmdbId));
  const saved = videos.some(matches);
  const canPlay = !!(tmdbId || video.anilistId);
  const image =
    artwork(data?.backdrop_path, 'original') ||
    video.backdropUrl ||
    video.posterPath;
  return (
    <Modal label={video.title} onClose={onClose} onBack={onBack}>
      <div
        className="sm-hero"
        style={{ backgroundImage: image ? 'url("' + image + '")' : undefined }}
      >
        <div>
          <h1>{video.title}</h1>
          <div className="sm-actions">
            <button
              disabled={!canPlay}
              className="sm-play"
              onClick={() =>
                onPlay(
                  current,
                  series ? season : undefined,
                  series
                    ? episodes[0]?.episode_number || episodes[0]?.number || 1
                    : undefined,
                )
              }
            >
              <Play fill="currentColor" /> Play
            </button>
            {setVideos && (
              <button
                disabled={!canPlay}
                onClick={() =>
                  setVideos((prev) =>
                    saved
                      ? prev.filter((v) => !matches(v))
                      : [current, ...prev],
                  )
                }
              >
                {saved ? <Check /> : <Plus />} Library
              </button>
            )}
            {tmdbId && (
              <button
                title={'TMDB ' + tmdbId}
                onClick={async () => {
                  try {
                    await navigator.clipboard.writeText(String(tmdbId));
                    setCopy('Copied');
                  } catch {
                    setCopy('TMDB ' + tmdbId);
                  }
                }}
              >
                <Copy size={18} />
                {copy}
              </button>
            )}
          </div>
        </div>
      </div>
      <div className="sm-body">
        {error && <p role="alert">{error}</p>}
        {!data && !error && <p>Loading details…</p>}
        {data && !canPlay && <p>No playback ID available.</p>}
        <div className="sm-info">
          <div>
            <strong>
              {[
                (data?.release_date || data?.first_air_date || '').slice(
                  0,
                  4,
                ) || data?.year,
                typeof data?.runtime === 'number'
                  ? data.runtime + ' min'
                  : data?.runtime,
                data?.number_of_seasons && data.number_of_seasons + ' seasons',
              ]
                .filter(Boolean)
                .join('　')}
            </strong>
            <p>{data?.overview}</p>
          </div>
          <aside>
            {!!data?.cast?.length && (
              <div>
                Cast{'\u3000'}
                {data.cast.slice(0, castLimit).map((a: Actor, i: number) => (
                  <span key={a.id}>
                    {i > 0 ? ', ' : ''}
                    <button onClick={() => onSelectActor?.(a)}>{a.name}</button>
                  </span>
                ))}
                {data.cast.length > castLimit && (
                  <button
                    className="sm-allcast"
                    onClick={() => setCastLimit(data.cast.length)}
                  >
                    Show all cast ▾
                  </button>
                )}
              </div>
            )}
            {!!data?.genres?.length && (
              <p>
                Genres{'\u3000'}{data.genres.map((g: any) => g.name || g).join(', ')}
              </p>
            )}
          </aside>
        </div>
        {series && !!data?.seasons?.length && (
          <>
            <div className="sm-actions">
              <h2>Episodes</h2>
              <StreamMenu
                label="Season"
                value={String(season)}
                onChange={(v) => setSeason(Number(v))}
                options={data.seasons.map((s: any) => ({
                  value: String(s.season_number),
                  label: s.name || 'Season ' + s.season_number,
                }))}
              />
            </div>
            {episodes.map((e) => {
              const n = e.episode_number || e.number;
              return (
                <button
                  className="sm-episode"
                  key={n}
                  disabled={!canPlay}
                  onClick={() => onPlay(current, season, n)}
                >
                  <b>{n}</b>
                  {(e.thumbnail || e.still_path) && (
                    <img
                      loading="lazy"
                      alt=""
                      onError={(ev) => {
                        const img = ev.currentTarget;
                        if (image && img.getAttribute('src') !== image)
                          img.src = image;
                        else img.hidden = true;
                      }}
                      src={e.thumbnail || artwork(e.still_path, 'w300')}
                    />
                  )}
                  <div>
                    <strong>{e.name || 'Episode ' + n}</strong>
                    <p>{e.overview}</p>
                  </div>
                </button>
              );
            })}
          </>
        )}
      </div>
      {onSelectMedia && (
        <Tiles
          grid
          items={data?.related || []}
          name="More Like This"
          open={onSelectMedia}
        />
      )}
    </Modal>
  );
}
