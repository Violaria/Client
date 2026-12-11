import type { WorktreeList, WorktreeView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** The worktrees of a workspace, or null from a Host that manages none: its answer `worktree.unavailable`. */
export async function listed(api: Pick<Api, 'request'>, workspace: string): Promise<WorktreeView[] | null> {
  try {
    const value = await api.request(route('ListWorktrees', { WorkspaceId: workspace }));
    validate('WorktreeList', value);
    return (value as WorktreeList).Items;
  } catch (error) {
    if (error instanceof Failure && error.code === 'Worktree.Unavailable') return null;
    throw error;
  }
}
