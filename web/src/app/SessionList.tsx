import { useEffect, useRef, useState } from 'react';
import type { AttentionItem, Folder, SessionView } from '@armillary/protocol';
import { supports, type Api } from '../api.ts';
import { Worktrees } from '../features/worktrees/Worktrees.tsx';
import { sessionActivity } from '../features/workbench/activity.ts';
import { place } from '../features/folders/folders.ts';
import { Place } from '../features/folders/Place.tsx';
import { Icon, Menu } from './Menu.tsx';
import { SessionRow } from './SessionIndex.tsx';
import { RecipeAvatar, contractOf } from '../features/recipes/RecipeFace.tsx';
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
  // The newest first. A reflection that has ended is read on the memory page.
  const sessions = [...(archived ? app.archivedSessions : app.sessions)]
    .filter((session) => !(session.State === 'Closed' && session.Tags?.includes('Reflection')))
    .sort((left, right) => right.CreatedAt.localeCompare(left.CreatedAt));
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
      face={<RecipeAvatar api={api} name={session.Recipe.Id} contract={contractOf(app.catalog, session.Recipe.Id)} />}
    />
  );
  // The devices, the Host first, and the workspaces of each: those with Sessions first, newest first.
  type Device = { folder?: Folder; name?: string; online?: boolean; projects: Map<string, SessionView[]> };
  const devices = new Map<string, Device>([['', { projects: new Map() }]]);
  for (const known of app.deviceList)
    if (known.Membership === 'Active')
      devices.set(known.Id, { name: known.Name, online: known.Online, projects: new Map() });
  const entry = (key: string, folder?: Folder) => {
    const found: Device = devices.get(key) ?? { folder, projects: new Map() };
    found.folder ??= folder;
    devices.set(key, found);
    return found;
  };
  for (const session of sessions) {
    const found = entry(deviceOf(session), session.Folder?.Folder);
    found.online ??= session.Folder?.Online;
    found.projects.set(session.WorkspaceId, [...(found.projects.get(session.WorkspaceId) ?? []), session]);
  }
  if (!archived) {
    for (const id of app.workspaces) entry('').projects.set(id, entry('').projects.get(id) ?? []);
    for (const folder of app.folders) {
      const found = entry(folder.DeviceId, folder);
      found.projects.set(folder.Id, found.projects.get(folder.Id) ?? []);
    }
  }
  if (devices.get('')?.projects.size === 0) devices.delete('');
  const open = sessions.find((session) => session.Id === selected);
  const [chosen, setChosen] = useState<string>();
  // The list follows the device of the open Session until another device is chosen.
  useEffect(() => setChosen(undefined), [open && deviceOf(open)]);
  const device =
    (chosen !== undefined && devices.has(chosen) ? chosen : undefined) ??
    (open ? deviceOf(open) : undefined) ??
    devices.keys().next().value;
  const shown = device === undefined ? undefined : devices.get(device);
  // Only the project of the open Session is unfolded.
  const current = open?.WorkspaceId;
  const glyph = (key: string, found: Device) => (
    <Place
      folder={found.folder}
      device={found.name}
      workspace={found.projects.keys().next().value ?? ''}
      online={found.online}
      icon={app.deviceIcons.get(key)}
      t={t}
      deviceOnly
    />
  );
  /** A new Session works in the unfolded workspace of the device shown, or in its first. */
  const create = () => {
    const target =
      current !== undefined && shown?.projects.has(current) ? current : shown?.projects.keys().next().value;
    if (target) app.setWorkspace(target);
    choose('');
  };
  return (
    <aside className="sidebar" hidden={hidden} id={id}>
      <div className="section-head">
        {shown ? (
          <Menu
            className="device-switch"
            label={t('deviceSwitch')}
            content={[...devices].map(([key, entry]) => (
              <button key={key} aria-current={key === device} onClick={() => setChosen(key)}>
                {glyph(key, entry)}
              </button>
            ))}
          >
            {glyph(device!, shown)}
            <Icon name="expand" />
          </Menu>
        ) : (
          <h2>{t('sessions')}</h2>
        )}
        {archived && <span className="sidebar-mode">{t('archivedSessions')}</span>}
        <div className="head-actions">
          {api.holds('Sessions:Write') && (
            <button
              type="button"
              className="icon-button"
              aria-label={t('conversationNew')}
              title={t('conversationNew')}
              disabled={shown?.projects.size === 0}
              onClick={create}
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
        ) : !shown ? (
          <Vacant icon="session" label={t('emptySessions')} />
        ) : shown.projects.size === 0 ? (
          <Vacant icon="folder" label={t('deviceNoWorkspaces')} />
        ) : (
          [...(shown?.projects ?? [])].map(([project, within]) => (
            <details
              key={`${project}:${project === current}`}
              className="session-project"
              open={within.length > 0 && (project === current || shown?.projects.size === 1)}
            >
              <summary title={within[0] ? place(within[0]) : project}>
                <Icon name="folder" />
                <code className="project-path">
                  {app.folders.find((folder) => folder.Id === project)?.Path ??
                    within[0]?.Folder?.Folder.Path ??
                    project}
                </code>
                <span className="session-count">{within.length}</span>
                {api.holds('Sessions:Write') && (
                  <button
                    type="button"
                    className="icon-button project-new"
                    aria-label={t('conversationNew')}
                    title={t('conversationNew')}
                    onClick={(event) => {
                      event.preventDefault();
                      app.setWorkspace(project);
                      choose('');
                    }}
                  >
                    <Icon name="write" />
                  </button>
                )}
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

/** The device a Session works on; Sessions of the Host share one key. */
function deviceOf(session: SessionView) {
  return session.Folder?.Folder.DeviceId ?? '';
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
