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

/** A size in the largest binary unit it reaches. */
export function size(bytes: number): string {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  let value = bytes,
    unit = 0;
  while (value >= 1024 && unit + 1 < units.length) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}

/** The devices in the order the page shows them: by their numbers. */
export const shownOrder = <Item extends Pick<DeviceView, 'Number'>>(devices: readonly Item[]): Item[] =>
  [...devices].sort((a, b) => a.Number - b.Number);
