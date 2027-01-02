import {
  approvalModeName,
  messageModeName,
  setApprovalMode,
  setMessageMode,
} from '../features/conversation/approvalMode.ts';
import { ThemeMenu } from './ThemeMenu.tsx';
import { FolderBar, useOnline } from '../features/folders/FolderBar.tsx';
import { DeviceIcons } from '../features/devices/DeviceMark.tsx';
import { Icon, Menu } from './Menu.tsx';
import { Boundary } from './Boundary.tsx';
import { NewSession, sends } from './NewSession.tsx';
import { SessionList } from './SessionList.tsx';
import { PolarChart } from './PolarChart.tsx';
import { Navigation } from './Navigation.tsx';
import { PermissionRules } from '../features/permissions/PermissionRules.tsx';
import { Knowledge } from '../features/knowledge/Knowledge.tsx';
import { Mail } from '../features/mail/Mail.tsx';
import { RunResolutionView } from '../features/permissions/RunResolution.tsx';
import { grants } from '../features/permissions/client.ts';
import { Hooks } from '../features/hooks/Hooks.tsx';
import { Phones } from '../features/devices/Phones.tsx';
import { Devices } from '../features/devices/Devices.tsx';
import { Sandboxes } from '../features/sandboxes/Sandboxes.tsx';
import { Mcp } from '../features/mcp/Mcp.tsx';
import { Stage } from '../features/stage/Stage.tsx';
import { Gateway, InstanceStatus } from '../features/gateway/Gateway.tsx';
import { InstancePolicy, InstancePrices } from '../features/gateway/InstanceSettings.tsx';
import { Memory } from '../features/sourceMemory/Memory.tsx';
import { SlashMenu, useSlashMenu } from '../features/conversation/Skills.tsx';
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Toaster, toast } from './Toast.tsx';
import { Tooltip } from './Tooltip.tsx';
import { ConfirmHost, confirmAction } from './Confirm.tsx';
import { Hosts } from '../features/hosts/Hosts.tsx';
import { Editors } from '../features/configuration/editor.ts';
import { Inputs } from '../features/conversation/Inputs.tsx';
import { operating, usedDevice, voiceShortcut } from '../features/voice/shortcuts.ts';
import { VoiceBar } from '../features/voice/Voice.tsx';
import { Candidates } from '../features/conversation/Candidates.tsx';
import { Api, supports } from '../api.ts';
import { useController } from './useController.ts';
import { stateText, errorText, languages } from '../l10n.ts';
import type { Language } from '../l10n.ts';
import { useReadingPosition, type ReadingPositions } from '../features/conversation/useReadingPosition.ts';
import { DecisionBank, MessageList, Reasoning } from '../features/conversation/Views.tsx';
import { Markdown } from '../features/conversation/Markdown.tsx';
import { ChangesBar } from '../features/conversation/Changes.tsx';
import { changedFiles } from '../features/conversation/changes.ts';
import { AttachedFiles, FilePicker, useAttaching } from '../features/conversation/Attaching.tsx';
import { Configuration } from '../features/configuration/Configuration.tsx';
import { Triggers } from '../features/triggers/Triggers.tsx';
import { Models } from '../features/models/Models.tsx';
import { Access } from '../features/access/Access.tsx';
import { Workbench } from '../features/workbench/Workbench.tsx';
import { useTabs } from '../features/workbench/hooks.ts';
import { useNarrowDesk } from './SessionIndex.tsx';
import { SessionLabels } from './SessionLabels.tsx';
import { conversationTitle } from './sessionTitle.ts';
import type { ApprovalMode, AttentionItem, SessionMessageMode } from '@armillary/protocol';
import { Select } from './Select.tsx';
import { Inspector, type InspectorHandle } from '../features/inspector/Inspector.tsx';
import { StateTag } from '../features/inspector/parts.tsx';
import type { Page } from '../features/inspector/page.ts';
import { RecipeAvatar, contractOf } from '../features/recipes/RecipeFace.tsx';
import { Waiting } from './Placeholder.tsx';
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
function SessionHeader({
  api,
  app,
  snapshot,
  inspecting,
  inspect,
}: Session & { inspecting: boolean; inspect: () => void }) {
  const { t, lifecycle } = app;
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
  const messages = session.Messages ?? 'Wake';
  const setsMessages = supports(api, 'SessionMessages') && api.holds('Sessions:Write') && session.State !== 'Closed';
  const setMessages = (mode: SessionMessageMode) =>
    void app.action(async () => {
      await setMessageMode(api, session.Id, mode);
      await app.loadSnapshot(session.Id);
    });
  return (
    <div className="session-header">
      <h1>{name}</h1>
      {session.Anonymous && <span className="anonymous-mark">{t('anonymousSession')}</span>}
      {session.State !== 'Active' && <StateTag state={session.State} t={t} />}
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
      {messages !== 'Wake' &&
        (setsMessages ? (
          <button
            className="approval-mode on"
            title={t('sessionMessagesWakeHint')}
            disabled={app.busy}
            onClick={() => setMessages('Wake')}
          >
            {t(messageModeName[messages])}
          </button>
        ) : (
          <span className="approval-mode on">{t(messageModeName[messages])}</span>
        ))}
      <Menu
        icon="more"
        label={t('sessionActions')}
        content={
          <>
            {supports(api, 'SessionLabels') && api.holds('Sessions:Write') && (
              <button onClick={() => setLabels(true)}>{t('sessionLabels')}</button>
            )}
            {(setsApproval || plans) && <hr />}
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
            {setsMessages && (
              <>
                <hr />
                {(['Wake', 'Hold', 'Off'] as const)
                  .filter((mode) => mode !== messages)
                  .map((mode) => (
                    <button key={mode} disabled={app.busy} onClick={() => setMessages(mode)}>
                      {t(messageModeName[mode])}
                    </button>
                  ))}
              </>
            )}
            {api.holds('Sessions:Write') && session.State !== 'Closed' && (
              <>
                <hr />
                <button
                  disabled={app.busy || session.State === 'Closing'}
                  onClick={() => void lifecycle(session.State === 'Paused' ? 'resume' : 'pause')}
                >
                  {t(session.State === 'Paused' ? 'resume' : 'pause')}
                </button>
                <button disabled={app.busy || session.State === 'Closing'} onClick={() => void lifecycle('close')}>
                  {t('close')}
                </button>
              </>
            )}
            {supports(api, 'SessionArchive') && api.holds('Sessions:Write') && (
              <>
                <hr />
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
                {supports(api, 'ScreenTime') && usedDevice(snapshot.Messages) && (
                  <button
                    disabled={app.busy}
                    onClick={async () => {
                      if (await confirmAction(t('screenPicturesConfirm', { Name: name }), t('screenPicturesClear')))
                        void app.clearPictures(session);
                    }}
                  >
                    {t('screenPicturesClear')}
                  </button>
                )}
                <button
                  className="danger"
                  disabled={app.busy}
                  onClick={async () => {
                    if (
                      await confirmAction(
                        t(session.State === 'Closed' ? 'confirmDeleteSession' : 'confirmCloseDeleteSession', {
                          Name: name,
                        }),
                        t('deleteSession'),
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
      <button
        type="button"
        className="icon-button open-inspector"
        aria-pressed={inspecting}
        aria-label={t('sessionDetails')}
        title={t('sessionDetails')}
        onClick={inspect}
      >
        <Icon name="details" />
      </button>
      {labels && <SessionLabels api={api} app={app} session={session} close={() => setLabels(false)} />}
    </div>
  );
}

/** The selected Session: its conversation, what it waits for, and the panel with everything else about it. */
function SessionContent(props: Session & { positions: ReadingPositions }) {
  const { api, app, snapshot, selected } = props;
  const { t, report, refresh } = app;
  const online = useOnline(api, snapshot.Session.Folder, snapshot.Session.Id);
  const scroller = useReadingPosition(selected, props.positions);
  const inspector = useRef<InspectorHandle>(null);
  const [inspecting, setInspecting] = useState(false);
  const [talking, setTalking] = useState(false);
  // Escape twice ends the voice and the work it was steering on a phone or computer.
  const end = useRef(() => {});
  end.current = () => {
    if (app.active && operating(snapshot.Messages)) void app.cancel(app.active.Id);
  };
  const voiceable =
    snapshot.Session.State === 'Active' && api.holds('Configuration:Read') && api.holds('Gateway:Read') && !talking;
  useEffect(() => {
    if (!voiceable && !talking) return;
    const handle = voiceShortcut();
    const key = (event: KeyboardEvent) => {
      if (document.hidden || document.querySelector('dialog[open], [role="menu"], [role="listbox"]')) return;
      if (!handle(event, talking, performance.now())) return;
      event.preventDefault();
      setTalking(!talking);
      if (event.key === 'Escape') end.current();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [talking, voiceable]);
  const files = useMemo(() => changedFiles(snapshot.Messages), [snapshot.Messages]);
  return (
    <>
      <SessionHeader
        {...props}
        inspecting={inspecting}
        inspect={() => (inspecting ? inspector.current?.dismiss() : inspector.current?.open())}
      />
      <div ref={scroller} className="conversation-scroll">
        <Transcript {...props} open={(page) => inspector.current?.show(page)} />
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
      </div>
      <div className="conversation-dock">
        <ConversationActions {...props} />
        <Decisions {...props} />
        {snapshot.Session.Folder && <FolderBar folder={snapshot.Session.Folder.Folder} online={online} t={t} />}
        <ChangesBar files={files} t={t} open={() => inspector.current?.open('changes')} />
        {talking && <VoiceBar api={api} session={selected} t={t} report={report} close={() => setTalking(false)} />}
        <Composer {...props} online={online} talk={voiceable ? () => setTalking(true) : undefined} />
      </div>
      <Inspector
        ref={inspector}
        api={api}
        app={app}
        snapshot={snapshot}
        files={files}
        opened={inspecting}
        setOpened={setInspecting}
      />
    </>
  );
}

/** Committed messages, the text still streaming and the state of the last Run. */
function Transcript({ api, app, snapshot, selected, open }: Session & { open: (page: Page) => void }) {
  const { t, partial, report } = app;
  const speaker = snapshot.Session.Recipe.Id;
  const face = <RecipeAvatar api={api} name={speaker} contract={contractOf(app.catalog, speaker)} />;
  // Streamed text goes on with the turn when its last message is not the person's.
  const going = (snapshot.Messages.at(-1)?.Role ?? 'User') !== 'User';
  const last = snapshot.Runs.at(-1);
  const cuts = useMemo(
    () => new Map((snapshot.VoiceCuts ?? []).map((cut) => [cut.MessageId, cut])),
    [snapshot.VoiceCuts],
  );
  return (
    <div className="messages" aria-live="polite">
      <MessageList
        messages={snapshot.Messages}
        cuts={cuts}
        approvals={snapshot.Approvals}
        speaker={speaker}
        face={face}
        inspect={(message, blocks) => open({ kind: 'message', message: { ...message, Blocks: blocks } })}
        tools={snapshot.ConfigSnapshot.ToolDefinitions}
        t={t}
        api={api}
        session={selected}
        report={report}
      >
        {Object.entries(partial).map(([id, value]) => (
          <article className={`message assistant streaming${going ? ' continued' : ''}`} key={id}>
            {!going && (
              <h3>
                {face}
                {speaker}
              </h3>
            )}
            {value.reasoning && <Reasoning text={value.reasoning} t={t} />}
            <Markdown text={value.text} />
          </article>
        ))}
      </MessageList>
      {last && last.State !== 'Completed' && (
        <button className="run-event" data-state={last.State} onClick={() => open({ kind: 'run', run: last })}>
          {last.State === 'Running' ? <RunningSky /> : <span className="tool-mark" aria-hidden="true" />}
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
      {supports(api, 'SessionInputQueue') && (inputQueue?.Pending.length || inputPending || inputWithdrawals.length) ? (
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
      {/* Until the request ends, whether it was accepted is still to come. */}
      {pending && !busy && (
        <div className="info-notice" role="status">
          <span>{t('submissionUncertain')}</span>
          <q>{pending.request.Input}</q>
          <button onClick={() => void retrySubmission()}>{t('retrySubmission')}</button>
        </div>
      )}
      {snapshot.Runs.at(-1)?.State === 'Interrupted' && snapshot.Runs.at(-1)?.Workflow && (
        <p>{t('workflowRetryFixed')}</p>
      )}
    </>
  );
}
function Composer({ api, app, snapshot, online, talk }: Session & { online: boolean; talk?: () => void }) {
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
              <option value="Next">{t('inputNext')}</option>
              <option value="Later">{t('inputLater')}</option>
              <option value="Now">{t('inputNow')}</option>
            </Select>
          )}
          {talk && !draft.trim() && (
            <button
              type="button"
              className="icon-button quiet"
              aria-label={t('voiceConversation')}
              aria-keyshortcuts="Control+Alt+V"
              title={t('voiceConversation') + ' (Ctrl+Alt+V)'}
              onClick={talk}
            >
              <Icon name="mic" />
            </button>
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

/** A Run going on: a star, the moon and a starry sky in turn. */
function RunningSky() {
  return (
    <svg className="running-sky" viewBox="0 0 20 20" aria-hidden="true">
      <path className="sky-star" d="M10 3.5l1.6 4.9 4.9 1.6-4.9 1.6L10 16.5l-1.6-4.9L3.5 10l4.9-1.6z" />
      <path className="sky-moon" d="M12.8 3.8a6.6 6.6 0 1 0 3.4 10.9A5.4 5.4 0 0 1 12.8 3.8z" />
      <g className="sky-field">
        <path d="M6 4.5l.7 2 2 .7-2 .7L6 10l-.7-2-2-.7 2-.7z" />
        <path d="M14 9l.9 2.4 2.4.9-2.4.9L14 15.6l-.9-2.4-2.4-.9 2.4-.9z" />
        <circle cx="14.5" cy="4.5" r="0.9" />
        <circle cx="5.5" cy="14.5" r="0.9" />
        <circle cx="10" cy="11" r="0.6" />
      </g>
    </svg>
  );
}

/** The selected Session and its loading state. */
function Conversation({ api, app, positions }: Part & { positions: ReadingPositions }) {
  const { t, selected, snapshot } = app;
  return (
    <main className="conversation">
      {!snapshot || snapshot.Session.Id !== selected ? (
        <Waiting t={t} />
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
  const tabs = useTabs(api, app.selected, app.setSelected, app.knownSessions, app.report);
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
          choose={(session, apart) => {
            chosenFromIndex.current = session !== app.selected;
            if (apart) tabs.add(session);
            else app.setSelected(session);
            if (narrow && (app.selected || !session)) dismissIndex();
          }}
        />
        <Workbench
          api={api}
          t={app.t}
          report={app.report}
          tabs={tabs}
          selected={app.selected}
          select={app.setSelected}
          elsewhere={() => app.setTab('triggers')}
          naming={(id) => {
            const session = app.sessions.find((session) => session.Id === id);
            const open = app.snapshot?.Session.Id === id ? app.snapshot : undefined;
            return {
              title: session?.Name ?? (open ? conversationTitle(open) : ''),
              fallback: session?.Worktree?.Name || session?.Recipe.Id || open?.Session.Recipe.Id || id.slice(0, 8),
            };
          }}
          listed={setActivity}
          home={<NewSession api={api} app={app} />}
          conversation={
            <Boundary key={app.selected} t={app.t}>
              <Conversation api={api} app={app} positions={positions.current} />
            </Boundary>
          }
        />
      </div>
    </div>
  );
}

/** The page of the chosen tab. */
function Page({
  api,
  app,
  editors,
  focusPhone,
  openPermissions,
}: Part & {
  editors: Editors;
  focusPhone: string | undefined;
  openPermissions: (id: string) => void;
}) {
  const { t, tab, setTab, report, refresh, workspaces, sendContribution, setSelected } = app;
  const page = tab;
  return page === 'models' ? (
    <Models api={api} t={t} report={report} />
  ) : page === 'access' ? (
    <Access api={api} t={t} report={report} />
  ) : page === 'mcp' ? (
    <Mcp api={api} t={t} report={report} />
  ) : page === 'phones' ? (
    <Phones api={api} t={t} openPermissions={openPermissions} report={report} />
  ) : page === 'devices' ? (
    <Devices api={api} t={t} report={report} changed={refresh} />
  ) : page === 'sandboxes' ? (
    <Sandboxes
      api={api}
      t={t}
      recipes={app.catalog.map((item) => item.Recipe.Id)}
      open={(session) => {
        setSelected(session);
        setTab('sessions');
        void refresh().catch(report);
      }}
      failed={report}
    />
  ) : page === 'hooks' ? (
    <Hooks api={api} t={t} report={report} workspaces={workspaces} folders={app.folders} />
  ) : page === 'permissions' ? (
    <PermissionRules
      api={api}
      t={t}
      report={report}
      workspaces={workspaces}
      folders={app.folders}
      first={app.workspace}
      changed={refresh}
    />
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
          instanceStatus={(instance, shown) => (
            <InstanceStatus
              {...shown}
              key={`${instance.Id}@${instance.Revision}`}
              api={api}
              t={t}
              report={report}
              instance={instance}
            />
          )}
          instanceSettings={(instance, part, catalog) =>
            part === 'policy' ? (
              <InstancePolicy api={api} t={t} report={report} instance={instance} />
            ) : (
              <InstancePrices api={api} t={t} report={report} instance={instance} catalog={catalog} />
            )
          }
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
    <Memory
      api={api}
      t={t}
      report={report}
      workspaces={workspaces}
      submit={sendContribution}
      sessions={app.sessions}
      openSession={(session) => {
        setSelected(session);
        setTab('sessions');
      }}
    />
  ) : page === 'triggers' ? (
    <Triggers
      api={api}
      t={t}
      report={report}
      workspaces={workspaces}
      open={(session) => {
        setSelected(session);
        setTab('sessions');
        void refresh().catch(report);
      }}
    />
  ) : page === 'knowledge' ? (
    <Knowledge api={api} t={t} report={report} changed={refresh} />
  ) : page === 'mail' ? (
    <Mail api={api} t={t} report={report} changed={refresh} />
  ) : page === 'configuration' || page === 'research' ? (
    <Configuration
      key={page}
      api={api}
      focusPhone={focusPhone}
      editors={editors}
      workspaces={workspaces}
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
  // Page remounts on every tab change. Carry the target only for this visit.
  const [permissionTarget, setPermissionTarget] = useState<{ id: string; visit: number; api: Api }>();
  function openPermissions(id: string) {
    setPermissionTarget({ id, visit: app.visit + 1, api });
    app.setTab('configuration');
  }
  const { language, setLanguage, t, authenticated } = app;
  return (
    <DeviceIcons.Provider value={app.deviceIcons}>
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
          <ThemeMenu label={t('theme')} system={t('themeSystem')} />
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
        <Tooltip />
        <ConfirmHost cancel={t('confirmCancel')} title={t('confirmTitle')} />
        {!authenticated ? (
          app.loginNeeded && <Login api={api} app={app} />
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
              {app.tab !== 'hosts' && (
                <Boundary key={app.tab} t={t}>
                  <Page
                    api={api}
                    app={app}
                    editors={editors}
                    openPermissions={openPermissions}
                    focusPhone={
                      permissionTarget?.api === api && permissionTarget.visit === app.visit
                        ? permissionTarget.id
                        : undefined
                    }
                  />
                </Boundary>
              )}
            </div>
          </>
        )}
      </div>
    </DeviceIcons.Provider>
  );
}
