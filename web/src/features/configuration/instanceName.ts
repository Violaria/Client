import type { Data } from './editor.ts';

/** The fields of an instance that name it, saved or frozen in a Session. */
type Named = {
  readonly Id?: unknown;
  readonly Revision?: unknown;
  readonly Driver?: unknown;
  readonly DisplayName?: unknown;
};

/** A driver as the console shows it. */
export function driverName(id: string) {
  switch (id) {
    case 'Markdown':
      return 'Local Markdown';
    case 'Meta':
      return 'Muse';
    case 'LMStudio':
      return 'LM Studio';
    default:
      return id;
  }
}

/** An instance as its operator names it: its display name, else the label after `@` of an ID of the older `Driver@Label` form, else its ID; its driver is a badge. */
export function instanceName(item: Named): { label: string; badge?: string } {
  const id = String(item.Id ?? '');
  const at = id.indexOf('@');
  const driver = typeof item.Driver === 'string' ? item.Driver : at > 0 ? id.slice(0, at) : '';
  const shown = typeof item.DisplayName === 'string' && item.DisplayName.trim() ? item.DisplayName.trim() : '';
  return { label: shown || (at > 0 ? id.slice(at + 1) : id), ...(driver ? { badge: driverName(driver) } : {}) };
}

/** The newest revision of each instance in `items`, by ID. */
export function newestInstances(items: readonly Data[]): Map<string, Data> {
  const newest = new Map<string, Data>();
  for (const item of items)
    if (Number(item.Revision) > Number(newest.get(String(item.Id))?.Revision ?? 0)) newest.set(String(item.Id), item);
  return newest;
}

/** The name and driver of instance `id`, from the newest of its revisions in `items`; the name survives a rename that the reference does not follow. */
export function instanceText(id: unknown, items: readonly Named[]): string {
  const newest = items.reduce<Named | undefined>(
    (top, item) => (item.Id === id && Number(item.Revision) > Number(top?.Revision ?? 0) ? item : top),
    undefined,
  );
  const { label, badge } = instanceName(newest ?? { Id: id });
  return badge ? `${label} · ${badge}` : label;
}

// A name has no leading or trailing spaces; the Protocol allows 64 characters.
const NAME = /^\S(.*\S)?$/;

/** Why a new instance cannot take `name` with `driver`: an invalid name, or another instance of the driver with that name. */
export function instanceNameProblem(
  name: string,
  driver: string,
  items: readonly Data[],
): 'instanceLabelInvalid' | 'instanceTaken' | undefined {
  if (!driver || !NAME.test(name) || [...name].length > 64) return 'instanceLabelInvalid';
  for (const item of newestInstances(items).values())
    if (item.Driver === driver && instanceName(item).label === name) return 'instanceTaken';
  return undefined;
}
