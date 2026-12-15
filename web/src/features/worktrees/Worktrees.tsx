import type { WorktreeView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { worktreeStateText } from '../../l10n.ts';
import { useWorktrees } from './useWorktrees.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

interface Props {
  api: Api;
  workspace: string;
  /** Changes when Sessions are created or closed, so holders are read again. */
  revision: number;
  t: Translate;
  report: (error: unknown) => void;
}

function changesText(t: Translate, view: WorktreeView): string {
  return view.Changes
    ? t('worktreeChanges', { Files: String(view.Changes.Files), Commits: String(view.Changes.Commits) })
    : t('worktreeChangesUnknown');
}

/** The worktrees of a workspace with their holder and changes, and removal that asks before discarding work. */
export function Worktrees({ api, workspace, revision, t, report }: Props) {
  const { items, busy, load, remove: removeWorktree } = useWorktrees(api, workspace, revision, report);
  async function remove(view: WorktreeView) {
    const clean = view.Changes !== undefined && view.Changes.Files === 0 && view.Changes.Commits === 0;
    if (!clean) {
      const question = view.Changes
        ? t('worktreeRemoveConfirm', {
            Name: view.Name,
            Files: String(view.Changes.Files),
            Commits: String(view.Changes.Commits),
          })
        : t('worktreeRemoveUnknownConfirm', { Name: view.Name });
      if (!(await confirmAction(question, t('worktreeRemoveAction')))) return;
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
        <Vacant icon="branch" label={t('worktreeNone')} />
      ) : (
        <ul>
          {items.map((view) => {
            const ready = view.State === 'Ready';
            return (
              <li key={view.Id}>
                <strong>{view.Name}</strong> <code>{view.Branch}</code>
                <span>{worktreeStateText(t, view.State)}</span>
                {ready && (
                  <span>{view.SessionId ? t('worktreeHeldBy', { Session: view.SessionId }) : t('worktreeFree')}</span>
                )}
                {ready && <span>{changesText(t, view)}</span>}
                {view.Error && <span className="muted">{view.Error}</span>}
                {ready && !view.SessionId && (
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
