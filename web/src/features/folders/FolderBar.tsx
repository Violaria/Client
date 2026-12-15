import { useEffect, useState } from 'react';
import type { Folder, SessionFolder } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { devices, sessionOnline } from './folders.ts';

/** Between two looks whether the device is connected. */
const LOOK = 10_000;

/**
 * Whether the device a Session works on is connected; a Session of the Host's own workspace is always in reach.
 * A device of another principal, such as a managed sandbox guest, is read from the Session list.
 */
export function useOnline(api: Api, place: SessionFolder | undefined, session: string) {
  const deviceId = place?.Folder.DeviceId;
  const [online, setOnline] = useState(place?.Online ?? true);
  useEffect(() => {
    if (!deviceId) return;
    let live = true;
    const look = async () => {
      if (document.hidden) return;
      try {
        const found = (await devices(api)).find((device) => device.Id === deviceId);
        if (found) {
          if (live) setOnline(found.Online);
          return;
        }
        const online = await sessionOnline(api, session);
        if (live && online !== undefined) setOnline(online);
      } catch {
        // The next look answers.
      }
    };
    void look();
    const timer = setInterval(() => void look(), LOOK);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [api, deviceId, session]);
  return online;
}

/** The folder a Session works in, and whether its device is connected. */
export function FolderBar({ folder, online, t }: { folder: Folder; online: boolean; t: Translate }) {
  return (
    <p className="folder-bar" data-online={online} title={`${folder.Device} · ${folder.Path}`}>
      <i aria-hidden="true" />
      <strong>{folder.Device}</strong>
      <code>{folder.Path}</code>
      {folder.Mode === 'ReadOnly' && <em className="mount-mode">{t('folderModeReadOnly')}</em>}
      <span role="status">{online ? t('deviceOnline') : t('deviceOfflineWork')}</span>
    </p>
  );
}
