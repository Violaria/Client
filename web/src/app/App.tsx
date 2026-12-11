import { SessionSettings } from '../features/conversation/SessionSettings.tsx';
import { approvalModeName, setApprovalMode } from '../features/conversation/approvalMode.ts';
import { FolderBar, useOnline } from '../features/folders/FolderBar.tsx';
import { place } from '../features/folders/folders.ts';
import { Icon, Menu } from './Menu.tsx';
import { NewSession, sends } from './NewSession.tsx';
import { SessionList } from './SessionList.tsx';
import { PolarChart } from './PolarChart.tsx';
import { Navigation } from './Navigation.tsx';
import { PermissionRules } from '../features/permissions/PermissionRules.tsx';
import { Knowledge } from '../features/knowledge/Knowledge.tsx';
import { RunResolutionView } from '../features/permissions/RunResolution.tsx';
import { grants } from '../features/permissions/client.ts';
import { Hooks } from '../features/hooks/Hooks.tsx';
import { Mcp } from '../features/mcp/Mcp.tsx';
import { Stage } from '../features/stage/Stage.tsx';
import { Gateway, InstanceStatus } from '../features/gateway/Gateway.tsx';
import { InstanceSettings } from '../features/gateway/InstanceSettings.tsx';
import { Memory } from '../features/sourceMemory/Memory.tsx';
import { SourceContext } from '../features/sourceMemory/SourceContext.tsx';
import { MemoryView } from '../features/conversation/Memory.tsx';
import { TaskMemoView } from '../features/conversation/TaskMemo.tsx';
import { CompactionView, CompactionControls, AutomaticCompactionView } from '../features/conversation/Compaction.tsx';
import { ContextMeasurementView } from '../features/conversation/Context.tsx';
import { SlashMenu, useSlashMenu } from '../features/conversation/Skills.tsx';
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Toaster, toast } from './Toast.tsx';
import { Hosts } from '../features/hosts/Hosts.tsx';
import { History } from '../features/history/History.tsx';
import { Editors } from '../features/configuration/editor.ts';
import { Composition } from '../features/capabilities/Composition.tsx';
import { ConfigurationSnapshot } from '../features/conversation/ConfigurationSnapshot.tsx';
import { Agents } from '../features/agents/Agents.tsx';
import { Crons } from '../features/crons/Crons.tsx';
import { Inputs } from '../features/conversation/Inputs.tsx';
import { Candidates } from '../features/conversation/Candidates.tsx';
import { Jobs } from '../features/jobs/Jobs.tsx';
import { Api, supports } from '../api.ts';
import { useController } from './useController.ts';
import { stateText, errorText, languages } from '../l10n.ts';
import type { Language } from '../l10n.ts';
import { useReadingPosition, type ReadingPositions } from '../features/conversation/useReadingPosition.ts';
import { RunDetail } from '../features/conversation/RunDetail.tsx';
import { DecisionBank, MessageList, MessageView, Reasoning } from '../features/conversation/Views.tsx';
import { Markdown } from '../features/conversation/Markdown.tsx';
import { Changes, ChangesBar } from '../features/conversation/Changes.tsx';
import { changedFiles } from '../features/conversation/changes.ts';
import { AttachedFiles, FilePicker, useAttaching } from '../features/conversation/Attaching.tsx';
import { Configuration } from '../features/configuration/Configuration.tsx';
import { Triggers } from '../features/triggers/Triggers.tsx';
import { Models } from '../features/models/Models.tsx';
import { SessionMedia } from '../features/capabilities/SessionMedia.tsx';
import { Access } from '../features/access/Access.tsx';
import { WorkbenchView } from '../features/workbench/Workbench.tsx';
import { useNarrowDesk } from './SessionIndex.tsx';
import { SessionLabels } from './SessionLabels.tsx';
import { conversationTitle } from './sessionTitle.ts';
import type { ApprovalMode, AttentionItem, Message, RunView } from '@armillary/protocol';
import { Select } from './Select.tsx';
type Controller = ReturnType<typeof useController>;
/** What every part of the page reads: the Host connection and the application controller. */
interface Part {
  api: Api;
  app: Controller;
}
/** A part that shows the selected Session, once its snapshot is loaded. */
interface Session extends Part {
  snapshot: NonNullable<Controller['snapshot']>;
  selected: string;
}

