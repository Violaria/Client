/**
 * The workbench of the page: spaces and tabs, panes in a split tree, the attention sidebar and the notice the
 * Protocol rule gives. The pane showing the selected Session holds its full conversation; every other Session pane
 * follows its own Session live.
 */
import { useEffect, useLayoutEffect, useRef } from 'react';
import type { ReactNode, PointerEvent as ReactPointerEvent, DragEvent } from 'react';
import type { AttentionItem, AttentionKind } from '@armillary/protocol';
import { PolarChart } from '../../app/PolarChart.tsx';
import { Api, supports } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { DecisionBank, MessageList, RunStatus, TranscriptPanel } from '../conversation/Views.tsx';
import { Markdown } from '../conversation/Markdown.tsx';
import { Jobs } from '../jobs/Jobs.tsx';
import { Agents } from '../agents/Agents.tsx';
import { Usage } from '../gateway/Usage.tsx';
import { Workbench, priority, viewOf, viewSession, sameView } from './model.ts';
import type { Direction, Node, Tab, View } from './model.ts';
import { VIEW_TYPE, dragView, useAttention, useSessionFeed, useWorkbench } from './hooks.ts';
import { Select } from '../../app/Select.tsx';
import { Activity } from './Activity.tsx';
import { RunResolutionView } from '../permissions/RunResolution.tsx';
import { grants } from '../permissions/client.ts';

type Report = (error: unknown) => void;
interface Shared {
  api: Api;
  t: Translate;
  report: Report;
}
/** The mark of an attention priority: needs the person, went wrong, finished. */
function mark(kind: AttentionKind): string {
  return ['', '✓', '▲', '●'][priority(kind)]!;
}
function title(t: Translate, view: View): string {
  const kind = t('viewKind', { Kind: view.kind.charAt(0).toUpperCase() + view.kind.slice(1) });
  switch (view.kind) {
    case 'session':
      return `${kind} · ${view.session.slice(0, 8)}`;
    case 'run':
      return `${kind} · ${view.run.slice(0, 8)}`;
    case 'agentExecution':
      return `${kind} · ${view.agent} · ${view.execution.slice(0, 8)}`;
    case 'job':
      return `${kind} · ${view.job.slice(0, 8)}`;
    default:
      return kind;
  }
}

function AttentionList({
  items,
  api,
  t,
  jump,
  seen,
  chart = false,
}: {
  items: AttentionItem[];
  api: Api;
  chart?: boolean;
  t: Translate;
  jump: (item: AttentionItem) => void;
  seen: () => void;
}) {
  return items.length === 0 ? (
    <div className="attention-empty">
      {chart && <PolarChart />}
      <p>{t('attentionClear')}</p>
    </div>
  ) : (
    <Activity
      items={items}
      api={api}
      t={t}
      open={jump}
      drag={(event, item) => dragView(event, viewOf(item.Subject))}
      seen={seen}
    />
  );
}

/** A Session a pane follows on its own: its messages, streaming text, last Run and the approvals awaiting a decision. */
function SessionFeed({ api, t, report, view }: Shared & { view: View }) {
  const session = viewSession(view);
  const { snapshot, partial, jobRevision, decide } = useSessionFeed(api, session, report);
  if (!session || !snapshot) return <p>{t('loading')}</p>;
  const tools = snapshot.ConfigSnapshot.ToolDefinitions;
  if (view.kind === 'job')
    return (
      <Jobs
        key={`${session}:${view.job}`}
        initialJob={view.job}
        api={api}
        session={session}
        revision={jobRevision}
        tools={tools}
        t={t}
        report={report}
      />
    );
  if (view.kind === 'agentExecution')
    return (
      <Agents
        api={api}
        session={session}
        revision={snapshot.Cursor}
        snapshot={snapshot.ConfigSnapshot}
        t={t}
        report={report}
        closed={['Closed', 'Closing'].includes(snapshot.Session.State)}
      />
    );
  const run = view.kind === 'run' ? view.run : undefined;
  const lastRun = run === undefined ? snapshot.Runs.at(-1) : snapshot.Runs.find((entry) => entry.Id === run);
  return (
    <TranscriptPanel
      decisions={
        <DecisionBank
          approvals={snapshot.Approvals}
          tools={tools}
          t={t}
          decide={decide}
          remember={grants(api)}
          resolution={
            lastRun?.State === 'ReconcileRequired' && supports(api, 'RunResolution') ? (
              <RunResolutionView api={api} run={lastRun} tools={tools} t={t} report={report} />
            ) : undefined
          }
          run={run}
        />
      }
    >
      {snapshot.Messages.length === 0 && <p className="muted">{t('emptyMessages')}</p>}
      <MessageList
        messages={snapshot.Messages}
        approvals={snapshot.Approvals}
        speaker={snapshot.Session.Recipe.Id}
        tools={tools}
        t={t}
        api={api}
        session={session}
        report={report}
      >
        {Object.entries(partial)
          .filter(([id]) => run === undefined || id === run)
          .map(([id, value]) => (
            <article className="message assistant" key={id}>
              <h3>{snapshot.Session.Recipe.Id}</h3>
              <Markdown text={value.text} />
            </article>
          ))}
      </MessageList>
      {lastRun && lastRun.State !== 'Completed' && <RunStatus run={lastRun} t={t} />}
    </TranscriptPanel>
  );
}

