/** One selectable item: a revision of a configuration, or an entry such as a catalog that has no revision. */
export interface Entry {
  key: string;
  id: string;
  revision?: number;
  label?: string;
  /** A short mark after the label, such as an instance's driver. */
  badge?: string;
  current: boolean;
  select: () => void;
}

/** The entries of one ID in ascending revision order. */
export interface Group {
  id: string;
  entries: Entry[];
}

/** Groups entries by ID in the order each ID first appears, with the revisions of an ID in ascending order. */
export function groupEntries(entries: Entry[]): Group[] {
  const groups = new Map<string, Entry[]>();
  for (const entry of entries) groups.set(entry.id, [...(groups.get(entry.id) ?? []), entry]);
  return [...groups].map(([id, items]) => ({
    id,
    entries: items.toSorted((a, b) => (a.revision ?? 0) - (b.revision ?? 0)),
  }));
}
