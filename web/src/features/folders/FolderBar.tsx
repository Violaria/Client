import { useEffect, useState } from 'react';
import type { Folder, SessionFolder } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { computers, folderName } from './folders.ts';

/** Between two looks whether the computer is connected. */
const LOOK = 10_000;

/** Whether the computer a Session works on is connected; a Session of the Host's own workspace is always in reach. */
export function useOnline(api: Api, place: SessionFolder | undefined) {
  const computerId = place?.Folder.ComputerId;
  const [online, setOnline] = useState(place?.Online ?? true);
  useEffect(() => {
    if (!computerId) return;
    let live = true;
    const look = async () => {
      if (document.hidden) return;
      try {
        const found = (await computers(api)).find((computer) => computer.Id === computerId);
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
  }, [api, computerId]);
  return online;
}

/** The folder a Session works in, and whether its computer is connected. */
export function FolderBar({ folder, online, t }: { folder: Folder; online: boolean; t: Translate }) {
  return (
    <p className="folder-bar" data-online={online} title={folderName(folder)}>
      <i aria-hidden="true" />
      <strong>{folder.Computer}</strong>
      <code>{folder.Path}</code>
      <span role="status">{online ? t('computerOnline') : t('computerOfflineWork')}</span>
    </p>
  );
}
