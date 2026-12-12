import type { DeviceList, Folder, SessionView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** A folder by its device and path. */
export const folderName = (folder: Folder) => `${folder.Device} · ${folder.Path}`;

/** Where a Session works: a folder of a device, or a workspace of the Host. */
export const place = (session: SessionView) =>
  session.Folder ? folderName(session.Folder.Folder) : session.WorkspaceId;

/** The devices of the signed-in principal. */
export async function devices(api: Api): Promise<DeviceList['Items']> {
  if (!supports(api, 'FolderWorkspaces') || !api.holds('Sessions:Read')) return [];
  const value = await api.request(route('ListDevices'));
  validate('DeviceList', value);
  return (value as DeviceList).Items;
}
