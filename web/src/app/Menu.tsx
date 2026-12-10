import { useEffect, useId, useRef, type ReactNode } from 'react';

const icons = {
  more: 'M4.5 10h.01 M10 10h.01 M15.5 10h.01',
  plus: 'M10 4v12 M4 10h12',
  write: 'M11 4H4v12h12V9 M8.5 11.5l.5-2.5 6.5-6.5 2 2-6.5 6.5z',
  panel: 'M3 4h14v12H3z M8 4v12',
  send: 'M10 16V4 M5 9l5-5 5 5',
  stop: 'M6 6h8v8H6z',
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
