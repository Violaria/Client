import {
  Children,
  Fragment,
  isValidElement,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import type { KeyboardEvent, ReactNode } from 'react';

/** The change a native select reports; call sites read `target.value` as before. */
export type SelectChange = { target: { value: string }; currentTarget: { value: string } };

type Item = { value: string; label: ReactNode; text: string; disabled: boolean; group?: string };

function textOf(node: ReactNode): string {
  if (node === null || node === undefined || typeof node === 'boolean') return '';
  if (typeof node === 'string' || typeof node === 'number') return String(node);
  if (Array.isArray(node)) return node.map(textOf).join('');
  if (isValidElement(node)) return textOf((node.props as { children?: ReactNode }).children);
  return '';
}

/** Reads `<option>` and `<optgroup>` children the way a native select does. */
function collect(children: ReactNode, group?: string, out: Item[] = []): Item[] {
  Children.forEach(children, (child) => {
    if (!isValidElement(child)) return;
    const props = child.props as { value?: unknown; children?: ReactNode; disabled?: boolean; label?: string };
    if (child.type === Fragment) collect(props.children, group, out);
    else if (child.type === 'optgroup') collect(props.children, props.label, out);
    else if (child.type === 'option') {
      const text = textOf(props.children);
      out.push({
        value: props.value === undefined ? text : String(props.value),
        label: props.children,
        text,
        disabled: !!props.disabled,
        group,
      });
    }
  });
  return out;
}

/**
 * A select drawn by the console: the trigger is a combobox button and the options open in a popover listbox.
 * It takes the same `<option>` children, `value` and `onChange` as a native select.
 */
export function Select({
  value,
  onChange,
  disabled,
  className,
  children,
  'aria-label': ariaLabel,
  'aria-invalid': ariaInvalid,
}: {
  value: string | number;
  onChange: (event: SelectChange) => void;
  disabled?: boolean;
  className?: string;
  children: ReactNode;
  'aria-label'?: string;
  'aria-invalid'?: boolean | 'true' | 'false';
}) {
  const items = collect(children);
  const current = String(value);
  const selected = Math.max(
    0,
    items.findIndex((item) => item.value === current),
  );
  const id = useId(),
    trigger = useRef<HTMLButtonElement>(null),
    list = useRef<HTMLUListElement>(null),
    typed = useRef({ text: '', at: 0 });
  const [open, setOpen] = useState(false),
    [active, setActive] = useState(selected);

  const place = useCallback(() => {
    const button = trigger.current,
      popover = list.current;
    if (!button || !popover) return;
    const rect = button.getBoundingClientRect(),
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

  useLayoutEffect(() => {
    const popover = list.current;
    if (!popover) return;
    if (open) {
      if (!popover.matches(':popover-open')) popover.showPopover();
      place();
      popover.querySelector<HTMLElement>('[data-active="true"]')?.scrollIntoView({ block: 'nearest' });
    } else if (popover.matches(':popover-open')) popover.hidePopover();
  }, [open, active, place]);

  useEffect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!trigger.current?.contains(target) && !list.current?.contains(target)) setOpen(false);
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

  function choose(index: number) {
    const item = items[index];
    setOpen(false);
    if (!item || item.disabled) return;
    if (item.value !== current) onChange({ target: { value: item.value }, currentTarget: { value: item.value } });
  }
  function show() {
    setActive(selected);
    setOpen(true);
  }
  function step(from: number, delta: number) {
    if (!items.length) return from;
    let next = from;
    for (let i = 0; i < items.length; i++) {
      next = Math.max(0, Math.min(items.length - 1, next + delta));
      if (!items[next]!.disabled) return next;
      if (next === 0 || next === items.length - 1) break;
    }
    return from;
  }
  function seek(key: string) {
    const now = Date.now(),
      memory = typed.current;
    memory.text = now - memory.at > 700 ? key : memory.text + key;
    memory.at = now;
    const start = open ? active : selected,
      needle = memory.text.toLocaleLowerCase();
    for (let i = 1; i <= items.length; i++) {
      const index = (start + (memory.text.length > 1 ? i - 1 : i)) % items.length;
      const item = items[index]!;
      if (!item.disabled && item.text.toLocaleLowerCase().startsWith(needle)) return index;
    }
    return -1;
  }
  function key(event: KeyboardEvent<HTMLButtonElement>) {
    if (!open) {
      if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(event.key)) {
        event.preventDefault();
        show();
      } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
        const found = seek(event.key);
        if (found >= 0) choose(found);
      }
      return;
    }
    const moves: Record<string, () => number> = {
      ArrowDown: () => step(active, 1),
      ArrowUp: () => step(active, -1),
      PageDown: () => step(active, 8),
      PageUp: () => step(active, -8),
      Home: () => step(-1, 1),
      End: () => step(items.length, -1),
    };
    const move = moves[event.key];
    if (move) {
      event.preventDefault();
      setActive(move());
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      choose(active);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
    } else if (event.key === 'Tab') setOpen(false);
    else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      const found = seek(event.key);
      if (found >= 0) setActive(found);
    }
  }

  const shown = items[selected];
  let group: string | undefined;
  return (
    <>
      <button
        ref={trigger}
        type="button"
        role="combobox"
        className={className ? `select-trigger ${className}` : 'select-trigger'}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={`${id}-list`}
        aria-activedescendant={open ? `${id}-${active}` : undefined}
        aria-label={ariaLabel}
        aria-invalid={ariaInvalid}
        data-value={current}
        disabled={disabled}
        onClick={(event) => {
          event.preventDefault();
          if (open) setOpen(false);
          else show();
        }}
        onKeyDown={key}
      >
        <span className="select-value">{shown ? shown.label : ''}</span>
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 6l4 4 4-4" />
        </svg>
      </button>
      <ul
        ref={list}
        id={`${id}-list`}
        role="listbox"
        popover="manual"
        className="select-list"
        aria-label={ariaLabel}
        onMouseDown={(event) => event.preventDefault()}
      >
        {items.map((item, index) => {
          const heading = item.group !== group && item.group !== undefined;
          group = item.group;
          return (
            <Fragment key={index}>
              {heading && (
                <li role="presentation" className="select-group">
                  {item.group}
                </li>
              )}
              <li
                id={`${id}-${index}`}
                role="option"
                aria-selected={index === selected}
                aria-disabled={item.disabled || undefined}
                data-value={item.value}
                data-active={index === active}
                data-grouped={item.group !== undefined || undefined}
                onMouseMove={() => !item.disabled && index !== active && setActive(index)}
                onClick={(event) => {
                  event.preventDefault();
                  choose(index);
                  trigger.current?.focus();
                }}
              >
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <path d="M3.5 8.5l3 3 6-7" />
                </svg>
                <span>{item.label}</span>
              </li>
            </Fragment>
          );
        })}
      </ul>
    </>
  );
}