/** The login form: an account and password, or a key for hosts without accounts. */
function Login({ app }: Part) {
  const { t, key, setKey, busy, login, passwordLogin } = app;
  const [withKey, setWithKey] = useState(false);
  const [account, setAccount] = useState('');
  const [password, setPassword] = useState('');
  const [remember, setRemember] = useState(true);
  return (
    <main className="login">
      <div className="login-chart">
        <PolarChart />
      </div>
      <div className="login-fields">
        <h1>{t('signIn')}</h1>
        {withKey ? (
          <form onSubmit={login}>
            <label>
              {t('accessKey')}
              <input
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={key}
                onChange={(event) => setKey(event.target.value)}
                required
              />
            </label>
            <button className="primary" disabled={busy}>
              {busy ? t('loading') : t('signIn')}
            </button>
          </form>
        ) : (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              void passwordLogin(account, password, remember).then(() => setPassword(''));
            }}
          >
            <label>
              {t('account')}
              <input
                name="username"
                autoComplete="username"
                spellCheck={false}
                autoCapitalize="none"
                value={account}
                onChange={(event) => setAccount(event.target.value)}
                maxLength={64}
                required
              />
            </label>
            <label>
              {t('password')}
              <input
                name="password"
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                maxLength={1024}
                required
              />
            </label>
            <label className="login-remember">
              <input type="checkbox" checked={remember} onChange={(event) => setRemember(event.target.checked)} />
              {t('rememberBrowser')}
            </label>
            <button className="primary" disabled={busy}>
              {busy ? t('loading') : t('signIn')}
            </button>
          </form>
        )}
        <button type="button" className="login-switch" onClick={() => setWithKey(!withKey)}>
          {t(withKey ? 'usePasswordLogin' : 'useKeyLogin')}
        </button>
      </div>
    </main>
  );
}

/** The selected Session and what can be done with it. */
function SessionHeader({ api, app, snapshot, inspect }: Session & { inspect: () => void }) {
  const { t } = app;
  const { Session: session } = snapshot;
  const name = session.Name || conversationTitle(snapshot) || session.Worktree?.Name || session.Recipe.Id;
  const [labels, setLabels] = useState(false);
  const mode = session.ApprovalMode?.Mode ?? 'Ask';
  const setsApproval = supports(api, 'ApprovalModes') && api.holds('Approvals:Auto');
  const plans = supports(api, 'ApprovalModes') && api.holds('Approvals:Write');
  const setMode = (mode: ApprovalMode) =>
    void app.action(async () => {
      await setApprovalMode(api, session.Id, mode);
    });
  return (
    <div className="session-header">
      <h1>{name}</h1>
      {session.Anonymous && <span className="anonymous-mark">{t('anonymousSession')}</span>}
      {session.State !== 'Active' && <small>{stateText(t, session.State)}</small>}
      {mode !== 'Ask' &&
        (setsApproval ? (
          <button
            className="approval-mode on"
            title={t(
              (
                { Plan: 'approvalModePlanOff', Auto: 'approvalModeAutoOff', ApproveAll: 'approvalModeTurnOff' } as const
              )[mode],
            )}
            disabled={app.busy}
            onClick={() => setMode('Ask')}
          >
            {t(approvalModeName[mode])}
          </button>
        ) : (
          <span className="approval-mode on">{t(approvalModeName[mode])}</span>
        ))}
      <Menu
        icon="more"
        label={t('sessionActions')}
        content={
          <>
            <button className="open-inspector" onClick={inspect} aria-haspopup="dialog">
              {t('sessionDetails')}
            </button>
            {supports(api, 'SessionLabels') && api.holds('Sessions:Write') && (
              <button onClick={() => setLabels(true)}>{t('sessionLabels')}</button>
            )}
            {setsApproval && mode !== 'Auto' && (
              <button title={t('approvalModeAutoOn')} disabled={app.busy} onClick={() => setMode('Auto')}>
                {t('approvalModeAuto')}
              </button>
            )}
            {setsApproval && mode !== 'ApproveAll' && (
              <button title={t('approvalModeTurnOn')} disabled={app.busy} onClick={() => setMode('ApproveAll')}>
                {t('approvalModeApproveAll')}
              </button>
            )}
            {plans && mode !== 'Plan' && (
              <button title={t('approvalModePlanOn')} disabled={app.busy} onClick={() => setMode('Plan')}>
                {t('approvalModePlan')}
              </button>
            )}
            {supports(api, 'SessionArchive') && api.holds('Sessions:Write') && (
              <>
                {!session.Anonymous && (
                  <button
                    disabled={app.busy}
                    onClick={() =>
                      void app.fileSession(session.Archived ? 'RestoreSession' : 'ArchiveSession', session)
                    }
                  >
                    {session.Archived ? t('restoreSession') : t('archiveSession')}
                  </button>
                )}
                <button
                  className="danger"
                  disabled={app.busy}
                  onClick={() => {
                    if (
                      confirm(
                        t(session.State === 'Closed' ? 'confirmDeleteSession' : 'confirmCloseDeleteSession', {
                          Name: name,
                        }),
                      )
                    )
                      void app.fileSession('DeleteSession', session);
                  }}
                >
                  {t('deleteSession')}
                </button>
              </>
            )}
          </>
        }
      />
      {labels && <SessionLabels api={api} app={app} session={session} close={() => setLabels(false)} />}
    </div>
  );
}

