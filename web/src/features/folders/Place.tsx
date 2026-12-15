import type { DeviceIcon, Folder } from '@armillary/protocol';
import { deviceIcons } from '../devices/icons.ts';
import { Icon } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';

/** Where Sessions work, on two lines: the device and whether it is connected, then the folder's path. */
export function Place({
  folder,
  workspace,
  online,
  icon,
  t,
}: {
  /** Absent for a workspace of the Host. */
  folder?: Folder | undefined;
  workspace: string;
  online?: boolean;
  /** The icon chosen for the device on the device page. */
  icon?: DeviceIcon | undefined;
  t: Translate;
}) {
  return (
    <span className="place">
      <Icon name={folder ? (icon ? deviceIcons[icon].icon : 'device') : 'server'} />
      <span className="place-text">
        <strong>
          {folder?.Device ?? t('hostWorkspace')}
          {folder && online !== undefined && (
            <i
              className={`state-dot ${online ? 'good' : ''}`}
              role="img"
              aria-label={t(online ? 'deviceOnline' : 'deviceOffline')}
              title={t(online ? 'deviceOnline' : 'deviceOffline')}
            />
          )}
        </strong>
        <code>{folder?.Path ?? workspace}</code>
      </span>
    </span>
  );
}
