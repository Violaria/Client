import { useEffect, useState, useSyncExternalStore } from 'react';
import type { ReactNode } from 'react';

export type ToastTone = 'good' | 'bad' | 'wait' | 'info';
type Entry = { id: number; tone: ToastTone; text: ReactNode; detail?: ReactNode; sticky?: boolean };

let entries: Entry[] = [],
  next = 1;
const listeners = new Set<() => void>();
function emit() {
  for (const listener of listeners) listener();
}

/** Shows the result of an operation in the corner notification stack. */
export function toast(
  text: ReactNode,
  tone: ToastTone = 'good',
  options: { detail?: ReactNode; sticky?: boolean } = {},
) {
  const id = next++;
  // What is said again takes the place of what was said, instead of piling up.
  const others = entries.filter((entry) => typeof text !== 'string' || entry.text !== text || entry.tone !== tone);
  entries = [...others.slice(-4), { id, tone, text, ...options }];
  emit();
  return id;
}
export function dismissToast(id: number) {
  entries = entries.filter((entry) => entry.id !== id);
  emit();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

const icons: Record<ToastTone, string> = {
  good: 'M3.5 8.5l3 3 6-7',
  bad: 'M8 4.5v4.5M8 11.5v.01',
  wait: 'M8 4.5v4.5M8 11.5v.01',
  info: 'M8 7v4.5M8 4.5v.01',
};

function Item({ entry, close }: { entry: Entry; close: string }) {
  const [paused, setPaused] = useState(false);
  useEffect(() => {
    if (paused || entry.sticky) return;
    const timer = setTimeout(() => dismissToast(entry.id), entry.tone === 'bad' ? 9000 : 4500);
    return () => clearTimeout(timer);
  }, [paused, entry]);
  return (
    <div
      className={`toast ${entry.tone}`}
      role={entry.tone === 'bad' ? 'alert' : 'status'}
      onPointerEnter={() => setPaused(true)}
      onPointerLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)}
      onBlur={() => setPaused(false)}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d={icons[entry.tone]} />
      </svg>
      <div className="toast-body">
        <strong>{entry.text}</strong>
        {entry.detail}
      </div>
      <button
        type="button"
        className="toast-close"
        aria-label={close}
        title={close}
        onClick={() => dismissToast(entry.id)}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 4l8 8M12 4l-8 8" />
        </svg>
      </button>
    </div>
  );
}

/** The corner stack that every page reports operation results to. */
export function Toaster({ close }: { close: string }) {
  const list = useSyncExternalStore(subscribe, () => entries);
  return (
    <section className="toasts" aria-live="polite">
      {list.map((entry) => (
        <Item key={entry.id} entry={entry} close={close} />
      ))}
    </section>
  );
}
