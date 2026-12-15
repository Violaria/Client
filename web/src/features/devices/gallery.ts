import type { DeviceList, DeviceView } from '@armillary/protocol';
import { validate } from '../../protocol.ts';

/** Public, build-specific presentation data. Never insert these into the Host's device list. */
export function galleryProfiles(input?: string): DeviceView[] {
  if (!input) return [];
  try {
    const list: unknown = JSON.parse(input);
    validate('DeviceList', list);
    return (list as DeviceList).Items;
  } catch {
    return [];
  }
}

/** Reserve all real identities first, including offline and revoked devices. */
export function extraCards(
  members: readonly DeviceView[],
  profiles: readonly DeviceView[],
  now = Date.now(),
): DeviceView[] {
  if (!profiles.length) return [];
  const names = new Set(members.map((device) => device.Name));
  const ids = new Set(members.map((device) => device.Id));
  let number = members.reduce((max, device) => Math.max(max, device.Number), 0);
  const cards: DeviceView[] = [];
  for (const profile of profiles) {
    if (names.has(profile.Name) || ids.has(profile.Id)) continue;
    names.add(profile.Name);
    ids.add(profile.Id);
    const at = new Date(now).toISOString();
    cards.push({
      ...profile,
      Number: ++number,
      SeenAt: at,
      CapabilitiesAt: at,
      LeaseExpiresAt: new Date(now + 120000).toISOString(),
    });
  }
  return cards;
}
