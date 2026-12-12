import type { DeviceDiskKind, DevicePlatform, DeviceView } from '@armillary/protocol';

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

/** A processor or GPU model without trademark signs and the maker's series prefixes. */
export const hardwareName = (model: string): string =>
  model
    .replace(/\((R|TM|C)\)/gi, '')
    .replace(/\bCPU\b/g, '')
    .replace(/@.*$/, '')
    .replace(/^NVIDIA (GeForce )?/, '')
    .replace(/\s+/g, ' ')
    .trim();

/** Items that are the same, each with how many there are, in the order they first appear. */
export function grouped<Item>(items: readonly Item[], key: (item: Item) => string): { item: Item; count: number }[] {
  const groups = new Map<string, { item: Item; count: number }>();
  for (const item of items) {
    const group = groups.get(key(item));
    if (group) group.count += 1;
    else groups.set(key(item), { item, count: 1 });
  }
  return [...groups.values()];
}

/** A name with how many there are in front when more than one. */
export const counted = (name: string, count: number): string => (count > 1 ? `${count} × ${name}` : name);

/** A disk's size in decimal units, as disks are sold: 500 GB, 1.92 TB. */
export function diskSize(bytes: number): string {
  if (bytes >= 1e12) return `${Number((bytes / 1e12).toFixed(2))} TB`;
  return `${Math.round(bytes / 1e9)} GB`;
}

/** A disk's kind as it is written. */
export const diskKindName = (kind: DeviceDiskKind): string =>
  kind === 'Nvme' ? 'NVMe' : kind === 'Ssd' ? 'SSD' : kind === 'Hdd' ? 'HDD' : 'USB';

/** A link speed: 100 Mb/s, 1 Gb/s, 2.5 Gb/s. */
export const linkSpeed = (mbps: number): string =>
  mbps >= 1000 ? `${Number((mbps / 1000).toFixed(1))} Gb/s` : `${mbps} Mb/s`;

/** The devices in the order the page shows them: by their numbers. */
export const shownOrder = <Item extends Pick<DeviceView, 'Number'>>(devices: readonly Item[]): Item[] =>
  [...devices].sort((a, b) => a.Number - b.Number);
