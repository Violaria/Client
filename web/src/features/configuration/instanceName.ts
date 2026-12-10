import type { Data } from './editor.ts';

/** A driver as the console shows it. */
export const driverName = (id: string) => (id === 'Markdown' ? 'Local Markdown' : id);

/** An instance as its operator names it: its display name, else the label after `@`, with its driver as a badge. */
export function instanceName(item: Data): { label: string; badge?: string } {
  const id = String(item.id ?? '');
  const at = id.indexOf('@');
  const driver = typeof item.driver === 'string' ? item.driver : at > 0 ? id.slice(0, at) : '';
  const shown = typeof item.displayName === 'string' && item.displayName.trim() ? item.displayName.trim() : '';
  return { label: shown || (at > 0 ? id.slice(at + 1) : id), ...(driver ? { badge: driverName(driver) } : {}) };
}
