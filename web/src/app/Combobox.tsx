import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';

/** The most matches a list shows; typing more narrows it. */
const SHOWN = 200;

/**
 * A text field that offers the values of `options` that hold what is typed, in a popover list drawn like a select's.
 * Typing still writes the field; choosing an option writes that option.
 */
export function Combobox({
  value,
  options,
  onChange,
  placeholder,
  'aria-label': ariaLabel,
  'aria-invalid': ariaInvalid,
}: {
  value: string;
  options: readonly string[];
  onChange: (value: string) => void;
  placeholder?: string;
  'aria-label'?: string;
  'aria-invalid'?: boolean;
}) {
  const id = useId(),
    field = useRef<HTMLInputElement>(null),
    list = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(false),
    [query, setQuery] = useState<string | null>(null),
    [active, setActive] = useState(0);
  const needle = (query ?? '').toLocaleLowerCase();
  const matches = (needle ? options.filter((option) => option.toLocaleLowerCase().includes(needle)) : options).slice(
    0,
    SHOWN,
  );

  const place = useCallback(() => {
    const input = field.current,
      popover = list.current;
    if (!input || !popover) return;
    const rect = input.getBoundingClientRect(),
      gap = 6,
      below = innerHeight - rect.bottom - gap - 8,
      above = rect.top - gap - 8;
    const height = Math.min(popover.scrollHeight, 320);
    const up = below < Math.min(height, 200) && above > below;
    popover.style.minWidth = `${rect.width}px`;
    popover.style.maxHeight = `${Math.max(120, Math.min(320, up ? above : below))}px`;
    popover.style.left = `${Math.max(8, Math.min(rect.left, innerWidth - popover.offsetWidth - 8))}px`;
    popover.style.top = up ? 'auto' : `${rect.bottom + gap}px`;
    popover.style.bottom = up ? `${innerHeight - rect.top + gap}px` : 'auto';
  }, []);
  const shown = open && matches.length > 0;
  useLayoutEffect(() => {
    const popover = list.current;
    if (!popover) return;
    if (shown) {
      if (!popover.matches(':popover-open')) popover.showPopover();
      place();
      popover.querySelector<HTMLElement>('[data-active="true"]')?.scrollIntoView({ block: 'nearest' });
    } else if (popover.matches(':popover-open')) popover.hidePopover();
  }, [shown, active, matches.length, place]);
  useEffect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!field.current?.contains(target) && !list.current?.contains(target)) close();
    };
    const moved = (event: Event) => {
      if (event.target !== list.current) place();
    };
    document.addEventListener('pointerdown', away, true);
    addEventListener('scroll', moved, true);
    addEventListener('resize', place);
    return () => {
      document.removeEventListener('pointerdown', away, true);
      removeEventListener('scroll', moved, true);
      removeEventListener('resize', place);
    };
  }, [open, place]);

  function close() {
    setOpen(false);
    setQuery(null);
  }
  function choose(option: string | undefined) {
    close();
    if (option !== undefined && option !== value) onChange(option);
  }
  function key(event: KeyboardEvent<HTMLInputElement>) {
    const last = matches.length - 1;
    const moves: Record<string, () => number> = {
      ArrowDown: () => Math.min(last, active + 1),
      ArrowUp: () => Math.max(0, active - 1),
      PageDown: () => Math.min(last, active + 8),
      PageUp: () => Math.max(0, active - 8),
    };
    const move = moves[event.key];
    if (move) {
      event.preventDefault();
      if (!open) {
        setOpen(true);
        setActive(Math.max(0, matches.indexOf(value)));
      } else setActive(move());
    } else if (event.key === 'Enter' && shown) {
      event.preventDefault();
      choose(matches[active]);
    } else if (event.key === 'Escape' && open) {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === 'Tab') close();
  }

  return (
    <>
      <input
        ref={field}
        role="combobox"
        value={query ?? value}
        placeholder={placeholder}
        aria-label={ariaLabel}
        aria-invalid={ariaInvalid}
        aria-autocomplete="list"
        aria-expanded={shown}
        aria-controls={`${id}-list`}
        aria-activedescendant={shown ? `${id}-${active}` : undefined}
        spellCheck={false}
        autoComplete="off"
        onFocus={() => {
          setOpen(true);
          setActive(Math.max(0, matches.indexOf(value)));
        }}
        onClick={() => setOpen(true)}
        onChange={(event) => {
          setQuery(event.target.value);
          setActive(0);
          setOpen(true);
          onChange(event.target.value);
        }}
        onBlur={() => setQuery(null)}
        onKeyDown={key}
      />
      <ul
        ref={list}
        id={`${id}-list`}
        role="listbox"
        popover="manual"
        className="select-list"
        aria-label={ariaLabel}
        onMouseDown={(event) => event.preventDefault()}
      >
        {matches.map((option, index) => (
          <li
            key={option}
            id={`${id}-${index}`}
            role="option"
            aria-selected={option === value}
            data-active={index === active}
            onMouseMove={() => index !== active && setActive(index)}
            onClick={(event) => {
              event.preventDefault();
              choose(option);
            }}
          >
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="M3.5 8.5l3 3 6-7" />
            </svg>
            <span>{option}</span>
          </li>
        ))}
      </ul>
    </>
  );
}
