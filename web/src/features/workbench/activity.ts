import type { AttentionItem } from '@armillary/protocol';
import { priority } from './model.ts';
import type { Translate } from '../../l10n.ts';

const later = (left: AttentionItem, right: AttentionItem) => BigInt(left.sequence) > BigInt(right.sequence);

/**
 * What the Sessions are doing: one item for each Session, the one that needs the person or else the latest, and the
 * items of no Session. What needs the person comes first, then the newest.
 */
export function sessionActivity(items: readonly AttentionItem[]): AttentionItem[] {
  const shown = new Map<string, AttentionItem>();
  for (const item of items) {
    const key = item.subject.sessionId ?? item.id;
    const other = shown.get(key);
    const waits = priority(item.kind) === 3;
    const otherWaits = !!other && priority(other.kind) === 3;
    if (!other || (waits && !otherWaits) || (waits === otherWaits && later(item, other))) shown.set(key, item);
  }
  const rank = (item: AttentionItem) => (priority(item.kind) === 3 ? 1 : 0);
  return [...shown.values()].sort(
    (left, right) => rank(right) - rank(left) || (later(left, right) ? -1 : later(right, left) ? 1 : 0),
  );
}

/** How long ago `stamp` was, in the largest whole unit. */
export function age(t: Translate, stamp: string, now = Date.now()): string {
  const minutes = Math.floor((now - Date.parse(stamp)) / 60000);
  if (Number.isNaN(minutes)) return '';
  if (minutes < 1) return t('agoNow');
  if (minutes < 60) return t('agoMinutes', { amount: String(minutes) });
  if (minutes < 1440) return t('agoHours', { amount: String(Math.floor(minutes / 60)) });
  return t('agoDays', { amount: String(Math.floor(minutes / 1440)) });
}
