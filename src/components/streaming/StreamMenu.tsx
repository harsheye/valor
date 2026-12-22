import { useEffect, useRef, useState } from 'react';
import { Check, ChevronDown } from 'lucide-react';
import './online.css';

export function StreamMenu({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  options: { value: string; label: string }[];
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const dismiss = (e: Event) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener('pointerdown', dismiss);
    const selected = ref.current?.querySelector<HTMLButtonElement>(
      '[aria-checked=true]',
    );
    selected?.focus({ preventScroll: true });
    selected?.scrollIntoView({ block: 'nearest' });
    return () => document.removeEventListener('pointerdown', dismiss);
  }, [open]);
  return (
    <div
      className="sm-menu"
      ref={ref}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false);
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && open) {
          e.preventDefault();
          e.stopPropagation();
          setOpen(false);
          button.current?.focus();
        }
        if (['ArrowDown', 'ArrowUp'].includes(e.key)) {
          e.preventDefault();
          if (!open) {
            setOpen(true);
            return;
          }
          const list = Array.from(
            ref.current!.querySelectorAll<HTMLButtonElement>(
              '[role=menuitemradio]',
            ),
          );
          list[
            (list.indexOf(document.activeElement as HTMLButtonElement) +
              (e.key === 'ArrowDown' ? 1 : -1) +
              list.length) %
              list.length
          ]?.focus();
        }
      }}
    >
      <button
        ref={button}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {options.find((o) => o.value === value)?.label || label}
        <ChevronDown size={17} />
      </button>
      {open && (
        <div role="menu" aria-label={label}>
          {options.map((o) => (
            <button
              role="menuitemradio"
              aria-checked={value === o.value}
              key={o.value}
              onClick={() => {
                onChange(o.value);
                setOpen(false);
                button.current?.focus();
              }}
            >
              {o.label}
              {o.value === value && <Check size={17} />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
