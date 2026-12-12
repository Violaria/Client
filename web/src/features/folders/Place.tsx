import type { Folder } from '@armillary/protocol';
import { Icon } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';

/** Where Sessions work, on two lines: the device and whether it is connected, then the folder's path. */
export function Place({
  folder,
  workspace,
  online,
  t,
}: {
  /** Absent for a workspace of the Host. */
  folder?: Folder | undefined;
  workspace: string;
  online?: boolean;
  t: Translate;
}) {
  return (
    <span className="place">
      <Icon name={folder ? 'device' : 'server'} />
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
