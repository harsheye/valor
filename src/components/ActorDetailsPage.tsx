import { useEffect, useState } from 'react';
import { Heart } from 'lucide-react';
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
  useEffect(() => {
    let active = true;
    actorCredits({ id, name }, tmdbApiKey)
      .then((data) => {
        if (!active) return;
        const titles = creditsOf(data)
          .map(titleFrom)
          .sort((a, b) => (b.date || '').localeCompare(a.date || ''));
        setItems(titles);
        setStatus(
          data.limited
            ? 'Showing matching cast credits from a limited catalog.'
            : titles.length
              ? ''
              : 'No credits available.',
        );
      })
      .catch(() => {
        if (active) setStatus('Could not load credits.');
      });
    return () => {
      active = false;
    };
  }, [id, name, tmdbApiKey]);
  return (
    <Modal label={name} onClose={onClose} onBack={onBack}>
      <div className="sm-body">
        <h1>{name}</h1>
        <div className="sm-actions">
          <button aria-pressed={saved} onClick={() => toggle({ id, name })}>
            <Heart fill={saved ? '#e50914' : 'none'} />
            {saved ? 'Saved' : 'Save actor'}
          </button>
        </div>
        <p>
          {saved
            ? 'New releases will appear in My actors.'
            : 'Save this actor for new release alerts.'}
        </p>
        {error && <p>{error}</p>}
        {status && <p>{status}</p>}
      </div>
      <Tiles grid items={items} open={onSelectMedia} name="Movies and Series" />
    </Modal>
  );
}