type Inspection = 'changes' | 'history' | 'configuration' | 'work' | 'settings';
type EventDetail = { run: RunView } | { message: Message };
const inspectionLabels = {
  changes: 'changesTitle',
  history: 'sessionHistory',
  configuration: 'configuration',
  work: 'groupSessionWork',
  settings: 'sessionSettings',
} as const;

function SessionConfiguration({ api, app, snapshot, selected }: Session) {
  const { t, report, busy, active, pending, inputPending, compact } = app;
  return (
    <>
      <code>{snapshot.Session.Id}</code>
      {snapshot.ConfigSnapshot.Lineage && (
        <p>
          {t('historyParent')} ·{' '}
          <button onClick={() => app.setSelected(snapshot.ConfigSnapshot.Lineage!.ParentSessionId)}>
            {snapshot.ConfigSnapshot.Lineage.ParentSessionId}
          </button>
        </p>
      )}
      {snapshot.Session.Worktree && (
        <p>
          {t('sessionWorktree', {
            Name: snapshot.Session.Worktree.Name,
            Branch: snapshot.Session.Worktree.Branch,
          })}
        </p>
      )}
      <ConfigurationSnapshot
        key={selected}
        api={api}
        config={snapshot.ConfigSnapshot}
        session={snapshot.Session}
        runs={snapshot.Runs}
        t={t}
        report={report}
      />
      <Composition key={`cap-${selected}`} api={api} session={selected} t={t} report={report} />
      {snapshot.SourceMemoryContext && (
        <SourceContext
          key={snapshot.SourceMemoryContext.RunId}
          context={snapshot.SourceMemoryContext}
          workspace={snapshot.Session.WorkspaceId}
          api={api}
          t={t}
          report={report}
        />
      )}
      {snapshot.MemoryContext && <MemoryView value={snapshot.MemoryContext} t={t} />}
      {snapshot.ContextMeasurement && (
        <ContextMeasurementView
          value={snapshot.ContextMeasurement}
          composition={snapshot.ContextInputComposition}
          t={t}
        />
      )}
      {snapshot.AutomaticCompaction && <AutomaticCompactionView value={snapshot.AutomaticCompaction} t={t} />}
      {snapshot.Compaction && <CompactionView value={snapshot.Compaction} t={t} />}
      {supports(api, 'ContextCompaction') && (
        <CompactionControls
          snapshot={snapshot}
          disabled={busy || !!active || !!pending || !!inputPending || snapshot.Session.State !== 'Active'}
          t={t}
          submit={compact}
        />
      )}
    </>
  );
}

function SessionWork({ api, app, snapshot, selected }: Session) {
  const { t, report, jobRevision, busy, lifecycle } = app;
  return (
    <>
      {snapshot.TaskMemo && <TaskMemoView value={snapshot.TaskMemo} t={t} />}
      <SessionMedia key={`media-${selected}`} api={api} session={selected} t={t} report={report} />
      <Jobs
        standalone
        key={selected}
        api={api}
        session={selected}
        revision={jobRevision}
        tools={snapshot.ConfigSnapshot.ToolDefinitions}
        t={t}
        report={report}
      />
      {supports(api, 'SessionAgents') && (
        <Agents
          key={`agent-${selected}`}
          api={api}
          session={selected}
          revision={snapshot.Cursor}
          snapshot={snapshot.ConfigSnapshot}
          t={t}
          report={report}
          closed={['Closed', 'Closing'].includes(snapshot.Session.State)}
        />
      )}
      {supports(api, 'SessionCronTools') && (
        <Crons
          key={`cron-${selected}`}
          api={api}
          session={selected}
          revision={snapshot.Cursor}
          t={t}
          report={report}
          closed={snapshot.Session.State === 'Closed'}
        />
      )}
      <div className="actions">
        <button
          onClick={() => void lifecycle(snapshot.Session.State === 'Paused' ? 'resume' : 'pause')}
          disabled={busy || snapshot.Session.State === 'Closed'}
        >
          {snapshot.Session.State === 'Paused' ? t('resume') : t('pause')}
        </button>
        <button disabled={busy || snapshot.Session.State === 'Closed'} onClick={() => void lifecycle('close')}>
          {t('close')}
        </button>
      </div>
    </>
  );
}

