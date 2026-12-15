import { useEffect, useState } from 'react';
import type { AgentExecution, AgentView, SessionSnapshot } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import { ToolPreviewView } from '../conversation/ToolEffect.tsx';
import { MessageView } from '../conversation/Views.tsx';
import { Markdown } from '../conversation/Markdown.tsx';
import { tokenLabel } from '../conversation/compactionWindow.ts';
import type { Page } from '../inspector/page.ts';
import {
  Fact,
  Fold,
  FormDialog,
  Group,
  Identifier,
  Meter,
  OpenRow,
  Segments,
  StateDot,
  StateTag,
} from '../inspector/parts.tsx';
import { useAgents } from './useAgents.ts';
import { HookRequest } from '../hooks/Hooks.tsx';
import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

/** Longest input the page accepts for an Agent. */
const INPUT_LENGTH = 65536;
/** Longest investigation note the page accepts. */
const NOTE_LENGTH = 4096;
type Controller = ReturnType<typeof useAgents>;
/** What every part of the panel reads: the translator, the controller, and whether reading or changing is held back. */
interface Shared {
  t: Translate;
  agents: Controller;
  disabled: boolean;
  blocked: boolean;
}
interface Props {
  api: Api;
  session: string;
  revision: string;
  snapshot: SessionSnapshot;
  t: Translate;
  report: (error: unknown) => void;
  closed: boolean;
}
const agentName = ({ Identity: identity }: AgentView) => identity.Name ?? identity.Alias;

/** What one execution has used, and what it came to. */
function Execution({ value, t }: { value: AgentExecution; t: Translate }) {
  const charged = value.Usage.OwnTokens + value.Usage.ReservedTokens + value.Usage.DelegatedTokens;
  return (
    <div className="agent-execution">
      {value.Error && (
        <p className="info-error" role="status">
          {t('agentError')} <code>{value.Error.Code}</code>
        </p>
      )}
      <Group>
        <Meter
          label={t('agentTokens')}
          used={charged}
          limit={value.Budget.MaxOutputTokens}
          text={`${tokenLabel(charged)} / ${tokenLabel(value.Budget.MaxOutputTokens)}`}
        />
        <Meter
          label={t('agentTurns')}
          used={value.Usage.Turns}
          limit={value.Budget.MaxTurns}
          text={`${value.Usage.Turns} / ${value.Budget.MaxTurns}`}
        />
        <Fact label={t('agentMode')}>{t(value.Mode === 'Foreground' ? 'agentForeground' : 'agentBackground')}</Fact>
        <Fact label={t('agentDeadline')}>{formatDate(value.DeadlineAt)}</Fact>
        {value.Compaction && (
          <Fact label={t('agentCompaction')}>
            {tokenLabel(value.Compaction.Before.InputTokens)} → {tokenLabel(value.Compaction.After.InputTokens)}
          </Fact>
        )}
      </Group>
      {value.ResultText !== undefined && (
        <section>
          <h4>{t('agentResult')}</h4>
          <Markdown text={value.ResultText} />
        </section>
      )}
    </div>
  );
}