interface Layout extends Shared {
  tab: Tab;
  change: (edit: (workbench: Workbench) => void) => void;
  selected: string;
  /** The pane that holds the selected Session's full conversation. */
  primary: number | undefined;
  conversation: ReactNode;
  items: AttentionItem[];
  jump: (item: AttentionItem) => void;
  seen: () => void;
}
/** Where a drop on a pane puts the dragged view: an edge splits the pane there, the middle shows it in the pane. */
function dropPlace(event: DragEvent<HTMLElement>): { direction: Direction; before: boolean } | null {
  const rect = event.currentTarget.getBoundingClientRect();
  const x = (event.clientX - rect.left) / rect.width;
  const y = (event.clientY - rect.top) / rect.height;
  if (x < 0.25) return { direction: 'horizontal', before: true };
  if (x > 0.75) return { direction: 'horizontal', before: false };
  if (y < 0.25) return { direction: 'vertical', before: true };
  if (y > 0.75) return { direction: 'vertical', before: false };
  return null;
}
function Pane({ pane, ...layout }: Layout & { pane: number }) {
  const { api, t, report, tab, change, primary, conversation, items, jump, seen } = layout;
  const view = tab.views.get(pane)!;
  const focused = tab.focus === pane;
  const onDrop = (event: DragEvent<HTMLElement>) => {
    const data = event.dataTransfer.getData(VIEW_TYPE);
    if (!data) return;
    event.preventDefault();
    const dropped = JSON.parse(data) as View;
    const place = dropPlace(event);
    change(() => {
      if (place === null) {
        tab.views.set(pane, dropped);
        tab.focusPane(pane);
        return;
      }
      const added = tab.splitPane(pane, place.direction, dropped, place.before);
      if (added !== undefined) tab.focusPane(added);
    });
  };
  const split = (direction: Direction) =>
    change(() => {
      const added = tab.splitPane(pane, direction, { kind: 'attention' });
      if (added !== undefined) tab.focusPane(added);
    });
  const content =
    view.kind === 'attention' ? (
      <AttentionList items={items} api={api} t={t} jump={jump} seen={seen} chart />
    ) : view.kind === 'gatewayUsage' ? (
      supports(api, 'ModelGatewayManagement') && api.holds('Gateway:Read') ? (
        <Usage api={api} t={t} report={report} />
      ) : (
        <p className="muted">{t('authScopeMissing')}</p>
      )
    ) : view.kind === 'session' && pane === primary ? (
      conversation
    ) : (
      <SessionFeed key={JSON.stringify(view)} api={api} t={t} report={report} view={view} />
    );
  return (
    <section
      className={focused ? 'pane focused' : 'pane'}
      onMouseDown={() => {
        if (!focused) change(() => tab.focusPane(pane));
      }}
      onDragOver={(event) => {
        if (event.dataTransfer.types.includes(VIEW_TYPE)) event.preventDefault();
      }}
      onDrop={onDrop}
    >
      <header className="pane-head">
        <strong>{title(t, view)}</strong>
        <span className="pane-actions">
          <button
            title={t('workbenchSplitRight')}
            aria-label={t('workbenchSplitRight')}
            onClick={() => split('horizontal')}
          >
            ⇆
          </button>
          <button
            title={t('workbenchSplitDown')}
            aria-label={t('workbenchSplitDown')}
            onClick={() => split('vertical')}
          >
            ⇅
          </button>
          <button
            title={t('workbenchClosePane')}
            aria-label={t('workbenchClosePane')}
            onClick={(event) => {
              event.stopPropagation();
              change((workbench) => {
                if (!tab.closePane(pane)) workbench.closeTab(tab.id);
              });
            }}
          >
            ✕
          </button>
        </span>
      </header>
      <div className="pane-body">{content}</div>
    </section>
  );
}
function Split({ node, path, ...layout }: Layout & { node: Node; path: boolean[] }) {
  const box = useRef<HTMLDivElement>(null);
  if ('pane' in node) return <Pane pane={node.pane} {...layout} />;
  const horizontal = node.direction === 'horizontal';
  const resize = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    const rect = box.current!.getBoundingClientRect();
    const move = (moved: PointerEvent) => {
      const ratio = horizontal ? (moved.clientX - rect.left) / rect.width : (moved.clientY - rect.top) / rect.height;
      layout.change(() => layout.tab.setRatio(path, ratio));
    };
    const end = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', end);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', end);
  };
  return (
    <div ref={box} className={horizontal ? 'split horizontal' : 'split vertical'}>
      <div className="split-part" style={{ flexBasis: `${node.ratio * 100}%` }}>
        <Split node={node.first} path={[...path, false]} {...layout} />
      </div>
      <div
        className="divider"
        role="separator"
        aria-orientation={horizontal ? 'vertical' : 'horizontal'}
        onPointerDown={resize}
      />
      <div className="split-part" style={{ flexBasis: `${(1 - node.ratio) * 100}%` }}>
        <Split node={node.second} path={[...path, true]} {...layout} />
      </div>
    </div>
  );
}

