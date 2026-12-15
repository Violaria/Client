import { useEffect, useRef, useState } from 'react';
import type { AttentionItem, SessionView } from '@armillary/protocol';
import { supports, type Api } from '../api.ts';
import { Worktrees } from '../features/worktrees/Worktrees.tsx';
import { sessionActivity } from '../features/workbench/activity.ts';
import { place } from '../features/folders/folders.ts';
import { Place } from '../features/folders/Place.tsx';
import { Icon, Menu } from './Menu.tsx';
import { SessionRow } from './SessionIndex.tsx';
import { conversationTitle } from './sessionTitle.ts';
import type { useController } from './useController.ts';
import { Vacant, Waiting } from './Placeholder.tsx';

/** The Sessions by the workspace they work in, the way to a new one, and what is seldom needed behind a menu. */
export function SessionList({
  api,
  app,
  choose,
  fold,
  hidden,
  id,
  activity,
}: {
  api: Api;
  app: ReturnType<typeof useController>;
  choose: (id: string, apart?: boolean) => void;
  /** Puts the list away, where it stands beside the conversation. */
  fold?: () => void;
  hidden: boolean;
  id: string;
  activity: AttentionItem[];
}) {
  const { t, selected, workspace } = app;
  const [archived, setArchived] = useState(false);
  const [trees, setTrees] = useState(false);
  // The newest first.
  const sessions = [...(archived ? app.archivedSessions : app.sessions)].sort((left, right) =>
    right.CreatedAt.localeCompare(left.CreatedAt),
  );
  const marks = new Map(sessionActivity(activity).map((item) => [item.Subject.SessionId, item.Kind]));
  const row = (session: SessionView) => (
    <SessionRow
      key={session.Id}
      api={api}
      session={session}
      selected={selected === session.Id}
      mark={marks.get(session.Id)}
      currentTitle={session.Name ?? (app.snapshot?.Session.Id === session.Id ? conversationTitle(app.snapshot) : '')}
      t={t}
      choose={choose}
    />
  );
  const projects = new Map<string, SessionView[]>();
  for (const session of sessions)
    projects.set(session.WorkspaceId, [...(projects.get(session.WorkspaceId) ?? []), session]);
  // Only the project of the open Session is unfolded.
  const current = sessions.find((session) => session.Id === selected)?.WorkspaceId;
  return (
    <aside className="sidebar" hidden={hidden} id={id}>
      <div className="section-head">
        <h2>{archived ? t('archivedSessions') : t('sessions')}</h2>
        <div className="head-actions">
          {api.holds('Sessions:Write') && (
            <button
              type="button"
              className="icon-button"
              aria-label={t('conversationNew')}
              title={t('conversationNew')}
              onClick={() => choose('')}
            >
              <Icon name="write" />
            </button>
          )}
          <Menu
            icon="more"
            label={t('sessionActions')}
            content={
              <>
                {supports(api, 'SessionArchive') && (
                  <button onClick={() => setArchived(!archived)}>
                    {archived ? t('sessions') : t('archivedSessions')}
                  </button>
                )}
                {workspace && api.holds('Sessions:Read') && (
                  <button onClick={() => setTrees(true)}>{t('worktrees')}</button>
                )}
                <button onClick={() => choose('', true)}>{t('workbenchNewTab')}</button>
                <button onClick={() => void app.action(app.refresh)}>{t('refresh')}</button>
              </>
            }
          />
          {fold && (
            <button
              type="button"
              className="icon-button"
              aria-label={t('indexFold')}
              title={t('indexFold')}
              onClick={fold}
            >
              <Icon name="panel" />
            </button>
          )}
        </div>
      </div>
      <div className="session-list">
        {app.knownSessions === null ? (
          <Waiting t={t} />
        ) : sessions.length === 0 ? (
          <Vacant icon="session" label={t('emptySessions')} />
        ) : (
          [...projects].map(([project, within]) => (
            <details key={`${project}:${project === current}`} className="session-project" open={project === current}>
              <summary title={place(within[0]!)}>
                <Place
                  folder={within[0]!.Folder?.Folder}
                  workspace={project}
                  online={within[0]!.Folder?.Online}
                  icon={app.deviceIcons.get(within[0]!.Folder?.Folder.DeviceId ?? '')}
                  t={t}
                />
                <span className="session-count">{within.length}</span>
              </summary>
              {within.map(row)}
            </details>
          ))
        )}
      </div>
      {trees && (
        <WorktreeDialog close={() => setTrees(false)} label={t('worktrees')} dismiss={t('dismiss')}>
          <Worktrees api={api} workspace={workspace} revision={sessions.length} t={t} report={app.report} />
        </WorktreeDialog>
      )}
    </aside>
  );
}

function WorktreeDialog({
  label,
  dismiss,
  close,
  children,
}: {
  label: string;
  dismiss: string;
  close: () => void;
  children: React.ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog ref={dialog} className="branch-dialog access-dialog" aria-label={label} onClose={close}>
      <div className="section-head">
        <h2>{label}</h2>
        <button type="button" onClick={() => dialog.current?.close()}>
          {dismiss}
        </button>
      </div>
      {children}
    </dialog>
  );
}
