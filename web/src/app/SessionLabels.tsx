import { useEffect, useRef, useState } from 'react';
import type { SessionView, WorktreeView } from '@armillary/protocol';
import { supports, type Api } from '../api.ts';
import { listed } from '../features/worktrees/client.ts';
import { route } from '../routes.ts';
import { forgetTitle } from './sessionTitle.ts';
import type { useController } from './useController.ts';

/** The name and the tags of a Session and the worktree it works in. */
export function SessionLabels({
  api,
  app,
  session,
  close,
}: {
  api: Api;
  app: ReturnType<typeof useController>;
  session: SessionView;
  close: () => void;
}) {
  const { t } = app;
  const dialog = useRef<HTMLDialogElement>(null);
  const held = session.worktree?.name ?? '';
  const [name, setName] = useState(session.name ?? '');
  const [tags, setTags] = useState(session.tags?.join(' ') ?? '');
  const [worktree, setWorktree] = useState(held);
  const [trees, setTrees] = useState<WorktreeView[]>([]);
  const moves = supports(api, 'sessionMoves') && session.state === 'active';
  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => {
    if (!moves) return;
    // The names are suggestions: any other name makes a worktree.
    listed(api, session.workspaceId)
      .then((items) => setTrees(items ?? []))
      .catch(() => setTrees([]));
  }, [api, moves, session.workspaceId]);
  async function save() {
    await app.action(async () => {
      const sessionId = session.id;
      const words = [...new Set(tags.split(/[\s,，、#]+/u).filter(Boolean))];
      if (name.trim() !== (session.name ?? '') || words.join(' ') !== (session.tags?.join(' ') ?? '')) {
        await api.request(route('labelSession', { sessionId }), {
          ...(name.trim() ? { name: name.trim() } : {}),
          tags: words,
        });
        forgetTitle(api, sessionId);
      }
      if (worktree.trim() !== held)
        await api.request(
          route('moveSession', { sessionId }),
          worktree.trim() ? { worktree: { name: worktree.trim() } } : {},
        );
      dialog.current?.close();
      await app.loadSnapshot(sessionId);
      await app.refresh();
    });
  }
  return (
    <dialog ref={dialog} className="branch-dialog access-dialog" aria-label={t('sessionLabels')} onClose={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <h3>{t('sessionLabels')}</h3>
        <label>
          {t('sessionName')}
          <input value={name} maxLength={200} onChange={(event) => setName(event.target.value)} />
        </label>
        <label>
          {t('sessionTags')}
          <input value={tags} maxLength={512} onChange={(event) => setTags(event.target.value)} />
        </label>
        {moves && (
          <label>
            {t('columnWorktree')}
            <input
              value={worktree}
              list="session-worktrees"
              pattern="[a-z0-9][a-z0-9._\-]{0,47}"
              placeholder={session.workspaceId}
              onChange={(event) => setWorktree(event.target.value)}
            />
            <datalist id="session-worktrees">
              {trees
                .filter((tree) => tree.state === 'ready' && !tree.sessionId)
                .map((tree) => (
                  <option key={tree.id} value={tree.name} />
                ))}
            </datalist>
          </label>
        )}
        <div className="actions">
          <button type="button" onClick={() => dialog.current?.close()}>
            {t('dismiss')}
          </button>
          <button className="primary" disabled={app.busy}>
            {t('save')}
          </button>
        </div>
      </form>
    </dialog>
  );
}