/**
 * The workbench. `selected` is the selected Session and `select` selects one; `conversation` is the full view of the
 * selected Session, shown in the pane that shows it.
 */
export function WorkbenchView({
  api,
  t,
  report,
  selected,
  select,
  conversation,
  knownSessions,
  listed,
  arranging,
  setArranging,
  home,
}: Shared & {
  /** Whether the spaces, tabs and panes are shown for arranging. */
  arranging: boolean;
  setArranging: (arranging: boolean) => void;
  /** Where a new Session is begun. */
  home: ReactNode;
  /** Receives the attention items after every change, for the Session list to mark. */
  listed: (items: AttentionItem[]) => void;
  knownSessions: ReadonlySet<string> | null;
  selected: string;
  select: (session: string) => void;
  conversation: ReactNode;
}) {
  const { workbench, change } = useWorkbench(api, report);
  useEffect(() => {
    if (!knownSessions) return;
    let cleared = false;
    for (const space of workbench.spaces)
      for (const tab of space.tabs) {
        for (const [pane, view] of tab.views) {
          const id = viewSession(view);
          if (id && !knownSessions.has(id)) {
            tab.views.set(pane, { kind: 'attention' });
            cleared = true;
          }
        }
      }
    if (cleared) change(() => {});
  }, [knownSessions, workbench, change]);
  const tab = workbench.activeTab()!;
  const focusedView = workbench.focusedView();
  const viewing = selected && focusedView ? (viewSession(focusedView) ?? null) : null;
  const attention = useAttention(
    api,
    true,
    viewing,
    (items) => {
      if (workbench.recall(items)) change(() => {});
    },
    report,
  );
  useEffect(() => listed(attention.items), [listed, attention.items]);
  // The Session list marks what completed; beside a conversation stands what needs the person or went wrong.
  const urgent = attention.items.filter(
    (item) => priority(item.Kind) > 1 && (item.Subject.SessionId === undefined || item.Subject.SessionId !== selected),
  );
  // A stored pane becomes active only after the user selects a Session or follows a direct link.
  const fromPane = useRef<string | null>(null);
  function changePane(edit: (bench: Workbench) => void) {
    change(edit);
    selectFocusedPane();
  }
  function selectFocusedPane() {
    const view = workbench.focusedView();
    const session = view && viewSession(view);
    if (session && session !== selected) {
      fromPane.current = session;
      select(session);
    }
  }
  useLayoutEffect(() => {
    if (selected && fromPane.current !== selected) {
      const target: View = { kind: 'session', session: selected };
      const focused = workbench.focusedView();
      if (!focused || !sameView(focused, target)) change((bench) => bench.reveal(target));
    }
    fromPane.current = null;
  }, [selected, change, workbench]);
  const sessionView: View = { kind: 'session', session: selected };
  const primary =
    focusedView && selected && sameView(focusedView, sessionView)
      ? tab.focus
      : [...tab.views].sort(([left], [right]) => left - right).find(([, view]) => sameView(view, sessionView))?.[0];
  const jump = (item: AttentionItem) => changePane((edit) => edit.jump(item.Subject));
  useEffect(() => {
    if (arranging && !selected) selectFocusedPane();
  }, [arranging]);
  const simple =
    !!selected &&
    focusedView?.kind === 'session' &&
    tab.views.size === 1 &&
    workbench.spaces.length === 1 &&
    workbench.tabs().length === 1;
  const settled = workbench.tabs().filter((entry) => entry.settled !== null);
  const space = workbench.activeSpace()!;
  const layoutButton = (
    <button
      className="arrange"
      aria-label={t('workbenchToolbar')}
      title={t('workbenchToolbar')}
      aria-expanded={arranging}
      onClick={() => setArranging(!arranging)}
    >
      <svg viewBox="0 0 20 20" aria-hidden="true">
        <path d="M2.5 4h15v12h-15z M10 4v12 M10 10h7.5" />
      </svg>
    </button>
  );
  if (!selected && !arranging)
    return (
      <main className="session-home" aria-label={t('sessions')}>
        <PolarChart />
        {home}
        {urgent.length > 0 && <AttentionList items={urgent} api={api} t={t} jump={jump} seen={attention.seeAll} />}
      </main>
    );
  return (
    <div className={simple && !arranging ? 'workbench single-conversation' : 'workbench'}>
      {arranging && (simple || !selected) && layoutButton}
      <div className="workbench-bar" role="toolbar" aria-label={t('workbenchToolbar')}>
        <span className="spaces">
          {workbench.spaces.map((entry) => (
            <button
              key={entry.id}
              className={entry.id === space.id ? 'chosen' : ''}
              onClick={() => changePane((edit) => (edit.active = entry.id))}
            >
              ◆ {t('workbenchSpace', { Name: entry.name })}
            </button>
          ))}
          <button
            title={t('workbenchNewSpace')}
            onClick={() => changePane((edit) => edit.addSpace({ kind: 'attention' }))}
          >
            + ◆
          </button>
        </span>
        <span className="tabs">
          {workbench.listedTabs().map((entry) => {
            const kind = Workbench.rollup(entry, attention.items);
            return (
              <button
                key={entry.id}
                className={entry.id === tab.id ? 'chosen' : ''}
                onClick={() => changePane((edit) => edit.selectTab(entry.id))}
              >
                {t('workbenchTab', { Name: entry.name })}
                {kind && <span className={`priority-${priority(kind)}`}> {mark(kind)}</span>}
              </button>
            );
          })}
          <button title={t('workbenchNewTab')} onClick={() => changePane((edit) => edit.addTab({ kind: 'attention' }))}>
            +
          </button>
        </span>
        <details className="tab-actions">
          <summary aria-label={t('commands')} title={t('commands')}>
            ···
          </summary>
          <div>
            <button onClick={() => changePane((edit) => edit.settle(tab.id, Date.now()))}>
              {t('workbenchSettle')}
            </button>
            {settled.length > 0 && (
              <Select
                aria-label={t('workbenchBringBack')}
                value=""
                onChange={(event) => changePane((edit) => edit.selectTab(event.target.value))}
              >
                <option value="">{t('workbenchSettled', { Count: settled.length })}</option>
                {settled.map((entry) => (
                  <option key={entry.id} value={entry.id}>
                    {t('workbenchTab', { Name: entry.name })}
                  </option>
                ))}
              </Select>
            )}
            <button onClick={() => changePane((edit) => edit.closeTab(tab.id))}>{t('workbenchCloseTab')}</button>
            <button onClick={() => changePane((edit) => edit.closeSpace(space.id))}>{t('workbenchCloseSpace')}</button>
          </div>
        </details>
      </div>
      <div className="workbench-body">
        <div className="panes">
          <Split
            node={tab.root}
            path={[]}
            api={api}
            t={t}
            report={report}
            tab={tab}
            change={changePane}
            selected={selected}
            primary={primary}
            conversation={conversation}
            items={attention.items}
            jump={jump}
            seen={attention.seeAll}
          />
        </div>
        {urgent.length > 0 && !Array.from(tab.views.values()).some((view) => view.kind === 'attention') && (
          <aside className="attention-sidebar" aria-label={t('attentionTitle')}>
            <h2>{t('attentionTitle')}</h2>
            <AttentionList items={urgent} api={api} t={t} jump={jump} seen={attention.seeAll} />
          </aside>
        )}
      </div>
      {attention.notice && attention.notice.Subject.SessionId !== selected && (
        <aside className={`notice priority-${priority(attention.notice.Kind)}`} role="status">
          <button className="link" onClick={() => jump(attention.notice!)}>
            {mark(attention.notice.Kind)} {t('attentionKind', { Kind: attention.notice.Kind })}
            {attention.notice.Subject.SessionId && <code>{attention.notice.Subject.SessionId.slice(0, 8)}</code>}
          </button>
          {attention.waiting > 0 && <small>+{attention.waiting}</small>}
          <button aria-label={t('dismiss')} onClick={attention.dismiss}>
            ✕
          </button>
        </aside>
      )}
    </div>
  );
}
