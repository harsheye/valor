import type { TransferRef } from './useMediaTransfer';
import { useEffect, useState, type RefObject } from 'react';

export function PlaybackStats({ videoRef, transfer }: {
  videoRef: RefObject<HTMLVideoElement | null>;
  transfer: TransferRef;
}) {
  const [, refresh] = useState(0);
  useEffect(() => {
    const timer = window.setInterval(() => refresh(n => n + 1), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const video = videoRef.current;
  let ahead = 0;
  if (video) {
    const ranges = video.buffered;
    for (let i = 0; i < ranges.length; i++) {
      if (ranges.start(i) <= video.currentTime && video.currentTime < ranges.end(i)) {
        ahead = ranges.end(i) - video.currentTime;
        break;
      }
    }
  }
  const stats = transfer.current;
  const rate = stats && performance.now() - stats.lastEnd < 3000 ? stats.rate : 0;
  return <>
    {[
      ['Buffer ahead', ahead.toFixed(1) + ' s'],
      ['Download speed', stats ? (rate * 8 / 1e6).toFixed(2) + ' Mbps' : '—'],
      ['Bandwidth used', stats ? (stats.bytes / 1e6).toFixed(2) + ' MB' : '—'],
    ].map(([key, value]) => (
      <div className="vop-info-row" key={key}>
        <span className="vop-info-key">{key}</span>
        <span className="vop-info-val">{value}</span>
      </div>
    ))}
  </>;
}
