import { useEffect, useId, useRef, type ReactNode } from 'react';

const icons = {
  more: 'M4.5 10h.01 M10 10h.01 M15.5 10h.01',
  plus: 'M10 4v12 M4 10h12',
  code: 'M7 4H5.5v4.5L4 10l1.5 1.5V16H7 M13 4h1.5v4.5L16 10l-1.5 1.5V16H13',
  refresh: 'M16.3 8A6.5 6.5 0 1 0 16.3 12 M16.5 3.5v4.5H12',
  undo: 'M7 4L3.5 7.5 7 11 M3.5 7.5H12a4.5 4.5 0 0 1 0 9H9',
  plug: 'M7 3v4 M13 3v4 M5 7h10v2.5a5 5 0 0 1-10 0z M10 14.5v3',
  chip: 'M6 6h8v8H6z M8 3v3 M12 3v3 M8 14v3 M12 14v3 M3 8h3 M3 12h3 M14 8h3 M14 12h3',
  coin: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14 M12.5 7.5c-.5-1-1.5-1.3-2.5-1.3-1.5 0-2.5.8-2.5 1.900 0 2.6 5 1.200 5 3.800 0 1.100-1 1.900-2.5 1.900-1 0-2-.4-2.5-1.3 M10 5v10',
  bolt: 'M11 3L5 11h4l-1 6 6-8h-4z',
  write: 'M11 4H4v12h12V9 M8.5 11.5l.5-2.5 6.5-6.5 2 2-6.5 6.5z',
  panel: 'M3 4h14v12H3z M8 4v12',
  send: 'M10 16V4 M5 9l5-5 5 5',
  stop: 'M6 6h8v8H6z',
  details: 'M3 4h14v12H3z M12 4v12',
  close: 'M5 5l10 10 M15 5L5 15',
  back: 'M12 5l-5 5 5 5',
  next: 'M8 5l5 5-5 5',
  task: 'M3 4.5h14v11H3z M6 8l2.5 2L6 12 M10.5 12h3.5',
  agent: 'M10 3v3 M5 6h10v9H5z M8 10v1.5 M12 10v1.5 M2.5 9.5v3 M17.5 9.5v3',
  folder: 'M3 5h5l2 2h7v9H3z',
  session: 'M3 3h14v11H8l-5 3z M6 7h8 M6 10h5',
  device: 'M3 4.5h14v9H3z M7 16.5h6 M10 13.5v3',
  server: 'M3.5 4h13v5h-13z M3.5 11h13v5h-13z M6.5 6.5h.01 M6.5 13.5h.01',
  database:
    'M4 5c0-1.1 2.7-2 6-2s6 .9 6 2-2.7 2-6 2-6-.9-6-2z M4 5v10c0 1.1 2.7 2 6 2s6-.9 6-2V5 M4 10c0 1.1 2.7 2 6 2s6-.9 6-2',
  globe:
    'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14 M3 10h14 M10 3c1.9 2 2.9 4.3 2.9 7s-1 5-2.9 7c-1.9-2-2.9-4.3-2.9-7s1-5 2.9-7',
  eye: 'M2.5 10c2-3.5 4.5-5 7.5-5s5.5 1.5 7.5 5c-2 3.5-4.5 5-7.5 5s-5.5-1.5-7.5-5z M10 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4',
  shield: 'M10 3l6 2v5c0 3.5-2.5 6-6 7-3.5-1-6-3.5-6-7V5z',
  key: 'M7 8h6 M7 12h6 M9 4L8 16 M12 4l-1 12',
  list: 'M4 5.5h.01 M7.5 5.5H16 M4 10h.01 M7.5 10H16 M4 14.5h.01 M7.5 14.5H16',
  tune: 'M4 6h6 M14 6h2 M12 4v4 M4 14h2 M10 14h6 M8 12v4',
  gauge: 'M4 14a6.5 6.5 0 1 1 12 0 M10 13l3-4',
  clock: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14 M10 6v4l2.5 2',
  file: 'M6 3h6l3 3v11H5V3z M12 3v3h3',
  run: 'M7 4.5l8 5.5-8 5.5z',
  text: 'M4 5h12 M4 8.5h12 M4 12h12 M4 15.5h7',
  parts: 'M10 3v4 M5 13v-3h10v3 M8 3h4v4H8z M3 13h4v4H3z M13 13h4v4h-4z M10 7v3',
  memory: 'M4 4h5a2 2 0 0 1 1 .5A2 2 0 0 1 11 4h5v12h-5a2 2 0 0 0-1 .5 2 2 0 0 0-1-.5H4z M10 4.5v12',
  spark: 'M10 3l1.6 5.4L17 10l-5.4 1.6L10 17l-1.6-5.4L3 10l5.4-1.6z',
  person: 'M10 4a3 3 0 1 0 0 6 3 3 0 0 0 0-6 M4 16.5c.5-2.8 3-4.3 6-4.3s5.5 1.5 6 4.3',
  trash: 'M4 6h12 M8 6V4h4v2 M5.5 6l.8 10.5h7.4L14.5 6',
  branch: 'M6 3v14 M6 12c6 0 8-2 8-5 M14 4v3',
  search: 'M9 4a5 5 0 1 0 0 10A5 5 0 0 0 9 4 M12.7 12.7L17 17',
  import: 'M10 3v9 M6.5 8.5L10 12l3.5-3.5 M4 16h12',
  squeeze: 'M4 10h12 M10 2v5 M7.5 5L10 7.5 12.5 5 M10 18v-5 M7.5 15l2.5-2.5 2.5 2.5',
} as const;
export type IconName = keyof typeof icons;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg className="icon" data-icon={name} viewBox="0 0 20 20" aria-hidden="true">
      <path d={icons[name]} />
    </svg>
  );
}