/** The fields that start a new Agent. */
function StartForm({ t, agents, blocked, done }: Shared & { done: () => void }) {
  const definition = agents.definitions[agents.draft.alias]?.Definition;
  return (
    <form
      className="agent-form"
      onSubmit={(event) => {
        event.preventDefault();
        void agents.submit('start').then((started) => started && done());
      }}
    >
      <label>
        {t('agentDefinition')}
        <Select
          value={agents.draft.alias}
          disabled={blocked}
          onChange={(event) => {
            const alias = event.target.value,
              chosen = agents.definitions[alias]?.Definition;
            agents.edit({
              ...agents.draft,
              alias,
              budget: chosen ? structuredClone(chosen.Budget) : agents.draft.budget,
            });
          }}
        >
          {agents.aliases.map((alias) => (
            <option key={alias} value={alias}>
              {alias}
            </option>
          ))}
        </Select>
      </label>
      <label>
        {t('inspectTask')}
        <textarea
          required
          autoFocus
          maxLength={INPUT_LENGTH}
          rows={5}
          disabled={blocked}
          value={agents.draft.input}
          onChange={(event) => agents.edit({ ...agents.draft, input: event.target.value })}
        />
      </label>
      <Segments
        label={t('agentContext')}
        items={[
          ['Empty', t('agentEmpty')],
          ['Fork', t('agentFork')],
        ]}
        value={agents.draft.contextMode}
        choose={(contextMode) => agents.edit({ ...agents.draft, contextMode })}
      />
      <Fold label={t('inspectMore')}>
        <div className="agent-budget">
          <Segments
            label={t('agentMode')}
            items={[
              ['Background', t('agentBackground')],
              ['Foreground', t('agentForeground')],
            ]}
            value={agents.draft.mode}
            choose={(mode) => agents.edit({ ...agents.draft, mode })}
          />
          {(
            [
              ['MaxTurns', 'agentTurns'],
              ['MaxOutputTokens', 'agentTokens'],
              ['MaxTokensPerTurn', 'agentPerTurn'],
              ['TimeoutSeconds', 'agentTimeout'],
            ] as const
          ).map(([key, label]) => (
            <label key={key}>
              {t(label)}
              <input
                type="number"
                required
                min={1}
                max={definition?.Budget[key]}
                value={agents.draft.budget[key]}
                onChange={(event) =>
                  agents.edit({
                    ...agents.draft,
                    budget: { ...agents.draft.budget, [key]: Number(event.target.value) },
                  })
                }
              />
            </label>
          ))}
        </div>
      </Fold>
      <div className="actions">
        <button type="submit" className="primary" disabled={blocked || !agents.draft.input.trim()}>
          {t('inspectStart')}
        </button>
      </div>
    </form>
  );
}

/** The activities of the selected execution with their approvals and investigations. */
function Activities({
  t,
  agents,
  disabled,
  blocked,
  activity,
}: Shared & { activity: NonNullable<Controller['activity']> }) {
  return (
    <div className="agent-activities">
      {activity.Items.map((item) => {
        const entry = agents.investigation[item.Id] ?? { note: '', result: '' };
        return (
          <details key={item.Sequence} open={item.Approval?.Status === 'Pending' || !!item.ReconciliationRequired}>
            <summary>
              <span>{t(item.Kind === 'Model' ? 'activityModel' : 'activityTool')}</span>
              <StateTag state={item.State} t={t} />
            </summary>
            <p>
              {t('activityReserved')}: {item.ReservedTokens ?? '—'} · {t('activityUsed')}: {item.OutputTokens ?? '—'}
            </p>
            {item.Preview && <ToolPreviewView preview={item.Preview} t={t} />}
            <pre>{JSON.stringify(item.Request, null, 2)}</pre>
            <HookRequest notice={item.Approval?.Hook} t={t} />
            {item.Approval?.Judgment && <p>{t('approvalJudgment', { Reason: item.Approval.Judgment })}</p>}
            {item.Approval?.Status === 'Pending' && (
              <div className="actions">
                <button
                  className="primary"
                  disabled={blocked}
                  onClick={() => void agents.decide(item.Approval!, 'Approve')}
                >
                  {t('allow')}
                </button>
                <button disabled={blocked} onClick={() => void agents.decide(item.Approval!, 'Deny')}>
                  {t('deny')}
                </button>
              </div>
            )}
            <pre>{JSON.stringify(item.Result ?? null, null, 2)}</pre>
            {item.ReconciliationNote && (
              <p>
                {t('agentReconcileNote')}: {item.ReconciliationNote}
              </p>
            )}
            {item.ReconciliationRequired && (
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  void agents.reconcile(item);
                }}
              >
                <label>
                  {t('agentReconcileNote')}
                  <textarea
                    required
                    maxLength={NOTE_LENGTH}
                    value={entry.note}
                    onChange={(event) => agents.editInvestigation(item.Id, event.target.value, entry.result)}
                  />
                </label>
                <label>
                  {t('workflowReconcileResult')}
                  <textarea
                    required
                    value={entry.result}
                    onChange={(event) => agents.editInvestigation(item.Id, entry.note, event.target.value)}
                  />
                </label>
                <button disabled={disabled || !!agents.pending || !entry.note.trim() || !entry.result.trim()}>
                  {t('agentReconcile')}
                </button>
              </form>
            )}
          </details>
        );
      })}
      {!activity.Complete && (
        <button disabled={disabled} onClick={() => void agents.page('activities', activity.NextCursor)}>
          {t('jobMore')}
        </button>
      )}
    </div>
  );
}