function SessionContent(props: Session & { positions: ReadingPositions }) {
  const { api, app, snapshot, selected } = props;
  const { t, report, refresh } = app;
  const online = useOnline(api, snapshot.Session.Folder);
  const scroller = useReadingPosition(selected, props.positions);
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useId();
  const [area, setArea] = useState<Inspection>('work');
  const [visited, setVisited] = useState<Partial<Record<Inspection, boolean>>>({});
  const phone = useNarrowDesk();
  const [compactPane, setCompactPane] = useState(false);
  useLayoutEffect(() => {
    const container = dialog.current?.parentElement;
    if (!container) return;
    const observer = new ResizeObserver((entries) => setCompactPane(entries[0]!.contentRect.width < 640));
    observer.observe(container);
    return () => observer.disconnect();
  }, []);
  const narrow = phone || compactPane;
  const [eventDetail, setEventDetail] = useState<EventDetail>();
  const [opened, setOpened] = useState(false);
  const origin = useRef<HTMLElement | null>(null);
  const files = useMemo(() => changedFiles(snapshot.Messages), [snapshot.Messages]);
  const shownRun =
    eventDetail && 'run' in eventDetail
      ? (snapshot.Runs.find((run) => run.Id === eventDetail.run.Id) ?? eventDetail.run)
      : undefined;
  function openPanel() {
    if (document.activeElement instanceof HTMLElement) origin.current = document.activeElement;
    setOpened(true);
  }
  function inspect(next: Inspection) {
    setEventDetail(undefined);
    setArea(next);
    setVisited((previous) => ({ ...previous, [next]: true }));
    if (!opened) openPanel();
  }
  function inspectEvent(value: EventDetail) {
    setEventDetail(value);
    openPanel();
  }
  function dismiss() {
    setOpened(false);
    dialog.current?.close();
    if (origin.current?.isConnected) origin.current.focus({ preventScroll: true });
  }
  useLayoutEffect(() => {
    const panel = dialog.current;
    if (!opened || !panel) return;
    if (narrow) panel.showModal();
    else panel.show();
    panel.querySelector('button')?.focus({ preventScroll: true });
    return () => panel.close();
  }, [opened, narrow]);
  return (
    <>
      <SessionHeader
        {...props}
        inspect={() => {
          const last = snapshot.Runs.at(-1);
          if (last) inspectEvent({ run: last });
          else inspect('configuration');
        }}
      />
      <div ref={scroller} className="conversation-scroll">
        <Transcript {...props} inspectEvent={inspectEvent} />
        {supports(api, 'ModelCandidateSelection') && (
          <Candidates
            key={`candidates-${selected}`}
            api={api}
            session={selected}
            revision={snapshot.Cursor}
            runs={snapshot.Runs}
            active={snapshot.Session.State === 'Active'}
            t={t}
            report={report}
            changed={refresh}
          />
        )}
        <ConversationActions {...props} />
      </div>
      <div className="conversation-dock">
        <Decisions {...props} />
        {snapshot.Session.Folder && <FolderBar folder={snapshot.Session.Folder.Folder} online={online} t={t} />}
        <ChangesBar files={files} t={t} open={() => inspect('changes')} />
        <Composer {...props} online={online} />
      </div>
      <dialog
        ref={dialog}
        className="session-inspector"
        aria-labelledby={title}
        onCancel={(event) => {
          event.preventDefault();
          dismiss();
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            event.preventDefault();
            dismiss();
          }
        }}
      >
        <div className="inspector-head">
          <div>
            <small>
              {place(snapshot.Session)} · {selected.slice(0, 8)}
            </small>
            <h2 id={title}>
              {eventDetail
                ? 'run' in eventDetail
                  ? t('snapshotRun', { Id: eventDetail.run.Id.slice(0, 8) })
                  : t('roleTool')
                : t(inspectionLabels[area])}
            </h2>
          </div>
          <button type="button" onClick={dismiss} aria-label={t('workbenchClosePane')} title={t('workbenchClosePane')}>
            ×
          </button>
        </div>
        <div className="inspect-tabs" role="group" aria-label={t('snapshotScope')}>
          {(['changes', 'history', 'configuration', 'work', 'settings'] as const)
            .filter((item) => item !== 'changes' || files.length > 0)
            .filter((item) => item !== 'history' || supports(api, 'SessionHistory'))
            .filter((item) => item !== 'settings' || supports(api, 'CompactionSettings'))
            .map((item) => (
              <button
                key={item}
                aria-pressed={!eventDetail && area === item}
                data-inspect={item}
                onClick={() => inspect(item)}
              >
                {t(inspectionLabels[item])}
              </button>
            ))}
        </div>
        {eventDetail && (
          <div className="inspector-body event-detail">
            {'run' in eventDetail ? (
              <RunDetail
                key={eventDetail.run.Id}
                api={api}
                run={shownRun ?? eventDetail.run}
                runs={snapshot.Runs}
                select={(run) => setEventDetail({ run })}
                t={t}
                report={report}
              />
            ) : (
              <MessageView
                expanded
                message={eventDetail.message}
                tools={snapshot.ConfigSnapshot.ToolDefinitions}
                api={api}
                t={t}
                session={selected}
                report={report}
              />
            )}
          </div>
        )}
        <div className="inspector-body" hidden={!!eventDetail || area !== 'changes'}>
          <Changes files={files} t={t} />
        </div>
        <div className="inspector-body" hidden={!!eventDetail || area !== 'history'}>
          {visited.history && (
            <>
              {supports(api, 'SessionHistory') && (
                <History
                  key={selected}
                  api={api}
                  session={selected}
                  t={t}
                  report={report}
                  open={(session) => {
                    dismiss();
                    app.setSelected(session);
                    void app.refresh().catch(report);
                  }}
                />
              )}
            </>
          )}
        </div>
        <div className="inspector-body" hidden={!!eventDetail || area !== 'configuration'}>
          {visited.configuration && <SessionConfiguration {...props} />}
        </div>
        <div className="inspector-body" hidden={!!eventDetail || area !== 'work'}>
          {visited.work && <SessionWork {...props} />}
        </div>
        <div className="inspector-body" hidden={!!eventDetail || area !== 'settings'}>
          {visited.settings && (
            <SessionSettings
              api={api}
              session={snapshot.Session.Id}
              settings={snapshot.Settings}
              model={snapshot.ContextMeasurement?.Binding.Id ?? snapshot.ConfigSnapshot.Binding.Id}
              reading={snapshot.ContextMeasurement?.Compaction}
              t={t}
              report={report}
            />
          )}
        </div>
      </dialog>
    </>
  );
}
/** Committed messages, the text still streaming and the state of the last Run. */
function Transcript({
  api,
  app,
  snapshot,
  selected,
  inspectEvent,
}: Session & { inspectEvent: (value: EventDetail) => void }) {
  const { t, partial, report } = app;
  const speaker = snapshot.Session.Recipe.Id;
  // Streamed text goes on with the turn when its last message is not the person's.
  const going = (snapshot.Messages.at(-1)?.Role ?? 'User') !== 'User';
  const last = snapshot.Runs.at(-1);
  return (
    <div className="messages" aria-live="polite">
      {snapshot.Messages.length === 0 && <p className="muted">{t('emptyMessages')}</p>}
      <MessageList
        messages={snapshot.Messages}
        approvals={snapshot.Approvals}
        speaker={speaker}
        inspect={(message, blocks) => inspectEvent({ message: { ...message, Blocks: blocks } })}
        tools={snapshot.ConfigSnapshot.ToolDefinitions}
        t={t}
        api={api}
        session={selected}
        report={report}
      >
        {Object.entries(partial).map(([id, value]) => (
          <article className={`message assistant streaming${going ? ' continued' : ''}`} key={id}>
            {!going && <h3>{speaker}</h3>}
            {value.reasoning && <Reasoning text={value.reasoning} t={t} />}
            <Markdown text={value.text} />
          </article>
        ))}
      </MessageList>
      {last && last.State !== 'Completed' && (
        <button className="run-event" data-state={last.State} onClick={() => inspectEvent({ run: last })}>
          <span className="tool-mark" aria-hidden="true" />
          <span className="event-label">{t('runLabel', { Run: last.Id.slice(0, 8) })}</span>
          <span className="tool-state">{stateText(t, last.State)}</span>
        </button>
      )}
    </div>
  );
}

