/** The tabs of the Session page. A tab shows a Session or, as HOME, the place a new one is begun. Pure data. */
export const HOME = '';

/** The tabs once `to` shows where `from` did: in its own tab, else in the tab left. */
export function shown(tabs: readonly string[], from: string, to: string): string[] {
  // A place to begin a Session closes when a Session is taken up elsewhere.
  if (tabs.includes(to)) return from === HOME && to !== HOME ? tabs.filter((tab) => tab !== HOME) : [...tabs];
  if ((to === HOME && tabs.length > 1) || !tabs.includes(from)) return [...tabs, to];
  return tabs.map((tab) => (tab === from ? to : tab));
}
/** The tab shown after `closing` closes: the one that takes its place, or the one before it. */
export function after(tabs: readonly string[], closing: string): string {
  const position = tabs.indexOf(closing);
  return tabs[position + 1] ?? tabs[position - 1] ?? HOME;
}
/** The tabs whose Session still exists. The one on show stays: a Session just made is not listed yet. */
export function remaining(tabs: readonly string[], known: ReadonlySet<string>, selected: string): string[] {
  return tabs.filter((tab) => tab === HOME || tab === selected || known.has(tab));
}
/** The tabs to begin with. One tab alone is no arrangement to bring back. */
export function restored(saved: unknown, selected: string): string[] {
  const tabs = Array.isArray(saved) ? [...new Set(saved.filter((tab) => typeof tab === 'string' && tab !== HOME))] : [];
  if (tabs.length < 2) return [selected];
  return tabs.includes(selected) ? tabs : [...tabs, selected];
}