type View = 'result' | 'activities' | 'transcript' | 'inbox' | 'executions';

/** The selected Agent: how its execution stands, what it did and said, and a message to it. */
function SelectedAgent({
  api,
  session,
  snapshot,
  report,
  t,
  agents,
  disabled,
  blocked,
  selected,
}: Shared & Pick<Props, 'api' | 'session' | 'snapshot' | 'report'> & { selected: AgentView }) {
  const { execution } = agents;
  const [view, setView] = useState<View>('result');
  const ended = !!selected.Execution && ['Completed', 'Failed', 'Cancelled'].includes(selected.Execution.State);
  const views: Array<readonly [View, string]> = [
    ['result', t('inspectOverview')],
    ...(execution
      ? ([
          ['activities', t('inspectActivity')],
          ['transcript', t('groupConversation')],
        ] as const)
      : []),
    ['inbox', t('agentInbox')],
    ['executions', t('inspectHistory')],
  ];
  function show(next: View) {
    setView(next);
    if (next !== 'result') void agents.page(next);
  }
  const more = (page: { Complete: boolean; NextCursor: string }, kind: Exclude<View, 'result'>) =>
    !page.Complete && (
      <button disabled={disabled} onClick={() => void agents.page(kind, page.NextCursor)}>
        {t('jobMore')}
      </button>
    );
  return (
    <section className="agent-detail" aria-label={agentName(selected)}>
      <div className="detail-head">
        {execution && <StateTag state={execution.State} t={t} />}
        <small>
          {selected.Identity.Definition.Id}@{selected.Identity.Definition.Revision}
        </small>
        <span className="detail-actions">
          {execution?.State === 'Interrupted' && (
            <button
              disabled={blocked}
              onClick={() =>
                void agents.mutate({ operation: 'recover', agent: selected.Identity.Id, execution: execution.Id })
              }
            >
              {t('inspectResume')}
            </button>
          )}
          {!ended && (
            <button
              className="danger"
              disabled={blocked}
              onClick={() => void agents.mutate({ operation: 'stop', agent: selected.Identity.Id })}
            >
              {t('inspectStop')}
            </button>
          )}
        </span>
      </div>
      <Segments label={t('snapshotScope')} items={views} value={view} choose={show} />
      {view === 'result' && execution && <Execution value={execution} t={t} />}
      {view === 'result' && (
        <Fold label={t('details')}>
          <Group>
            <Fact label={t('agentId')}>
              <Identifier value={selected.Identity.Id} t={t} />
            </Fact>
            {selected.Identity.ParentAgentId && (
              <Fact label={t('agentParent')}>
                <Identifier value={selected.Identity.ParentAgentId} t={t} />
              </Fact>
            )}
            {execution && (
              <Fact label={t('agentExecution')}>
                <Identifier value={execution.Id} t={t} />
              </Fact>
            )}
          </Group>
        </Fold>
      )}
      {view === 'executions' && agents.executions && (
        <Group>
          {agents.executions.Items.map((entry) => (
            <OpenRow
              key={entry.Id}
              title={formatDate(entry.CreatedAt)}
              end={<StateDot state={entry.State} t={t} />}
              open={() => {
                agents.chooseExecution(entry);
                setView('result');
              }}
            />
          ))}
          {more(agents.executions, 'executions')}
        </Group>
      )}
      {view === 'inbox' && agents.inbox && (
        <div className="agent-inbox">
          {agents.inbox.Items.length === 0 && <Vacant icon="send" label={t('inputEmpty')} />}
          {agents.inbox.Items.map((message) => (
            <article key={message.Id}>
              <div className="part-head">
                <small>{formatDate(message.CreatedAt)}</small>
                <StateTag state={message.State} t={t} />
              </div>
              <p>{message.Input}</p>
            </article>
          ))}
          {more(agents.inbox, 'inbox')}
        </div>
      )}
      {view === 'activities' && agents.activity && (
        <Activities t={t} agents={agents} disabled={disabled} blocked={blocked} activity={agents.activity} />
      )}
      {view === 'transcript' && agents.transcript && (
        <div className="agent-transcript">
          {agents.transcript.Items.map((message) => (
            <MessageView
              key={message.Id}
              message={message}
              tools={snapshot.ToolDefinitions}
              t={t}
              api={api}
              session={session}
              report={report}
            />
          ))}
          {more(agents.transcript, 'transcript')}
        </div>
      )}
      <form
        className="agent-message"
        onSubmit={(event) => {
          event.preventDefault();
          void agents.submit(ended ? 'continue' : 'send');
        }}
      >
        <textarea
          rows={2}
          aria-label={t('agentNewInput')}
          placeholder={t('agentNewInput')}
          maxLength={INPUT_LENGTH}
          disabled={blocked}
          value={agents.draft.input}
          onChange={(event) => agents.edit({ ...agents.draft, input: event.target.value })}
        />
        <button
          className="icon-button primary"
          aria-label={t(ended ? 'agentContinue' : 'agentSend')}
          title={t(ended ? 'agentContinue' : 'agentSend')}
          disabled={blocked || !agents.draft.input.trim()}
        >
          <Icon name="send" />
        </button>
      </form>
    </section>
  );
}

