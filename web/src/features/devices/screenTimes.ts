import type { ScreenTimeUpdate, ScreenTimeUse } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

/** Whole minutes, and one decimal below ten. */
export function minutes(milliseconds: number): string {
  const spent = milliseconds / 60_000;
  return spent < 10 ? String(Math.floor(spent * 10) / 10) : String(Math.floor(spent));
}

/** An empty field sets no allowance. */
export function allowance(name: 'WeekMinutes' | 'SessionMinutes', text: string): Partial<ScreenTimeUpdate> {
  const value = Number(text);
  return text.trim() && Number.isSafeInteger(value) && value > 0 ? { [name]: value } : {};
}

/** What is left of an allowance, said from its half on. */
export function allowanceLeft(use: ScreenTimeUse | undefined, t: Translate): string | undefined {
  if (!use || use.UsedMs * 2 < use.LimitMs) return;
  const left = Math.max(0, use.LimitMs - use.UsedMs);
  return left
    ? t('screenTimeLeft', { Scope: use.Scope, Minutes: minutes(left) })
    : t('screenTimeUsedUp', { Scope: use.Scope });
}

/** The same from the answer of a phone or screen tool. */
export function allowanceOf(content: unknown, t: Translate): string | undefined {
  const use = (content as { Allowance?: Partial<ScreenTimeUse> } | null | undefined)?.Allowance;
  if (!use || (use.Scope !== 'Week' && use.Scope !== 'Session')) return;
  if (!Number.isSafeInteger(use.UsedMs) || !Number.isSafeInteger(use.LimitMs)) return;
  return allowanceLeft(use as ScreenTimeUse, t);
}
