import type { DeviceIcon } from '@armillary/protocol';
import type { IconName } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';

/** The icon and the name of each kind of device. */
export const deviceIcons: Record<DeviceIcon, { icon: IconName; label: Parameters<Translate>[0] }> = {
  Desktop: { icon: 'desktop', label: 'deviceIconDesktop' },
  Workstation: { icon: 'tower', label: 'deviceIconWorkstation' },
  Laptop: { icon: 'laptop', label: 'deviceIconLaptop' },
  Tablet: { icon: 'tablet', label: 'deviceIconTablet' },
  Server: { icon: 'server', label: 'deviceIconServer' },
  Cluster: { icon: 'cluster', label: 'deviceIconCluster' },
  Cloud: { icon: 'cloud', label: 'deviceIconCloud' },
  MiniPc: { icon: 'minipc', label: 'deviceIconMiniPc' },
  Htpc: { icon: 'htpc', label: 'deviceIconHtpc' },
  SingleBoard: { icon: 'board', label: 'deviceIconSingleBoard' },
  Nas: { icon: 'nas', label: 'deviceIconNas' },
  Router: { icon: 'router', label: 'deviceIconRouter' },
  Switch: { icon: 'switch', label: 'deviceIconSwitch' },
  Bastion: { icon: 'bastion', label: 'deviceIconBastion' },
  VirtualMachine: { icon: 'virtual', label: 'deviceIconVirtualMachine' },
  Container: { icon: 'container', label: 'deviceIconContainer' },
};
