import { useEffect, useState, useRef, type ReactNode } from 'react';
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
  continuous = false,
}: {
  items: Title[];
  name: string;
  open: (v: VideoItem) => void;
  grid?: boolean;
  continuous?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [limit, setLimit] = useState(9);
  const [page, setPage] = useState(0);
  const [pages, setPages] = useState(1);
  useEffect(() => {
    const el = ref.current;
    if (!el || grid) return;
    const measure = () => {
      const max = el.scrollWidth - el.clientWidth;
      const count = Math.ceil(max / Math.max(1, el.clientWidth * 0.89));
      setPages(count + 1);
      setPage(max ? Math.round((count * el.scrollLeft) / max) : 0);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    el.addEventListener('scroll', measure);
    return () => {
      observer.disconnect();
      el.removeEventListener('scroll', measure);
    };
  }, [items.length, grid]);
  function slide(n: number) {
    const row = ref.current!;
    row.scrollBy({ left: n * row.clientWidth * 0.89, behavior: 'smooth' });
  }
  if (!items.length) return null;
  return (
    <section className="sm-row">
      <header>
        <h2>{name}</h2>
        {!grid && pages > 1 && (
          <span
            className="sm-pages"
            aria-label={'Page ' + (page + 1) + ' of ' + pages}
          >
            {Array.from({ length: pages }, (_, i) => (
              <i key={i} className={page === i ? 'current' : ''} />
            ))}
          </span>
        )}
      </header>
      <div className="sm-track">
        {!grid && page > 0 && (
          <button
            className="sm-arrow prev"
            aria-label={'Previous ' + name}
            onClick={() => slide(-1)}
          >
            <ChevronLeft />
          </button>
        )}
        {!grid && page < pages - 1 && (
          <button
            className="sm-arrow next"
            aria-label={'Next ' + name}
            onClick={() => slide(1)}
          >
            <ChevronRight />
          </button>
        )}
        <div className={grid ? 'sm-grid' : 'sm-strip'} ref={ref}>
          {(grid && !continuous ? items.slice(0, limit) : items).map((t) => (
            <button
              key={t.type + t.id}
              className="sm-tile"
              onClick={() => open(asVideo(t))}
            >
              {(t.backdropUrl || t.posterPath) && (
                <img
                  onError={(e) => {
                    const img = e.currentTarget;
                    if (
                      t.posterPath &&
                      img.getAttribute('src') !== t.posterPath
                    )
                      img.src = t.posterPath;
                    else img.hidden = true;
                  }}
                  loading="lazy"
                  alt=""
                  src={t.backdropUrl || t.posterPath}
                />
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
        {grid && !continuous && items.length > limit && (
          <div className="sm-more">
            <button
              onClick={() => setLimit((n) => n + 9)}
              aria-label={'Show more ' + name}
            >
              <ChevronLeft />
            </button>
            <span>
              {limit} / {items.length}
            </span>
          </div>
        )}
      </div>
    </section>
  );
}
