import type { AgentExecution, AgentView, SessionSnapshot } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, stateText, type Translate } from '../../l10n.ts';
import { ToolPreviewView } from '../conversation/ToolEffect.tsx';
import { MessageView } from '../conversation/Views.tsx';
import { useAgents } from './useAgents.ts';
import { HookRequest } from '../hooks/Hooks.tsx';
import { Select } from '../../app/Select.tsx';
function Execution({ value, t }: { value: AgentExecution; t: Translate }) {
  const charged = value.Usage.OwnTokens + value.Usage.ReservedTokens + value.Usage.DelegatedTokens;
  return (
    <div className="agent-execution">
      <p>
        {t('agentExecution')}: <code>{value.Id}</code> · {stateText(t, value.State)}
      </p>
      <p>
        {t('agentParent')}:{' '}
        <code>
          {value.Origin.Kind === 'Run' && 'RunId' in value.Origin
            ? value.Origin.RunId
            : value.Origin.Kind === 'Execution' && 'ExecutionId' in value.Origin
              ? value.Origin.ExecutionId
              : 'Host'}
        </code>
      </p>
      <p>
        {t('agentMode')}: {t(value.Mode === 'Foreground' ? 'agentForeground' : 'agentBackground')}
      </p>
      <p>
        {t('agentBudget')}: {charged} / {value.Budget.MaxOutputTokens} · {t('agentTurns')}: {value.Usage.Turns} /{' '}
        {value.Budget.MaxTurns}
      </p>
      <p>
        {t('agentDeadline')}: {formatDate(value.DeadlineAt)}
      </p>
      {value.Compaction && (
        <p>
          {t('agentCompaction')}:{' '}
          {t('compactDetail', {
            Before: String(value.Compaction.Before.InputTokens),
            After: String(value.Compaction.After.InputTokens),
            Retained: String(value.Compaction.RetainedMessages),
          })}
        </p>
      )}
      {value.ResultText !== undefined && (
        <details open>
          <summary>{t('agentResult')}</summary>
          <pre>{value.ResultText}</pre>
        </details>
      )}
      {value.Error && (
        <p role="status">
          {t('agentError')} <code>{value.Error.Code}</code>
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
  const definition = agents.definitions[agents.draft.alias]?.Definition;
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
              agents.edit({ ...agents.draft, mode: event.target.value as 'Foreground' | 'Background' })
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
            onChange={(event) => agents.edit({ ...agents.draft, contextMode: event.target.value as 'Empty' | 'Fork' })}
          >
            <option value="empty">{t('agentEmpty')}</option>
            <option value="fork">{t('agentFork')}</option>
          </Select>
        </label>
        <div className="agent-budget">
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
                  !selected.Execution ||
                  !['Completed', 'Failed', 'Cancelled'].includes(selected.Execution.State) ||
                  selected.Identity.Alias !== agents.draft.alias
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
      {activity.Items.map((item) => {
        const entry = agents.investigation[item.Id] ?? { note: '', result: '' };
        return (
          <details key={item.Sequence} open={item.Approval?.Status === 'Pending' || !!item.ReconciliationRequired}>
            <summary>
              {item.Sequence} · {t(item.Kind === 'Model' ? 'activityModel' : 'activityTool')} ·{' '}
              {stateText(t, item.State)}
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
                <code>{item.Approval.Id}</code>
                <button disabled={blocked} onClick={() => void agents.decide(item.Approval!, 'Approve')}>
                  {t('approve')}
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
      <h3>{selected.Identity.Name ?? selected.Identity.Alias}</h3>
      <code>{selected.Identity.Id}</code>
      <div className="actions">
        <button
          disabled={blocked}
          onClick={() => void agents.mutate({ operation: 'stop', agent: selected.Identity.Id })}
        >
          {t('agentStop')}
        </button>
        {execution?.State === 'Interrupted' && (
          <button
            disabled={blocked}
            onClick={() =>
              void agents.mutate({ operation: 'recover', agent: selected.Identity.Id, execution: execution.Id })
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
          {agents.executions.Items.map((entry) => (
            <button
              key={entry.Id}
              aria-pressed={execution?.Id === entry.Id}
              onClick={() => agents.chooseExecution(entry)}
            >
              {entry.Id} · {stateText(t, entry.State)}
            </button>
          ))}
          {!agents.executions.Complete && (
            <button disabled={disabled} onClick={() => void agents.page('executions', agents.executions!.NextCursor)}>
              {t('jobMore')}
            </button>
          )}
        </div>
      )}
      {execution && <Execution value={execution} t={t} />}
      {agents.inbox && (
        <div>
          <h4>{t('agentInbox')}</h4>
          {agents.inbox.Items.map((message) => (
            <details key={message.Id}>
              <summary>
                {message.Sequence} · {stateText(t, message.State)}
              </summary>
              <p>
                {t('agentParent')}: <code>{JSON.stringify(message.Source)}</code>
              </p>
              <pre>{message.Input}</pre>
            </details>
          ))}
          {!agents.inbox.Complete && (
            <button disabled={disabled} onClick={() => void agents.page('inbox', agents.inbox!.NextCursor)}>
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
          {!agents.transcript.Complete && (
            <button disabled={disabled} onClick={() => void agents.page('transcript', agents.transcript!.NextCursor)}>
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
              <article key={view.Identity.Id} data-agent-id={view.Identity.Id}>
                <button aria-pressed={selected?.Identity.Id === view.Identity.Id} onClick={() => agents.select(view)}>
                  {view.Identity.Name ?? view.Identity.Alias}
                </button>
                <code>{view.Identity.Id}</code>
                <p>
                  {t('agentParent')}: <code>{view.Identity.ParentAgentId ?? '—'}</code> · {t('agentDefinition')}:{' '}
                  {view.Identity.Definition.Id}@{view.Identity.Definition.Revision}
                </p>
                {view.Execution && <Execution value={view.Execution} t={t} />}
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
