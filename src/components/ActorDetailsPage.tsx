import { useEffect, useState } from 'react';
import { profileFor, filmography, type Profile } from './streaming/Person';
import { Heart, ExternalLink } from 'lucide-react';
import type { VideoItem } from '../types/media';
import { actorCredits, titleFrom, type Title } from './streaming/catalog';
import { creditsOf } from './streaming/releases';
import { useFollowing } from './streaming/Following';
import { Modal, Tiles } from './streaming/Views';

export function ActorDetailsPage({
  actorId: id,
  actorName: name,
  onClose,
  onBack,
  onSelectMedia,
  tmdbApiKey,
}: {
  actorId: number;
  actorName: string;
  profilePath?: string;
  onClose: () => void;
  onBack?: () => void;
  onSelectMedia: (video: VideoItem) => void;
  tmdbApiKey?: string;
}) {
  const { state, toggle, error } = useFollowing();
  const saved = state.actors.some((a) => a.id === id);
  const [items, setItems] = useState<Title[]>([]);
  const [status, setStatus] = useState('Loading credits…');
  const [profile, setProfile] = useState<Profile>({});
  useEffect(() => {
    let active = true;
    const credits = new Map<string, Title>();
    function merge(rows: any[]) {
      if (!active) return;
      for (const row of rows) {
        const t = titleFrom(row);
        const key = t.imdbId || t.type + t.id;
        if (!credits.has(key) || row.cast) credits.set(key, t);
      }
      setItems(
        [...credits.values()].sort((a, b) =>
          (b.date || '').localeCompare(a.date || ''),
        ),
      );
    }
    const info = profileFor({ id, name }, tmdbApiKey).then(async (p) => {
      if (!active) return;
      setProfile(p);
      if (p.entity) merge(await filmography(p.entity));
    });
    const catalog = actorCredits({ id, name }, tmdbApiKey, true).then((data) =>
      merge(creditsOf(data)),
    );
    Promise.allSettled([info, catalog]).then(() => {
      if (active) setStatus(credits.size ? '' : 'No credits available.');
    });
    return () => {
      active = false;
    };
  }, [id, name, tmdbApiKey]);
  return (
    <Modal label={name} onClose={onClose} onBack={onBack}>
      <div className="sm-hero sm-person">
        {profile.photo && (
          <img
            alt=""
            src={profile.photo}
            onError={(e) => (e.currentTarget.hidden = true)}
          />
        )}
        <div>
          <small>ACTOR</small>
          <h1>{name}</h1>
          <div className="sm-actions">
            <button aria-pressed={saved} onClick={() => toggle({ id, name })}>
              <Heart fill={saved ? '#e50914' : 'none'} />
              {saved ? 'Saved' : 'Save actor'}
            </button>
            {profile.instagram &&
              /^[a-zA-Z0-9._]{1,30}$/.test(profile.instagram) && (
                <a
                  href={'https://www.instagram.com/' + profile.instagram + '/'}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  <ExternalLink size={19} />@{profile.instagram}
                </a>
              )}
          </div>
          <p>
            {saved
              ? 'New releases will appear in My actors.'
              : 'Save this actor for new release alerts.'}
          </p>
          {error && <p>{error}</p>}
          {status && !items.length && <p>{status}</p>}
        </div>
      </div>
      <Tiles grid items={items} open={onSelectMedia} name="Movies and Series" />
    </Modal>
  );
}
