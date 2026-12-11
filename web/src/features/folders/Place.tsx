import type { Folder } from '@armillary/protocol';
import { Icon } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';

/** Where Sessions work, on two lines: the computer and whether it is connected, then the folder's path. */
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
      <Icon name={folder ? 'computer' : 'server'} />
      <span className="place-text">
        <strong>
          {folder?.Computer ?? t('hostWorkspace')}
          {folder && online !== undefined && (
            <i
              className={`state-dot ${online ? 'good' : ''}`}
              role="img"
              aria-label={t(online ? 'computerOnline' : 'computerOffline')}
              title={t(online ? 'computerOnline' : 'computerOffline')}
            />
          )}
        </strong>
        <code>{folder?.Path ?? workspace}</code>
      </span>
    </span>
  );
}
