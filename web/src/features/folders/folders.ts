import type { DeviceList, Folder, SessionView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** What a folder is called: the name its owner gave it, or the last part of its path. */
export const folderLabel = (folder: Folder) =>
  folder.Name ?? folder.Path.split(/[\\/]/).filter(Boolean).pop() ?? folder.Path;
/** A folder by its device and name. */
export const folderName = (folder: Folder) => `${folder.Device} · ${folderLabel(folder)}`;

/** Names folder `folder`, or clears its name with an empty one. */
export async function nameFolder(api: Api, folder: Folder, name: string): Promise<Folder> {
  const body = name.trim() ? { Name: name.trim() } : {};
  const value = await api.request(route('NameFolder', { DeviceId: folder.DeviceId, FolderId: folder.Id }), body);
  validate('Folder', value);
  return value as Folder;
}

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

/** A managed guest is visible through its Session even when another principal owns its device. */
export async function sessionOnline(api: Api, session: string): Promise<boolean | undefined> {
  const listed = await api.request(route('ListSessions'));
  if (!Array.isArray(listed)) return undefined;
  const view = (listed as SessionView[]).find((item) => item.Id === session);
  if (view) validate('SessionView', view);
  return view?.Folder?.Online ?? false;
}
