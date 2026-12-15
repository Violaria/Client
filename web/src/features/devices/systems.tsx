import type { DevicePlatform, DeviceSystem } from '@armillary/protocol';
import { platformName } from './names.ts';

/** Simplified marks of operating systems, drawn on the 20 × 20 grid of the console's icons. */
const marks = {
  windows: 'M3 3h6.3v6.3H3z M10.7 3H17v6.3h-6.3z M3 10.7h6.3V17H3z M10.7 10.7H17V17h-6.3z',
  ubuntu: 'M10 4.6a5.4 5.4 0 1 1 0 10.8 5.4 5.4 0 1 1 0-10.8z',
  debian:
    'M11.5 16c-3.7.5-6.5-2.1-6.5-5.6C5 7 7.5 4.5 10.6 4.5c2.7 0 4.6 1.9 4.6 4.3 0 2-1.5 3.4-3.3 3.4-1.4 0-2.5-1-2.5-2.3 0-1 .8-1.8 1.7-1.8',
  rhel: 'M2.8 12.2c2 1.9 5.2 2.7 8.4 2.4 3.1-.3 5.5-1.7 6-3.1.3-.9-.5-1.3-1.8-1.1l-1.1-4.1c-.3-1-1.2-1.5-2.2-1.2l-1.4.5c-.6.2-1.3.2-1.9 0l-.9-.3c-1-.3-1.9.2-2.1 1.2L4.6 9.7c-1.1.4-1.9 1.2-1.8 2.5z',
  centos: 'M10 2.5l7.5 7.5-7.5 7.5L2.5 10z M10 2.5v15 M2.5 10h15',
  fedora: 'M10 2.5a7.5 7.5 0 1 1 0 15H2.5V10A7.5 7.5 0 0 1 10 2.5z M8.3 14V9.2a2 2 0 0 1 2-2h1.5 M6.6 10.6h4.3',
  linuxmint:
    'M3 3.5h3.2v7.2a3 3 0 0 0 3 3h2.6a3 3 0 0 0 3-3V8.2a2.1 2.1 0 0 0-4.2 0v3.3 M10.6 8.2a2.1 2.1 0 0 0-4.2 0v3.3',
  openwrt: 'M3.5 8.2a9 9 0 0 1 13 0 M6 10.8a5.4 5.4 0 0 1 8 0 M8.4 13.3a2 2 0 0 1 3.2 0 M10 16.2v.3',
  raspios: 'M6.5 5.8c1.3-1.1 2.5-1 3.5.6 1-1.6 2.2-1.7 3.5-.6',
  proxmox: 'M3 4l5.4 6L3 16 M17 4l-5.4 6 5.4 6 M6.6 3.5L10 7.3l3.4-3.8 M6.6 16.5l3.4-3.8 3.4 3.8',
  steamos:
    'M10 2.5a7.5 7.5 0 1 1-7.3 9.3l3.6 1.5 M13 6a2.4 2.4 0 1 0 0 4.8 2.4 2.4 0 1 0 0-4.8z M7.6 12a1.6 1.6 0 1 0 0 3.2 1.6 1.6 0 1 0 0-3.2z M9 12.3l2.5-2',
  dgx: 'M2.5 10s3-5 7.5-5 7.5 5 7.5 5-3 5-7.5 5-7.5-5-7.5-5z M10 7.5a2.5 2.5 0 1 1-2.5 2.5',
  macos:
    'M13.6 10.6c0-1.8 1.4-2.6 1.5-2.7-.8-1.2-2.1-1.4-2.6-1.4-1.1-.1-2.1.6-2.6.6-.6 0-1.4-.6-2.3-.6-1.2 0-2.3.7-2.9 1.8-1.2 2.1-.3 5.3.9 7 .6.8 1.3 1.8 2.2 1.7.9 0 1.2-.6 2.3-.6s1.4.6 2.3.6c1 0 1.6-.9 2.2-1.7.7-1 1-2 1-2-.1 0-2-.8-2-3.2z M11.9 5.2c.5-.6.8-1.4.7-2.2-.7 0-1.5.5-2 1.1-.4.5-.8 1.3-.7 2.1.8.1 1.5-.4 2-1z',
  arch: 'M10 2.5L2.5 17.5c2-1.3 3.6-2.1 5-2.5.2-1.6 1.2-2.8 2.5-2.8s2.3 1.2 2.5 2.8c1.4.4 3 1.2 5 2.5z',
  alpine: 'M2.5 15.5l5-8 3 4.5 2-3 5 6.5z',
  linux:
    'M10 2.5c-2 0-3 1.7-3 3.8 0 1.3-.5 2.2-1.3 3.4C4.8 11 4 12.6 4 14.2c0 .9.4 1.5 1 1.8 M10 2.5c2 0 3 1.7 3 3.8 0 1.3.5 2.2 1.3 3.4.9 1.3 1.7 2.9 1.7 4.5 0 .9-.4 1.5-1 1.8 M5 16c1.5 1.2 3 1.5 5 1.5s3.5-.3 5-1.5 M8.6 6.4v.4 M11.4 6.4v.4 M9 8.6l1 .7 1-.7',
} as const;
type Mark = keyof typeof marks;