/** What the Session waits for a person to decide, beside the composer. */
function Decisions({ api, app, snapshot }: Session) {
  const { t, report, decide } = app;
  const last = snapshot.Runs.at(-1);
  const tools = snapshot.ConfigSnapshot.ToolDefinitions;
  return (
    <DecisionBank
      single
      approvals={snapshot.Approvals}
      tools={tools}
      t={t}
      decide={decide}
      remember={grants(api)}
      resolution={
        last?.State === 'ReconcileRequired' && supports(api, 'RunResolution') ? (
          <RunResolutionView api={api} run={last} tools={tools} t={t} report={report} />
        ) : undefined
      }
    />
  );
}

/** The input queue, an uncertain submission, and the message composer. */
function ConversationActions({ api, app, snapshot }: Session) {
  const {
    inputWithdrawals,
    inputQueue,
    inputPending,
    queueInput,
    withdrawInput,
    t,
    busy,
    pending,
    retrySubmission,
    recovering,
  } = app;
  useEffect(() => {
    if (recovering) toast(t('resynchronized'), 'info');
  }, [recovering]);
  return (
    <>
      {supports(api, 'SessionInputQueue') &&
      (inputQueue?.Pending.length ||
        inputQueue?.Recent.length ||
        inputQueue?.BlockedReason ||
        inputPending ||
        inputWithdrawals.length) ? (
        <Inputs
          withdrawals={inputWithdrawals}
          list={inputQueue}
          pending={inputPending}
          busy={busy}
          t={t}
          retry={() => void queueInput(true)}
          withdraw={(id) => void withdrawInput(id)}
        />
      ) : null}
      {pending && (
        <aside className="pending-submission approval" role="status">
          <p>{t('submissionUncertain')}</p>
          <details>
            <summary>{t('pendingSubmission')}</summary>
            <pre>{pending.request.Input}</pre>
          </details>
          <button disabled={busy} onClick={() => void retrySubmission()}>
            {t('retrySubmission')}
          </button>
        </aside>
      )}
      {snapshot.Runs.at(-1)?.State === 'Interrupted' && snapshot.Runs.at(-1)?.Workflow && (
        <p>{t('workflowRetryFixed')}</p>
      )}
    </>
  );
}
function Composer({ api, app, snapshot, online }: Session & { online: boolean }) {
  const {
    inputPending,
    inputPriority,
    setInputPriority,
    queueInput,
    t,
    draft,
    busy,
    send,
    active,
    editDraft,
    pending,
    attachments,
    attach,
    detach,
  } = app;
  const attachable = snapshot.Session.State !== 'Closed';
  const attaching = useAttaching(attachable, (files) => void attach(files));
  const sendable =
    !busy &&
    !pending &&
    !inputPending &&
    (!active || supports(api, 'SessionInputQueue')) &&
    snapshot.Session.State === 'Active' &&
    !!draft.trim();
  const sendLabel = active ? t('inputAdd') : snapshot.Runs.at(-1)?.State === 'Interrupted' ? t('retry') : t('send');
  const slash = useSlashMenu(supports(api, 'ExplicitSkillInput') ? snapshot : null, draft, editDraft);
  return (
    <>
      <form className={attaching.dragging ? 'composer dragging' : 'composer'} onSubmit={send} {...attaching.dropping}>
        <SlashMenu menu={slash} />
        <AttachedFiles files={attachments} remove={detach} t={t} />
        <label className="sr-only" htmlFor="message">
          {t('message')}
        </label>
        <textarea
          id="message"
          value={draft}
          onChange={(event) => editDraft(event.target.value)}
          onKeyDown={(event) => {
            slash.keyDown(event);
            if (!sends(event)) return;
            event.preventDefault();
            if (sendable) event.currentTarget.form?.requestSubmit();
          }}
          onPaste={attaching.onPaste}
          aria-controls={slash.open ? slash.id : undefined}
          aria-expanded={slash.open}
          disabled={snapshot.Session.State === 'Closed'}
          placeholder={t('message')}
          rows={2}
        />
        <div className="composer-row">
          <FilePicker picker={attaching.picker} picked={attaching.picked} />
          <Menu
            icon="plus"
            label={t('composerAdd')}
            disabled={!attachable}
            content={
              <>
                <button type="button" className="attach" disabled={busy} onClick={attaching.pick}>
                  {t('attachFile')}
                </button>
                {supports(api, 'SessionInputQueue') && !active && (
                  <button
                    type="button"
                    disabled={
                      busy ||
                      !!inputPending ||
                      !['Active', 'Paused', 'Pausing'].includes(snapshot.Session.State) ||
                      !draft.trim()
                    }
                    onClick={() => void queueInput()}
                  >
                    {t('inputAdd')}
                  </button>
                )}
              </>
            }
          />
          {supports(api, 'SessionInputQueue') && !online && !!draft.trim() && (
            <button
              type="button"
              className="quiet"
              disabled={busy || !!inputPending}
              onClick={() => void queueInput(false, true)}
            >
              {t('inputWhenOnline')}
            </button>
          )}
          {supports(api, 'SessionInputQueue') && active && !!draft.trim() && (
            <Select
              aria-label={t('inputPriority')}
              className="quiet"
              value={inputPriority}
              onChange={(event) => setInputPriority(event.target.value as typeof inputPriority)}
            >
              <option value="next">{t('inputNext')}</option>
              <option value="later">{t('inputLater')}</option>
              <option value="now">{t('inputNow')}</option>
            </Select>
          )}
          {active && !draft.trim() ? (
            <button
              type="button"
              className="icon-button stop"
              aria-label={t('cancel')}
              title={t('cancel')}
              onClick={() => void app.cancel(active.Id)}
            >
              <Icon name="stop" />
            </button>
          ) : (
            <button className="icon-button primary" disabled={!sendable} aria-label={sendLabel} title={sendLabel}>
              <Icon name="send" />
            </button>
          )}
        </div>
      </form>
    </>
  );
}

