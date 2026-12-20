import type { DeviceIcon, Folder } from '@armillary/protocol';
import { deviceIcons } from '../devices/icons.ts';
import { Icon } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';

/** Where Sessions work, on two lines: the device and whether it is connected, then the folder's path; or the device alone. */
export function Place({
  folder,
  workspace,
  online,
  icon,
  device,
  t,
  deviceOnly = false,
}: {
  /** Absent for a workspace of the Host. */
  folder?: Folder | undefined;
  workspace: string;
  online?: boolean;
  /** The icon chosen for the device on the device page. */
  icon?: DeviceIcon | undefined;
  /** The device's name, for a device shown without a folder. */
  device?: string | undefined;
  t: Translate;
  /** Shows the device alone, for a heading over its workspaces. */
  deviceOnly?: boolean;
}) {
  const named = folder?.Device ?? device;
  return (
    <span className="place">
      <Icon name={named ? (icon ? deviceIcons[icon].icon : 'device') : 'server'} />
      <span className="place-text">
        <strong>
          {named ?? t('hostWorkspace')}
          {named && online !== undefined && (
            <i
              className={`state-dot ${online ? 'good' : ''}`}
              role="img"
              aria-label={t(online ? 'deviceOnline' : 'deviceOffline')}
              title={t(online ? 'deviceOnline' : 'deviceOffline')}
            />
          )}
        </strong>
        {!deviceOnly && <code>{folder?.Path ?? workspace}</code>}
      </span>
    </span>
  );
}
