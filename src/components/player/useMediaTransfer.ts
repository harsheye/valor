import { useEffect, useRef, type RefObject } from 'react';

export type Transfer = { bytes: number; lastEnd: number; rate: number };
export type TransferRef = RefObject<Transfer | null>;

export function recordTransfer(ref: TransferRef, bytes: number, start: number, end: number) {
  if (bytes <= 0) return;
  ref.current = {
    bytes: (ref.current?.bytes ?? 0) + bytes,
    lastEnd: end,
    rate: end > start ? bytes * 1000 / (end - start) : 0,
  };
}

// Observe completed media ranges only. Local files and opaque responses have no network reading.
export function useMediaTransfer(video: RefObject<HTMLVideoElement | null>, id: string, remote: boolean) {
  const transfer = useRef<Transfer | null>(null);
  useEffect(() => {
    transfer.current = null;
    if (!remote || typeof PerformanceObserver === 'undefined') return;
    const observer = new PerformanceObserver(list => {
      const element = video.current;
      if (!element) return;
      for (const entry of list.getEntries() as PerformanceResourceTiming[]) {
        if (entry.name !== (element.currentSrc || element.src) || entry.initiatorType !== 'video') continue;
        recordTransfer(transfer, entry.transferSize, entry.startTime, entry.responseEnd);
      }
    });
    observer.observe({ entryTypes: ['resource'] });
    return () => observer.disconnect();
  }, [video, id, remote]);
  return transfer;
}
