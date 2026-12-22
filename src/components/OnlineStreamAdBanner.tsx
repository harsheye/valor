import { useRef } from 'react';
import { Info, X } from 'lucide-react';
import './streaming/online.css';

export function OnlineStreamAdBanner({
  onDismiss,
  className,
}: {
  onDismiss?: () => void;
  className?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  return (
    <>
      <button
        type="button"
        className={'sm-notice-icon ' + (className || '')}
        aria-label="Playback information"
        onClick={() => ref.current?.showModal()}
      >
        <Info size={20} />
      </button>
      <dialog
        ref={ref}
        className="sm-notice"
        aria-labelledby="sm-notice-title"
        onClose={onDismiss}
        onClick={(e) => {
          if (e.target === e.currentTarget) ref.current?.close();
        }}
      >
        <article>
          <button
            className="sm-notice-icon"
            aria-label="Close"
            onClick={() => ref.current?.close()}
          >
            <X size={20} />
          </button>
          <small>ONLINE STREAM</small>
          <h2 id="sm-notice-title">Before you play</h2>
          <p>
            Clicking inside the external player may open{' '}
            <strong>ads or new tabs</strong>. These come from the streaming
            provider.
          </p>
          <h3>Keyboard shortcuts</h3>
          <dl>
            {[
              ['Space', 'Play or pause'],
              ['← →', 'Seek 10 seconds'],
              ['F', 'Fullscreen'],
              ['M', 'Mute or unmute'],
            ].map(([key, title]) => (
              <div key={key}>
                <dt>
                  <kbd>{key}</kbd>
                </dt>
                <dd>{title}</dd>
              </div>
            ))}
          </dl>
          <p>
            Playback blocked? Choose another <strong>Source</strong> in the top
            right.
          </p>
          <button className="sm-ack" onClick={() => ref.current?.close()}>
            Got it
          </button>
        </article>
      </dialog>
    </>
  );
}
