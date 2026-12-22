import { useVideoColorSettings } from './ToneMappingFilters';
import './CinemaControls.css';

// Keep the same source artwork as valor-ui's CinemaIcon mapping.
const icons = import.meta.glob<string>('./cinema/*', { eager: true, import: 'default', query: '?url' });

export function CinemaIcon({ name }: { name: string }) {
  const file = name.endsWith('.png') ? name : name + '.svg';
  return <img className="cinema-icon" src={icons['./cinema/' + file]} draggable={false} alt="" />;
}

export function CinemaZoom({ resetAspect, cover }: { resetAspect: () => void; cover: boolean }) {
  const [color, update] = useVideoColorSettings();
  const zoomed = cover || color.pictureFit !== 'fit';
  return (
    <button type="button" className="cast-btn" title={zoomed ? 'Fit to screen' : 'Fill screen'}
      onClick={() => {
        resetAspect();
        update({ pictureFit: zoomed ? 'fit' : 'fill' });
      }}>
      <CinemaIcon name={zoomed ? 'arrows-in-simple' : 'frame-corners'} />
    </button>
  );
}