/** The selected Session and its loading state. */
function Conversation({ api, app, positions }: Part & { positions: ReadingPositions }) {
  const { t, selected, snapshot } = app;
  return (
    <main className="conversation">
      {!snapshot || snapshot.Session.Id !== selected ? (
        <p>{t('loading')}</p>
      ) : (
        <SessionContent
          positions={positions}
          key={selected}
          api={api}
          app={app}
          snapshot={snapshot}
          selected={selected}
        />
      )}
    </main>
  );
}

/** Whether the Session list is put away. */
const FOLDED = 'armillary.sessionListFolded';

function SessionDesk({ api, app }: Part) {
  const positions = useRef<ReadingPositions>(new Map());
  const [indexOpen, setIndexOpen] = useState(false);
  const [activity, setActivity] = useState<AttentionItem[]>([]);
  const index = useId();
  const workspace = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const chosenFromIndex = useRef(false);
  const narrow = useNarrowDesk();
  const [folded, setFolded] = useState(() => localStorage.getItem(FOLDED) === 'true');
  const [arranging, setArranging] = useState(false);
  const visible = narrow ? indexOpen : !folded;
  const fold = (value: boolean) => {
    localStorage.setItem(FOLDED, String(value));
    setFolded(value);
  };
  useLayoutEffect(() => {
    setIndexOpen(false);
    if (
      narrow &&
      app.selected &&
      (chosenFromIndex.current || workspace.current?.querySelector('.sidebar')?.contains(document.activeElement))
    )
      toggle.current?.focus();
    chosenFromIndex.current = false;
  }, [app.selected, narrow]);
  useLayoutEffect(() => {
    if (indexOpen) {
      const index = workspace.current?.querySelector('.sidebar');
      (
        index?.querySelector<HTMLButtonElement>('.session.chosen') ?? index?.querySelector<HTMLButtonElement>('button')
      )?.focus();
    }
  }, [indexOpen]);
  function dismissIndex() {
    setIndexOpen(false);
    toggle.current?.focus();
  }
  return (
    <div
      className="session-desk"
      ref={workspace}
      onKeyDown={(event) => {
        if (
          event.key === 'Escape' &&
          indexOpen &&
          !event.defaultPrevented &&
          !workspace.current?.querySelector('dialog[open]')
        ) {
          event.preventDefault();
          dismissIndex();
        }
      }}
    >
      {(narrow || folded) && (
        <div className="session-path">
          <button
            ref={toggle}
            className="index-toggle"
            aria-controls={index}
            aria-expanded={visible}
            title={app.t('sessions')}
            onClick={() => (narrow ? setIndexOpen(!indexOpen) : fold(false))}
          >
            <svg viewBox="0 0 20 20" aria-hidden="true">
              <path d="M3 4h14v12H3z M7 4v12 M9 8h5 M9 11h5" />
            </svg>
            {app.t('sessions')}
          </button>
        </div>
      )}
      <div className={visible ? 'workspace index-visible' : 'workspace index-hidden'}>
        <SessionList
          api={api}
          app={app}
          id={index}
          hidden={!visible}
          activity={activity}
          fold={narrow ? undefined : () => fold(true)}
          arrange={() => {
            setArranging(!arranging);
            if (narrow) dismissIndex();
          }}
          choose={(session) => {
            chosenFromIndex.current = session !== app.selected;
            if (!session) setArranging(false);
            app.setSelected(session);
            if (narrow && (app.selected || !session)) dismissIndex();
          }}
        />
        {supports(api, 'AttentionView') ? (
          <WorkbenchView
            api={api}
            t={app.t}
            report={app.report}
            selected={app.selected}
            knownSessions={app.knownSessions}
            select={app.setSelected}
            listed={setActivity}
            arranging={arranging}
            setArranging={setArranging}
            home={<NewSession api={api} app={app} />}
            conversation={<Conversation api={api} app={app} positions={positions.current} />}
          />
        ) : app.selected ? (
          <Conversation api={api} app={app} positions={positions.current} />
        ) : (
          <div className="session-home">
            <PolarChart />
            <NewSession api={api} app={app} />
          </div>
        )}
      </div>
    </div>
  );
}

