import { useEffect, useState } from 'react';
import type { Folder, SessionFolder } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { devices, folderName } from './folders.ts';

/** Between two looks whether the device is connected. */
const LOOK = 10_000;

/** Whether the device a Session works on is connected; a Session of the Host's own workspace is always in reach. */
export function useOnline(api: Api, place: SessionFolder | undefined) {
  const deviceId = place?.Folder.DeviceId;
  const [online, setOnline] = useState(place?.Online ?? true);
  useEffect(() => {
    if (!deviceId) return;
    let live = true;
    const look = async () => {
      if (document.hidden) return;
      try {
        const found = (await devices(api)).find((device) => device.Id === deviceId);
        if (live) setOnline(found?.Online ?? false);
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
  }, [api, deviceId]);
  return online;
}

/** The folder a Session works in, and whether its device is connected. */
export function FolderBar({ folder, online, t }: { folder: Folder; online: boolean; t: Translate }) {
  return (
    <p className="folder-bar" data-online={online} title={folderName(folder)}>
      <i aria-hidden="true" />
      <strong>{folder.Device}</strong>
      <code>{folder.Path}</code>
      <span role="status">{online ? t('deviceOnline') : t('deviceOfflineWork')}</span>
    </p>
  );
}