/**
 * A button that opens what it stands for in front of the page. A menu closes when one of its buttons is taken; a panel
 * of fields stays.
 */
export function Menu({
  label,
  icon,
  className = '',
  panel = false,
  disabled,
  children,
  content,
}: {
  label: string;
  icon?: IconName;
  className?: string;
  panel?: boolean;
  disabled?: boolean;
  /** What the button shows in place of an icon. */
  children?: ReactNode;
  content: ReactNode;
}) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  // It opens on the side of the button with more room.
  useEffect(() => {
    const opened = box.current;
    if (!opened) return;
    const place = (event: Event) => {
      if ((event as ToggleEvent).newState !== 'open' || !button.current) return;
      const at = button.current.getBoundingClientRect();
      const low = at.top > innerHeight / 2;
      const right = at.left + at.width / 2 > innerWidth / 2;
      const style = opened.style;
      style.top = low ? 'auto' : `${at.bottom + 6}px`;
      style.bottom = low ? `${innerHeight - at.top + 6}px` : 'auto';
      style.left = right ? 'auto' : `${Math.max(8, at.left)}px`;
      style.right = right ? `${Math.max(8, innerWidth - at.right)}px` : 'auto';
      style.maxHeight = `${(low ? at.top : innerHeight - at.bottom) - 20}px`;
    };
    opened.addEventListener('beforetoggle', place);
    return () => opened.removeEventListener('beforetoggle', place);
  }, []);
  return (
    <>
      <button
        ref={button}
        type="button"
        className={`${icon ? 'icon-button' : 'chip'} ${className}`}
        popoverTarget={id}
        disabled={disabled}
        aria-label={icon ? label : undefined}
        title={label}
      >
        {icon ? <Icon name={icon} /> : children}
      </button>
      <div
        ref={box}
        id={id}
        popover="auto"
        className={panel ? 'menu-box panel' : 'menu-box'}
        aria-label={label}
        onClick={(event) => {
          if (!panel && (event.target as Element).closest('button')) box.current?.hidePopover();
        }}
      >
        {content}
      </div>
    </>
  );
}
