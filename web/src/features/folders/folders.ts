import type { ComputerList, Folder, SessionView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** A folder by its computer and path. */
export const folderName = (folder: Folder) => `${folder.Computer} · ${folder.Path}`;

/** Where a Session works: a folder of a computer, or a workspace of the Host. */
export const place = (session: SessionView) =>
  session.Folder ? folderName(session.Folder.Folder) : session.WorkspaceId;

/** The computers of the signed-in principal. */
export async function computers(api: Api): Promise<ComputerList['Items']> {
  if (!supports(api, 'FolderWorkspaces') || !api.holds('Sessions:Read')) return [];
  const value = await api.request(route('ListComputers'));
  validate('ComputerList', value);
  return (value as ComputerList).Items;
}