/** Filled dots of the marks whose shapes are too small to read as outlines: centre and radius. */
const dots: Partial<Record<Mark, [number, number, number][]>> = {
  ubuntu: [
    [16.4, 10, 2],
    [6.8, 4.5, 2],
    [6.8, 15.5, 2],
  ],
  raspios: [
    [7.9, 10.2, 2.3],
    [12.1, 10.2, 2.3],
    [10, 14.2, 2.3],
  ],
};

/** The mark of a system Id, by its own name or a name its family shares. */
const family: Record<string, Mark> = {
  'windows-server': 'windows',
  redhat: 'rhel',
  rocky: 'rhel',
  almalinux: 'rhel',
  ol: 'rhel',
  raspbian: 'raspios',
  pop: 'ubuntu',
  'pop-os': 'ubuntu',
  elementary: 'ubuntu',
  zorin: 'ubuntu',
  kali: 'debian',
  lede: 'openwrt',
  manjaro: 'arch',
  endeavouros: 'arch',
  darwin: 'macos',
};

function markOf(system: DeviceSystem | undefined, platform: DevicePlatform): Mark {
  const id = system?.Id;
  if (id && id in marks) return id as Mark;
  if (id && family[id]) return family[id];
  return platform === 'Windows' ? 'windows' : platform === 'Macos' ? 'macos' : 'linux';
}

/** The mark of the system a device runs; the mark of its platform when the system is not known. */
export function SystemMark({ system, platform }: { system?: DeviceSystem; platform: DevicePlatform }) {
  const mark = markOf(system, platform);
  return (
    <svg className="icon system-mark" data-system={mark} viewBox="0 0 20 20" aria-hidden="true">
      <path d={marks[mark]} />
      {dots[mark]?.map(([cx, cy, r]) => (
        <circle key={`${cx},${cy}`} cx={cx} cy={cy} r={r} fill="currentColor" stroke="none" />
      ))}
    </svg>
  );
}

/** The system a device runs with its version, such as Ubuntu 24.04.4 LTS; its platform when the system is not known. */
export function systemName(system: DeviceSystem | undefined, platform: DevicePlatform): string {
  if (!system) return platformName(platform);
  return system.Version ? `${system.Name} ${system.Version}` : system.Name;
}

/** Everything a device reports about its system, one item per line. */
export function systemDetails(system: DeviceSystem | undefined, platform: DevicePlatform): string {
  if (!system) return platformName(platform);
  return [systemName(system, platform), system.Build, system.Base, system.Kernel].filter(Boolean).join('\n');
}
