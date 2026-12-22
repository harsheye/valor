import { useEffect, useRef, type ReactNode } from 'react';
import { ArrowLeft, ChevronLeft, ChevronRight, X } from 'lucide-react';
import { asVideo, type Title } from './catalog';
import type { VideoItem } from '../../types/media';
import './online.css';

export function Modal({
  children,
  onClose,
  onBack,
  label,
}: {
  children: ReactNode;
  onClose: () => void;
  onBack?: () => void;
  label: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog
      ref={ref}
      className="stream-modal"
      aria-label={label}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <article>
        <div className="sm-nav">
          {onBack && (
            <button aria-label="Back" onClick={onBack}>
              <ArrowLeft />
            </button>
          )}
          <button aria-label="Close" onClick={onClose}>
            <X />
          </button>
        </div>
        {children}
      </article>
    </dialog>
  );
}

export function Tiles({
  items,
  name,
  open,
  grid = false,
}: {
  items: Title[];
  name: string;
  open: (v: VideoItem) => void;
  grid?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  function slide(n: number) {
    const row = ref.current!;
    row.scrollBy({ left: n * row.clientWidth * 0.89, behavior: 'smooth' });
  }
  if (!items.length) return null;
  return (
    <section className="sm-row">
      <header>
        <h2>{name}</h2>
        {!grid && (
          <>
            <button aria-label={'Previous ' + name} onClick={() => slide(-1)}>
              <ChevronLeft />
            </button>
            <button aria-label={'Next ' + name} onClick={() => slide(1)}>
              <ChevronRight />
            </button>
          </>
        )}
      </header>
      <div className={grid ? 'sm-grid' : 'sm-strip'} ref={ref}>
        {items.map((t) => (
          <button
            key={t.type + t.id}
            className="sm-tile"
            onClick={() => open(asVideo(t))}
          >
            {(t.backdropUrl || t.posterPath) && (
              <img loading="lazy" alt="" src={t.backdropUrl || t.posterPath} />
            )}
            <strong>
              {t.watched && <span aria-label="Watched">✓ </span>}
              {t.title}
            </strong>
            {grid && (
              <span>
                {[t.year, t.type === 'tv' ? 'Series' : 'Movie']
                  .filter(Boolean)
                  .join(' · ')}
              </span>
            )}
            {!!t.progressPercent && (
              <progress value={t.progressPercent} max={100} />
            )}
          </button>
        ))}
      </div>
    </section>
  );
}
