import { useCallback, useEffect, useState } from 'react';
import type { WorktreeView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import { listed } from './client.ts';

/** The worktrees of a workspace, read again when `revision` changes, and their removal. */
export function useWorktrees(api: Api, workspace: string, revision: number, report: (error: unknown) => void) {
  // Null while the Host manages no worktrees.
  const [items, setItems] = useState<WorktreeView[] | null>([]);
  const [busy, setBusy] = useState(false);
  const load = useCallback(async () => {
    try {
      setItems(await listed(api, workspace));
    } catch (error) {
      setItems([]);
      report(error);
    }
  }, [api, workspace, report]);
  useEffect(() => {
    void load();
  }, [load, revision]);
  async function remove(view: WorktreeView, discardChanges: boolean) {
    setBusy(true);
    try {
      const value = await api.request(route('RemoveWorktree', { WorktreeId: view.Id }), {
        DiscardChanges: discardChanges,
      });
      validate('WorktreeRemoval', value);
      await load();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return { items, busy, load, remove };
}