/** The page of the chosen tab. */
function Page({ api, app, editors }: Part & { editors: Editors }) {
  const { t, tab, setTab, report, refresh, workspaces, recipes, sendContribution, setSelected } = app;
  const page = tab;
  return page === 'models' ? (
    <Models api={api} t={t} report={report} />
  ) : page === 'access' ? (
    <Access api={api} t={t} report={report} />
  ) : page === 'mcp' ? (
    <Mcp api={api} t={t} report={report} />
  ) : page === 'hooks' ? (
    <Hooks api={api} t={t} report={report} />
  ) : page === 'permissions' ? (
    <PermissionRules api={api} t={t} report={report} />
  ) : page === 'stage' ? (
    <Stage api={api} t={t} report={report} />
  ) : page === 'gateway' ? (
    <Gateway
      api={api}
      t={t}
      report={report}
      changed={refresh}
      backends={
        <Configuration
          key="backends"
          api={api}
          editors={editors}
          t={t}
          report={report}
          changed={refresh}
          scope="backends"
          instanceStatus={(instance, roster, tiles) => (
            <InstanceStatus
              roster={roster}
              tiles={tiles}
              key={`${instance.Id}@${instance.Revision}`}
              api={api}
              t={t}
              report={report}
              instance={instance}
            />
          )}
          instanceSettings={(instance, catalog) => (
            <InstanceSettings api={api} t={t} report={report} instance={instance} catalog={catalog} />
          )}
          session={app.selected}
          sessions={app.sessions}
          selectSession={app.setSelected}
          snapshot={app.snapshot?.Session.Id === app.selected ? app.snapshot : null}
          send={app.sendWorkflow}
          openSession={() => setTab('sessions')}
          revision={app.jobRevision}
        />
      }
    />
  ) : page === 'memory' ? (
    <Memory api={api} t={t} report={report} workspaces={workspaces} submit={sendContribution} />
  ) : page === 'triggers' ? (
    <Triggers
      api={api}
      t={t}
      report={report}
      recipes={recipes}
      workspaces={workspaces}
      open={(session) => {
        setSelected(session);
        setTab('sessions');
        void refresh().catch(report);
      }}
    />
  ) : page === 'knowledge' ? (
    <Knowledge api={api} t={t} report={report} changed={refresh} />
  ) : page === 'configuration' || page === 'research' ? (
    <Configuration
      key={page}
      api={api}
      editors={editors}
      recipeChoices={app.catalog.map((item) => item.Recipe.Id)}
      t={t}
      report={report}
      changed={refresh}
      scope={page === 'research' ? 'research' : 'general'}
      session={app.selected}
      sessions={app.sessions}
      selectSession={app.setSelected}
      snapshot={app.snapshot?.Session.Id === app.selected ? app.snapshot : null}
      send={app.sendWorkflow}
      openSession={() => setTab('sessions')}
      revision={app.jobRevision}
    />
  ) : (
    <SessionDesk key={app.visit} api={api} app={app} />
  );
}

