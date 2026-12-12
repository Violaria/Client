import type { DevicePlatform, DeviceView } from '@armillary/protocol';

/** Why a typed name cannot become the name of a device: empty, its present name, or the name of another device. */
export type RenameProblem = 'empty' | 'unchanged' | 'taken';

/** What stands in the way of naming device `id` `draft`, among the devices of the same principal. */
export function renameProblem(
  devices: readonly Pick<DeviceView, 'Id' | 'Name'>[],
  id: string,
  draft: string,
): RenameProblem | undefined {
  // The Host keeps the name without surrounding spaces and compares names exactly.
  const name = draft.trim();
  if (!name) return 'empty';
  if (devices.find((device) => device.Id === id)?.Name === name) return 'unchanged';
  if (devices.some((device) => device.Id !== id && device.Name === name)) return 'taken';
  return undefined;
}

/** A platform as its maker spells it. */
export const platformName = (platform: DevicePlatform): string =>
  platform === 'Macos' ? 'macOS' : platform === 'Windows' ? 'Windows' : 'Linux';

/** The devices in the order the page shows them: connected ones first, each part in the Host's order of names. */
export const shownOrder = <Item extends Pick<DeviceView, 'Online'>>(devices: readonly Item[]): Item[] => [
  ...devices.filter((device) => device.Online),
  ...devices.filter((device) => !device.Online),
];
