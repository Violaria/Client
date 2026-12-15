import { createContext, useContext } from 'react';
import type { DeviceIcon } from '@armillary/protocol';
import { Icon } from '../../app/Menu.tsx';
import { deviceIcons } from './icons.ts';

/** The icon chosen on the device page for each device of the principal. */
export const DeviceIcons = createContext<ReadonlyMap<string, DeviceIcon>>(new Map());

/** The icon of a device as the device page shows it; a device of another principal has the plain one. */
export function DeviceMark({ id }: { id: string }) {
  const icon = useContext(DeviceIcons).get(id);
  return <Icon name={icon ? deviceIcons[icon].icon : 'device'} />;
}
