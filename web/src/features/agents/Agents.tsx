import type { AgentExecution, AgentView, SessionSnapshot } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, stateText, type Translate } from '../../l10n.ts';
import { ToolPreviewView } from '../conversation/ToolEffect.tsx';
import { MessageView } from '../conversation/Views.tsx';
import { useAgents } from './useAgents.ts';
import { HookRequest } from '../hooks/Hooks.tsx';
import { Select } from '../../app/Select.tsx';
function Execution({ value, t }: { value: AgentExecution; t: Translate }) {
  const charged = value.usage.ownTokens + value.usage.reservedTokens + value.usage.delegatedTokens;
  return (
    <div className="agent-execution">
      <p>
        {t('agentExecution')}: <code>{value.id}</code> · {stateText(t, value.state)}
      </p>
      <p>
        {t('agentParent')}:{' '}
        <code>
          {value.origin.kind === 'run' && 'runId' in value.origin
            ? value.origin.runId
            : value.origin.kind === 'execution' && 'executionId' in value.origin
              ? value.origin.executionId
              : 'Host'}
        </code>
      </p>
      <p>
        {t('agentMode')}: {t(value.mode === 'foreground' ? 'agentForeground' : 'agentBackground')}
      </p>
      <p>
        {t('agentBudget')}: {charged} / {value.budget.maxOutputTokens} · {t('agentTurns')}: {value.usage.turns} /{' '}
        {value.budget.maxTurns}
      </p>
      <p>
        {t('agentDeadline')}: {formatDate(value.deadlineAt)}
      </p>
      {value.compaction && (
        <p>
          {t('agentCompaction')}:{' '}
          {t('compactDetail', {
            before: String(value.compaction.before.inputTokens),
            after: String(value.compaction.after.inputTokens),
            retained: String(value.compaction.retainedMessages),
          })}
        </p>
      )}
      {value.resultText !== undefined && (
        <details open>
          <summary>{t('agentResult')}</summary>
          <pre>{value.resultText}</pre>
        </details>
      )}
      {value.error && (
        <p role="status">
          {t('agentError')} <code>{value.error.code}</code>
        </p>
      )}
    </div>
  );
}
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

