type Track = { id: string; streamIndex?: number };
type Option = { type: string; streamIndex?: number; track?: Track | null };

// The first menu item is Original (audio) or Off (subtitles).
export function nextTrackIndex(options: Option[], selected: Track | null, activeIndex: number | null = null) {
  if (!options.length) return -1;
  const active = !selected && activeIndex !== null
    ? options.findIndex(option => option.type === 'embedded' && option.streamIndex === activeIndex)
    : 0;
  const current = selected ? options.findIndex(option => {
    if (option.type === 'custom') return option.track?.id === selected.id;
    if (option.type !== 'embedded') return false;
    if (selected.streamIndex !== undefined) return option.streamIndex === selected.streamIndex;
    return /^(?:(?:embed|remote)-(?:aud|sub)-)?\d+$/.test(selected.id)
      && selected.id.split('-').pop() === String(option.streamIndex);
  }) : active;
  return (Math.max(current, 0) + 1) % options.length;
}
