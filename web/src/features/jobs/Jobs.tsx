import { useEffect, useId } from 'react';
import { ExecutionGraph } from './ExecutionGraph.tsx';
import { Artifacts } from '../capabilities/Artifacts.tsx';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import type { JobView, ToolDefinition } from '@armillary/protocol';
import { admissionText, formatDate, stateText } from '../../l10n.ts';
import type { Translate } from '../../l10n.ts';
import { ToolPreviewView, ToolReceiptView } from '../conversation/ToolEffect.tsx';
import { Wait } from './Wait.tsx';
import { useJobs } from './useJobs.ts';
import { Activity } from './Activity.tsx';
import { Orchestration, StepOrchestration } from './Orchestration.tsx';
import { nodeArtifacts } from './activity.ts';
import { TerminalPanel } from '../terminalJob/TerminalPanel.tsx';
import { toast } from '../../app/Toast.tsx';
import { Fact, Fold, Group, Identifier, StateTag } from '../inspector/parts.tsx';
interface Shared {
  api: Api;
  session: string;
  tools: readonly ToolDefinition[];
  t: Translate;
  report: (error: unknown) => void;
}
type Controller = ReturnType<typeof useJobs>;

/** Every recorded step of a workflow Job with its input, output, artifacts and nested activity. */
function WorkflowSteps({
  api,
  session,
  tools,
  t,
  report,
  job,
  steps,
  selected,
}: Shared & { job: JobView; steps: NonNullable<JobView['WorkflowSteps']>; selected: string }) {
  const prefix = useId();
  const target = (path: string, attempt: number) => JSON.stringify([prefix, path, attempt]);
  return (
    <section aria-label={t('workflowSteps')}>
      <ExecutionGraph
        job={job}
        t={t}
        show={(path, attempt) => {
          const details = document.getElementById(target(path, attempt));
          if (details instanceof HTMLDetailsElement) {
            details.open = true;
            details.querySelector('summary')?.focus();
          }
        }}
      />
      <h4>{t('workflowSteps')}</h4>
      {steps.map((step) => (
        <details
          key={target(step.StepPath ?? step.NodeId, step.Attempt)}
          id={target(step.StepPath ?? step.NodeId, step.Attempt)}
        >
          <summary>
            <code>{step.StepPath ?? step.NodeId}</code>
            <small>
              {t('workflowAttempt')} {step.Attempt}
            </small>
            <StateTag state={step.State} t={t} />
          </summary>
          <StepOrchestration step={step} t={t} />
          <h5>{t('workflowInput')}</h5>
          <pre>{JSON.stringify(step.Input, null, 2)}</pre>
          <h5>{t('workflowOutput')}</h5>
          <pre>{JSON.stringify(step.Output ?? null, null, 2)}</pre>
          {step.Error && <pre>{JSON.stringify(step.Error, null, 2)}</pre>}
          <Artifacts api={api} session={session} items={nodeArtifacts(step.Output, session)} t={t} report={report} />
          {supports(api, 'WorkflowAgents') && (
            <Activity
              key={`${selected}:${step.StepPath ?? step.NodeId}`}
              api={api}
              session={session}
              job={selected}
              path={step.StepPath ?? step.NodeId}
              canReconcile={api.holds('Sessions:Write') && job.Summary.State === 'ReconcileRequired'}
              tools={tools}
              t={t}
              report={report}
            />
          )}
        </details>
      ))}
    </section>
  );
}
/** Records the outcome an operator confirmed for a Job whose effect is unknown. */
function Reconciliation({ t, jobs }: { t: Translate; jobs: Controller }) {
  return (
    <form
      className="job-reconcile"
      onSubmit={(event) => {
        event.preventDefault();
        void jobs.reconcile();
      }}
    >
      <label>
        {t('jobReconcileNote')}
        <textarea value={jobs.note} onChange={(event) => jobs.setNote(event.target.value)} maxLength={4096} required />
      </label>
      <label>
        {t('jobReconcileOutcome')}
        <textarea
          value={jobs.outcome}
          onChange={(event) => jobs.setOutcome(event.target.value)}
          placeholder={'{"content":{},"isError":false,"artifacts":[]}'}
          required
        />
      </label>
      <button disabled={jobs.busy || !jobs.note.trim() || !jobs.outcome.trim()}>{t('reconcileJob')}</button>
    </form>
  );
}
const ENDED = ['Completed', 'Failed', 'Interrupted', 'Cancelled'];
const GOING = ['Queued', 'Running', 'Waiting'];