/** The draft of an Agent input: started as a new Agent, sent to the selected one, or continued on it. */
function StartForm({ t, agents, blocked, selected }: Shared & { selected: AgentView | undefined }) {
  const definition = agents.definitions[agents.draft.alias]?.definition;
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void agents.submit('start');
      }}
      className="agent-form"
    >
      <fieldset disabled={blocked}>
        <label>
          {t('agentDefinition')}
          <Select
            value={agents.draft.alias}
            onChange={(event) => {
              const alias = event.target.value,
                chosen = agents.definitions[alias]?.definition;
              agents.edit({
                ...agents.draft,
                alias,
                budget: chosen ? structuredClone(chosen.budget) : agents.draft.budget,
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
          {t('agentNewInput')}
          <textarea
            required
            maxLength={INPUT_LENGTH}
            rows={4}
            value={agents.draft.input}
            onChange={(event) => agents.edit({ ...agents.draft, input: event.target.value })}
          />
        </label>
        <label>
          {t('agentMode')}
          <Select
            value={agents.draft.mode}
            onChange={(event) =>
              agents.edit({ ...agents.draft, mode: event.target.value as 'foreground' | 'background' })
            }
          >
            <option value="background">{t('agentBackground')}</option>
            <option value="foreground">{t('agentForeground')}</option>
          </Select>
        </label>
        <label>
          {t('agentContext')}
          <Select
            value={agents.draft.contextMode}
            onChange={(event) => agents.edit({ ...agents.draft, contextMode: event.target.value as 'empty' | 'fork' })}
          >
            <option value="empty">{t('agentEmpty')}</option>
            <option value="fork">{t('agentFork')}</option>
          </Select>
        </label>
        <div className="agent-budget">
          {(
            [
              ['maxTurns', 'agentTurns'],
              ['maxOutputTokens', 'agentTokens'],
              ['maxTokensPerTurn', 'agentPerTurn'],
              ['timeoutSeconds', 'agentTimeout'],
            ] as const
          ).map(([key, label]) => (
            <label key={key}>
              {t(label)}
              <input
                type="number"
                required
                min={1}
                max={definition?.budget[key]}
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
        <div className="actions">
          <button type="submit">{t('agentStart')}</button>
          {selected && (
            <>
              <button type="button" disabled={!agents.draft.input.trim()} onClick={() => void agents.submit('send')}>
                {t('agentSend')}
              </button>
              <button
                type="button"
                disabled={
                  !agents.draft.input.trim() ||
                  !selected.execution ||
                  !['completed', 'failed', 'cancelled'].includes(selected.execution.state) ||
                  selected.identity.alias !== agents.draft.alias
                }
                onClick={() => void agents.submit('continue')}
              >
                {t('agentContinue')}
              </button>
            </>
          )}
        </div>
      </fieldset>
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
    <div>
      <h4>{t('agentActivities')}</h4>
      {activity.items.map((item) => {
        const entry = agents.investigation[item.id] ?? { note: '', result: '' };
        return (
          <details key={item.sequence} open={item.approval?.status === 'pending' || !!item.reconciliationRequired}>
            <summary>
              {item.sequence} · {t(item.kind === 'model' ? 'activityModel' : 'activityTool')} ·{' '}
              {stateText(t, item.state)}
            </summary>
            <p>
              {t('activityReserved')}: {item.reservedTokens ?? '—'} · {t('activityUsed')}: {item.outputTokens ?? '—'}
            </p>
            {item.preview && <ToolPreviewView preview={item.preview} t={t} />}
            <pre>{JSON.stringify(item.request, null, 2)}</pre>
            <HookRequest notice={item.approval?.hook} t={t} />
            {item.approval?.judgment && <p>{t('approvalJudgment', { reason: item.approval.judgment })}</p>}
            {item.approval?.status === 'pending' && (
              <div className="actions">
                <code>{item.approval.id}</code>
                <button disabled={blocked} onClick={() => void agents.decide(item.approval!, 'approve')}>
                  {t('approve')}
                </button>
                <button disabled={blocked} onClick={() => void agents.decide(item.approval!, 'deny')}>
                  {t('deny')}
                </button>
              </div>
            )}
            <pre>{JSON.stringify(item.result ?? null, null, 2)}</pre>
            {item.reconciliationNote && (
              <p>
                {t('agentReconcileNote')}: {item.reconciliationNote}
              </p>
            )}
            {item.reconciliationRequired && (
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
                    onChange={(event) => agents.editInvestigation(item.id, event.target.value, entry.result)}
                  />
                </label>
                <label>
                  {t('workflowReconcileResult')}
                  <textarea
                    required
                    value={entry.result}
                    onChange={(event) => agents.editInvestigation(item.id, entry.note, event.target.value)}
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
      {!activity.complete && (
        <button disabled={disabled} onClick={() => void agents.page('activities', activity.nextCursor)}>
          {t('jobMore')}
        </button>
      )}
    </div>
  );
}

/** The selected Agent: its commands, executions, inbox, activities and transcript. */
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
  const execution = agents.execution;
  return (
    <section aria-label={t('agentId')}>
      <h3>{selected.identity.name ?? selected.identity.alias}</h3>
      <code>{selected.identity.id}</code>
      <div className="actions">
        <button
          disabled={blocked}
          onClick={() => void agents.mutate({ operation: 'stop', agent: selected.identity.id })}
        >
          {t('agentStop')}
        </button>
        {execution?.state === 'interrupted' && (
          <button
            disabled={blocked}
            onClick={() =>
              void agents.mutate({ operation: 'recover', agent: selected.identity.id, execution: execution.id })
            }
          >
            {t('agentRecover')}
          </button>
        )}
        <button disabled={disabled} onClick={() => void agents.page('executions')}>
          {t('agentExecutions')}
        </button>
        <button disabled={disabled} onClick={() => void agents.page('inbox')}>
          {t('agentInbox')}
        </button>
        {execution && (
          <>
            <button disabled={disabled} onClick={() => void agents.page('activities')}>
              {t('agentActivities')}
            </button>
            <button disabled={disabled} onClick={() => void agents.page('transcript')}>
              {t('agentTranscript')}
            </button>
          </>
        )}
      </div>
      {agents.executions && (
        <div>
          <h4>{t('agentExecutions')}</h4>
          {agents.executions.items.map((entry) => (
            <button
              key={entry.id}
              aria-pressed={execution?.id === entry.id}
              onClick={() => agents.chooseExecution(entry)}
            >
              {entry.id} · {stateText(t, entry.state)}
            </button>
          ))}
          {!agents.executions.complete && (
            <button disabled={disabled} onClick={() => void agents.page('executions', agents.executions!.nextCursor)}>
              {t('jobMore')}
            </button>
          )}
        </div>
      )}
      {execution && <Execution value={execution} t={t} />}
      {agents.inbox && (
        <div>
          <h4>{t('agentInbox')}</h4>
          {agents.inbox.items.map((message) => (
            <details key={message.id}>
              <summary>
                {message.sequence} · {stateText(t, message.state)}
              </summary>
              <p>
                {t('agentParent')}: <code>{JSON.stringify(message.source)}</code>
              </p>
              <pre>{message.input}</pre>
            </details>
          ))}
          {!agents.inbox.complete && (
            <button disabled={disabled} onClick={() => void agents.page('inbox', agents.inbox!.nextCursor)}>
              {t('jobMore')}
            </button>
          )}
        </div>
      )}
      {agents.activity && (
        <Activities t={t} agents={agents} disabled={disabled} blocked={blocked} activity={agents.activity} />
      )}
      {agents.transcript && (
        <div>
          <h4>{t('agentTranscript')}</h4>
          {agents.transcript.items.map((message) => (
            <MessageView
              key={message.id}
              message={message}
              tools={snapshot.toolDefinitions}
              t={t}
              api={api}
              session={session}
              report={report}
            />
          ))}
          {!agents.transcript.complete && (
            <button disabled={disabled} onClick={() => void agents.page('transcript', agents.transcript!.nextCursor)}>
              {t('jobMore')}
            </button>
          )}
        </div>
      )}
    </section>
  );
}

export function Agents({ api, session, revision, snapshot, t, report, closed }: Props) {
  const agents = useAgents(api, session, revision, snapshot, report);
  const disabled = agents.busy || !agents.ready;
  const blocked = disabled || closed || !!agents.pending;
  const selected = agents.selected;
  const shared: Shared = { t, agents, disabled, blocked };
  return (
    <section className="agents-panel">
      <details>
        <summary>
          {t('agents')} · {agents.items.length}
        </summary>
        <button disabled={disabled} onClick={() => void agents.refresh()}>
          {t('refresh')}
        </button>
        {agents.pending && (
          <aside role="status">
            <p>{t('agentPending')}</p>
            <pre>{JSON.stringify(agents.pending.request, null, 2)}</pre>
            <button disabled={disabled} onClick={() => void agents.retry()}>
              {t('agentRetry')}
            </button>
          </aside>
        )}
        {agents.items.length === 0 ? (
          <p>{t('agentEmptyList')}</p>
        ) : (
          <div className="agent-list">
            {agents.items.map((view) => (
              <article key={view.identity.id} data-agent-id={view.identity.id}>
                <button aria-pressed={selected?.identity.id === view.identity.id} onClick={() => agents.select(view)}>
                  {view.identity.name ?? view.identity.alias}
                </button>
                <code>{view.identity.id}</code>
                <p>
                  {t('agentParent')}: <code>{view.identity.parentAgentId ?? '—'}</code> · {t('agentDefinition')}:{' '}
                  {view.identity.definition.id}@{view.identity.definition.revision}
                </p>
                {view.execution && <Execution value={view.execution} t={t} />}
              </article>
            ))}
          </div>
        )}
        {agents.aliases.length > 0 && <StartForm {...shared} selected={selected} />}
        {selected && (
          <SelectedAgent
            {...shared}
            api={api}
            session={session}
            snapshot={snapshot}
            report={report}
            selected={selected}
          />
        )}
      </details>
    </section>
  );
}
