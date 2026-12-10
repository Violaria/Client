import type { WorktreeView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { worktreeStateText } from '../../l10n.ts';
import { useWorktrees } from './useWorktrees.ts';

interface Props {
  api: Api;
  workspace: string;
  /** Changes when Sessions are created or closed, so holders are read again. */
  revision: number;
  t: Translate;
  report: (error: unknown) => void;
}

function changesText(t: Translate, view: WorktreeView): string {
  return view.changes
    ? t('worktreeChanges', { files: String(view.changes.files), commits: String(view.changes.commits) })
    : t('worktreeChangesUnknown');
}

/** The worktrees of a workspace with their holder and changes, and removal that asks before discarding work. */
export function Worktrees({ api, workspace, revision, t, report }: Props) {
  const { items, busy, load, remove: removeWorktree } = useWorktrees(api, workspace, revision, report);
  async function remove(view: WorktreeView) {
    const clean = view.changes !== undefined && view.changes.files === 0 && view.changes.commits === 0;
    if (!clean) {
      const question = view.changes
        ? t('worktreeRemoveConfirm', {
            name: view.name,
            files: String(view.changes.files),
            commits: String(view.changes.commits),
          })
        : t('worktreeRemoveUnknownConfirm', { name: view.name });
      if (!confirm(question)) return;
    }
    await removeWorktree(view, !clean);
  }
  if (!items) return null;
  return (
    <details className="worktrees">
      <summary>
        {t('worktrees')} · {items.length}
      </summary>
      <div className="section-head">
        <button disabled={busy} onClick={() => void load()}>
          {t('refresh')}
        </button>
      </div>
      {items.length === 0 ? (
        <p className="muted">{t('worktreeNone')}</p>
      ) : (
        <ul>
          {items.map((view) => {
            const ready = view.state === 'ready';
            return (
              <li key={view.id}>
                <strong>{view.name}</strong> <code>{view.branch}</code>
                <span>{worktreeStateText(t, view.state)}</span>
                {ready && (
                  <span>{view.sessionId ? t('worktreeHeldBy', { session: view.sessionId }) : t('worktreeFree')}</span>
                )}
                {ready && <span>{changesText(t, view)}</span>}
                {view.error && <span className="muted">{view.error}</span>}
                {ready && !view.sessionId && (
                  <button disabled={busy} onClick={() => void remove(view)}>
                    {t('worktreeRemoveAction')}
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </details>
  );
}