/** One Job: its state and commands, what it printed and what came of it. */
export function JobDetail({ api, session, tools, t, report, jobs }: Shared & { jobs: Controller }) {
  const { job } = jobs;
  useEffect(() => {
    if (jobs.notice) toast(t('jobNoticeAccepted'), 'good', { detail: <span>{stateText(t, jobs.notice.State)}</span> });
  }, [jobs.notice]);
  if (!job)
    return (
      <p className="late" role="status">
        {t('loading')}
      </p>
    );
  const { Summary: summary } = job;
  const writes = api.holds('Sessions:Write');
  const waiting = admissionText(t, summary);
  const workflow = summary.Kind === 'Escapement';
  const incomplete = jobs.page && (jobs.page.Truncated || !jobs.page.Complete);
  return (
    <div className="job-detail" aria-label={t('job')}>
      <div className="detail-head">
        <StateTag state={summary.State} t={t} />
        <small>{formatDate(summary.CreatedAt)}</small>
        <span className="detail-actions">
          {supports(api, 'JobNotices') && writes && ENDED.includes(summary.State) && (
            <button disabled={jobs.busy} onClick={() => void jobs.enqueueNotice()}>
              {t('jobNotice')}
            </button>
          )}
          {writes && workflow && ['Failed', 'Interrupted'].includes(summary.State) && !summary.CancelRequested && (
            <button disabled={jobs.busy} onClick={() => void jobs.resume()}>
              {t('inspectResume')}
            </button>
          )}
          {writes && GOING.includes(summary.State) && (
            <button
              className="job-cancel danger"
              disabled={jobs.busy || summary.CancelRequested}
              onClick={() => void jobs.cancel()}
            >
              {t('cancelJob')}
            </button>
          )}
        </span>
      </div>
      {waiting && <p role="status">{waiting}</p>}
      {job.Error && (
        <p className="info-error" role="alert">
          <code>{job.Error.Code}</code> {job.Error.Message}
        </p>
      )}
      {writes && summary.State === 'ReconcileRequired' && !workflow && <Reconciliation t={t} jobs={jobs} />}
      {summary.Kind === 'Terminal' && supports(api, 'TerminalJobs') && (
        <TerminalPanel key={`${session}:${jobs.selected}`} api={api} session={session} job={jobs.selected} t={t} />
      )}
      <Orchestration job={job} t={t} />
      {!!job.WorkflowWaits?.length && (
        <section aria-label={t('workflowWaits')}>
          <h4>{t('workflowWaits')}</h4>
          {job.WorkflowWaits.map((wait) => (
            <Wait
              key={`${jobs.selected}:${wait.StepPath}`}
              api={api}
              session={session}
              job={jobs.selected}
              wait={wait}
              canSignal={
                writes &&
                supports(api, 'WorkflowWaits') &&
                ['Waiting', 'Running'].includes(summary.State) &&
                !summary.CancelRequested
              }
              t={t}
              refresh={jobs.refresh}
              report={report}
            />
          ))}
        </section>
      )}
      {workflow && (
        <WorkflowSteps
          api={api}
          session={session}
          tools={tools}
          t={t}
          report={report}
          job={job}
          steps={job.WorkflowSteps ?? []}
          selected={jobs.selected}
        />
      )}
      {(jobs.chunks.length > 0 || incomplete) && (
        <section>
          <h4>
            {t('jobOutput')}
            {incomplete && <small>{t('jobOutputIncomplete')}</small>}
          </h4>
          <pre className="job-output" aria-label={t('jobOutput')}>
            {jobs.chunks.map((chunk) => (
              <span key={chunk.Sequence} className={chunk.Stream}>
                {chunk.Text}
              </span>
            ))}
          </pre>
        </section>
      )}
      {job.Outcome && (
        <section>
          <h4>{t('jobResult')}</h4>
          {job.Outcome.Receipt ? (
            <ToolReceiptView
              receipt={job.Outcome.Receipt}
              content={job.Outcome.Content}
              t={t}
              api={api}
              session={session}
              report={report}
            />
          ) : (
            <pre>{resultText(job.Outcome.Content)}</pre>
          )}
          <Artifacts api={api} session={session} items={job.Outcome.Artifacts} t={t} report={report} />
        </section>
      )}
      {job.Note && (
        <p>
          {t('jobReconcileNote')}: {job.Note}
        </p>
      )}
      <Fold label={t('details')}>
        <Group>
          <Fact label={t('jobKind')}>{summary.Kind}</Fact>
          <Fact label={t('jobId')}>
            <Identifier value={summary.Id} t={t} />
          </Fact>
          <Fact label={t('jobParentRun')}>
            <Identifier value={summary.RunId} t={t} />
          </Fact>
          <Fact label={t('columnUpdated')}>{formatDate(summary.UpdatedAt)}</Fact>
        </Group>
        <ToolPreviewView preview={job.Preview} t={t} />
      </Fold>
    </div>
  );
}
function resultText(content: unknown) {
  return typeof content === 'string' ? content : JSON.stringify(content, null, 2);
}

/** One Job on a page of its own. */
export function Jobs({ revision, job, ...shared }: Shared & { revision: number; job: string }) {
  const jobs = useJobs(shared.api, shared.session, revision, shared.report, { job });
  return <JobDetail {...shared} jobs={jobs} />;
}