/** A change of an Agent that the Host has not confirmed. */
function Unconfirmed({ t, agents, disabled }: Shared) {
  if (!agents.pending || agents.busy) return null;
  return (
    <div className="info-notice" role="status">
      <span>{t('agentPending')}</span>
      <button disabled={disabled} onClick={() => void agents.retry()}>
        {t('agentRetry')}
      </button>
    </div>
  );
}

/** The Agents of a Session, or the one that is open; and the dialog that starts one. */
export function Agents({
  page,
  open,
  adding,
  added,
  ...props
}: Props & { page?: Page; open: (page: Page) => void; adding: boolean; added: () => void }) {
  const { api, session, revision, snapshot, t, report, closed } = props;
  const agents = useAgents(api, session, revision, snapshot, report);
  const disabled = agents.busy || !agents.ready;
  const blocked = disabled || closed || !!agents.pending;
  const { selected, items } = agents;
  const shared: Shared = { t, agents, disabled, blocked };
  const shown = page?.kind === 'agent' ? page.id : undefined;
  useEffect(() => {
    const view = items.find((item) => item.Identity.Id === shown);
    if (!view || view.Identity.Id === selected?.Identity.Id) return;
    agents.select(view);
    // The next execution of the Agent takes the budget of its own definition.
    const alias = view.Identity.Alias,
      own = agents.definitions[alias]?.Definition;
    if (own && agents.draft.alias !== alias)
      agents.edit({ ...agents.draft, alias, budget: structuredClone(own.Budget) });
  }, [shown, items, agents.busy]);
  return (
    <section className="agents-panel">
      {adding && (
        <FormDialog label={t('agentStart')} close={added}>
          <Unconfirmed {...shared} />
          <StartForm {...shared} done={added} />
        </FormDialog>
      )}
      {shown !== undefined && selected?.Identity.Id === shown && (
        <>
          <Unconfirmed {...shared} />
          <SelectedAgent
            key={shown}
            {...shared}
            api={api}
            session={session}
            snapshot={snapshot}
            report={report}
            selected={selected}
          />
        </>
      )}
      {!page && (items.length > 0 || (agents.pending && !agents.busy)) && (
        <Group label={t('agents')}>
          <Unconfirmed {...shared} />
          {items.map((view) => (
            <OpenRow
              key={view.Identity.Id}
              icon="agent"
              title={agentName(view)}
              end={
                view.Execution && (
                  <>
                    <span className="info-count" title={usageText(view.Execution, t)}>
                      {view.Execution.Usage.Turns}/{view.Execution.Budget.MaxTurns}
                    </span>
                    <StateDot state={view.Execution.State} t={t} />
                  </>
                )
              }
              data-agent-id={view.Identity.Id}
              open={() => open({ kind: 'agent', id: view.Identity.Id, title: agentName(view) })}
            />
          ))}
        </Group>
      )}
    </section>
  );
}
function usageText({ Usage: usage, Budget: budget }: AgentExecution, t: Translate) {
  return t('inspectTurns', { Turns: String(usage.Turns), Limit: String(budget.MaxTurns) });
}