/** Moves a reported failure into the corner notifications, with its diagnosis behind a disclosure. */
function FailureNotice({ app }: { app: Controller }) {
  const { error, setError, t } = app;
  useEffect(() => {
    if (!error) return;
    toast(errorText(t, error, location.origin), 'bad', {
      detail: (
        <details>
          <summary>{t('details')}</summary>
          <code>{error.code}</code>
          <p>{error.message}</p>
        </details>
      ),
    });
    setError(null);
  }, [error]);
  return null;
}

export function App({ api }: { api: Api }) {
  const editors = useMemo(() => new Editors(), [api]);
  const app = useController(api);
  const { language, setLanguage, t, authenticated } = app;
  return (
    <div className={authenticated ? 'shell signed-in' : 'shell'}>
      <header>
        <div className="brand">
          <span className="armillary-mark" aria-hidden="true">
            <i />
          </span>
          <strong>Armillary</strong>
        </div>
        {authenticated && (
          <div className="host-identity" title={t('connected')}>
            <span className="sr-only">{t('connected')}</span>
            <span className="host-dot" aria-hidden="true" />
            <span>{location.host}</span>
            <small>{api.identity?.Principal.Id}</small>
          </div>
        )}
        <label className="language">
          <span className="sr-only">{t('language')}</span>
          <Select value={language} onChange={(event) => setLanguage(event.target.value as Language)}>
            {languages.map((choice) => (
              <option key={choice.tag} value={choice.tag}>
                {choice.name}
              </option>
            ))}
          </Select>
        </label>
        {authenticated && (
          <button className="sign-out" aria-label={t('logout')} title={t('logout')} onClick={() => void app.logout()}>
            <svg viewBox="0 0 20 20" aria-hidden="true">
              <path d="M9 3H3v14h6 M7 10h11 M14 6l4 4-4 4" />
            </svg>
          </button>
        )}
      </header>
      <FailureNotice app={app} />
      <Toaster close={t('dismiss')} />
      {!authenticated ? (
        <Login api={api} app={app} />
      ) : (
        <>
          <Navigation
            api={api}
            tab={app.tab}
            select={(next) => {
              app.setTab(next);
              app.setSelected('');
            }}
            t={t}
          />
          <div className="desk">
            <Hosts
              api={api}
              t={t}
              report={app.report}
              visible={app.tab === 'hosts'}
              open={(session) => {
                app.setSelected(session);
                app.setTab('sessions');
              }}
            />
            {app.tab !== 'hosts' && <Page api={api} app={app} editors={editors} />}
          </div>
        </>
      )}
    </div>
  );
}
