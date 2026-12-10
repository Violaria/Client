import type { ComputerList, Folder, SessionView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** A folder by its computer and path. */
export const folderName = (folder: Folder) => `${folder.computer} · ${folder.path}`;

/** Where a Session works: a folder of a computer, or a workspace of the Host. */
export const place = (session: SessionView) =>
  session.folder ? folderName(session.folder.folder) : session.workspaceId;

/** The computers of the signed-in principal. */
export async function computers(api: Api): Promise<ComputerList['items']> {
  if (!supports(api, 'folderWorkspaces') || !api.holds('sessions:read')) return [];
  const value = await api.request(route('listComputers'));
  validate('ComputerList', value);
  return (value as ComputerList).items;
}
