import type { DeviceAbility } from '@armillary/protocol';

const ORDER: DeviceAbility[] = ['Commands', 'Transfer', 'Shell', 'Watch', 'Operate'];
/** What a newly listed device may do. Its screens are granted one computer at a time. */
export const USUAL: DeviceAbility[] = ['Commands', 'Transfer', 'Shell'];

/** Operating a screen includes watching it, so the two are switched together. */
export function switched(held: readonly DeviceAbility[], key: DeviceAbility): DeviceAbility[] {
  const next = new Set(held);
  if (next.delete(key)) {
    if (key === 'Watch') next.delete('Operate');
  } else {
    next.add(key);
    if (key === 'Operate') next.add('Watch');
  }
  return ORDER.filter((item) => next.has(item));
}
