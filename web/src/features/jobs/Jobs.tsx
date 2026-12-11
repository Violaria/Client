import { useEffect, useId } from 'react';
import { ExecutionGraph } from './ExecutionGraph.tsx';
import { Artifacts } from '../capabilities/Artifacts.tsx';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import type { JobView, ToolDefinition } from '@armillary/protocol';
import { admissionText, stateText } from '../../l10n.ts';
import type { Translate } from '../../l10n.ts';
import { ToolPreviewView, ToolReceiptView } from '../conversation/ToolEffect.tsx';
import { Wait } from './Wait.tsx';
import { useJobs } from './useJobs.ts';
import { Activity } from './Activity.tsx';
import { Orchestration, StepOrchestration } from './Orchestration.tsx';
import { nodeArtifacts } from './activity.ts';
import { TerminalPanel } from '../terminalJob/TerminalPanel.tsx';
import { toast } from '../../app/Toast.tsx';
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
            <code>{step.StepPath ?? step.NodeId}</code> · {t('workflowAttempt')} {step.Attempt} ·{' '}
            {stateText(t, step.State)}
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
export function Jobs({
  api,
  session,
  revision,
  tools,
  t,
  report,
  initialJob,
  standalone = false,
  fixedJob = false,
}: Shared & { revision: number; initialJob?: string; standalone?: boolean; fixedJob?: boolean }) {
  const jobs = useJobs(api, session, revision, report, initialJob, standalone, fixedJob);
  useEffect(() => {
    if (jobs.notice)
      toast(t('jobNoticeAccepted'), 'good', {
        detail: (
          <span>
            <code>{jobs.notice.Id}</code> · {stateText(t, jobs.notice.State)}
          </span>
        ),
      });
  }, [jobs.notice]);
  return (
    <section className="jobs-panel" aria-label={t('jobs')}>
      {!standalone && (
        <button aria-expanded={jobs.open} onClick={() => jobs.setOpen(!jobs.open)}>
          {t('jobs')}
        </button>
      )}
      {jobs.open && (
        <div className="jobs-content">
          {!fixedJob && (
            <div>
              <h2>{t('jobs')}</h2>
              <div className="job-list index-list">
                {jobs.list.Items.length === 0 && <p>{t('jobEmpty')}</p>}
                {jobs.list.Items.map((job) => (
                  <button
                    key={job.Id}
                    aria-current={jobs.selected === job.Id || undefined}
                    onClick={() => jobs.select(job.Id)}
                  >
                    <code>{job.Id.slice(0, 8)}</code>
                    <span>{job.Kind}</span>
                    <span>{stateText(t, job.State)}</span>
                    {admissionText(t, job) && <span className="job-admission">{admissionText(t, job)}</span>}
                  </button>
                ))}
              </div>
              <div className="actions">
                <button onClick={jobs.latest}>{t('jobPrevious')}</button>
                <button onClick={jobs.older} disabled={!jobs.list.NextCursor}>
                  {t('jobMore')}
                </button>
              </div>
            </div>
          )}
          {jobs.selected && (
            <div className="job-detail" aria-label={t('job')}>
              {!jobs.job ? (
                <p>{t('loading')}</p>
              ) : (
                <>
                  <h3>{t('job')}</h3>
                  <p>
                    {t('jobId')}: <code>{jobs.job.Summary.Id}</code>
                  </p>
                  <p>
                    {stateText(t, jobs.job.Summary.State)} · {jobs.job.Summary.Kind}
                  </p>
                  {admissionText(t, jobs.job.Summary) && <p role="status">{admissionText(t, jobs.job.Summary)}</p>}
                  <p>
                    {t('jobParentRun')}: <code>{jobs.job.Summary.RunId}</code>
                  </p>
                  {supports(api, 'JobNotices') &&
                    api.holds('Sessions:Write') &&
                    ['Completed', 'Failed', 'Interrupted', 'Cancelled'].includes(jobs.job.Summary.State) && (
                      <button disabled={jobs.busy} onClick={() => void jobs.enqueueNotice()}>
                        {t('jobNotice')}
                      </button>
                    )}
                  {api.holds('Sessions:Write') && ['Queued', 'Running', 'Waiting'].includes(jobs.job.Summary.State) && (
                    <button disabled={jobs.busy || jobs.job.Summary.CancelRequested} onClick={() => void jobs.cancel()}>
                      {t('cancelJob')}
                    </button>
                  )}
                  {api.holds('Sessions:Write') &&
                    jobs.job.Summary.Kind === 'Escapement' &&
                    ['Failed', 'Interrupted'].includes(jobs.job.Summary.State) &&
                    !jobs.job.Summary.CancelRequested && (
                      <button disabled={jobs.busy} onClick={() => void jobs.resume()}>
                        {t('resumeWorkflow')}
                      </button>
                    )}
                  {jobs.job.Summary.Kind === 'Terminal' && supports(api, 'TerminalJobs') && (
                    <TerminalPanel
                      key={`${session}:${jobs.selected}`}
                      api={api}
                      session={session}
                      job={jobs.selected}
                      t={t}
                    />
                  )}
                  <Orchestration job={jobs.job} t={t} />
                  {!!jobs.job.WorkflowWaits?.length && (
                    <section aria-label={t('workflowWaits')}>
                      <h4>{t('workflowWaits')}</h4>
                      {jobs.job.WorkflowWaits.map((wait) => (
                        <Wait
                          key={`${jobs.selected}:${wait.StepPath}`}
                          api={api}
                          session={session}
                          job={jobs.selected}
                          wait={wait}
                          canSignal={
                            api.holds('Sessions:Write') &&
                            supports(api, 'WorkflowWaits') &&
                            ['Waiting', 'Running'].includes(jobs.job!.Summary.State) &&
                            !jobs.job!.Summary.CancelRequested
                          }
                          t={t}
                          refresh={jobs.refresh}
                          report={report}
                        />
                      ))}
                    </section>
                  )}
                  {jobs.job.Summary.Kind === 'Escapement' && (
                    <WorkflowSteps
                      api={api}
                      session={session}
                      tools={tools}
                      t={t}
                      report={report}
                      job={jobs.job}
                      steps={jobs.job.WorkflowSteps ?? []}
                      selected={jobs.selected}
                    />
                  )}
                  <details>
                    <summary>{t('jobPreview')}</summary>
                    <ToolPreviewView preview={jobs.job.Preview} t={t} />
                  </details>
                  <h4>{t('jobOutput')}</h4>
                  <p>
                    {t('jobOutputCursor')}: {jobs.page?.NextCursor ?? '0'}
                    {jobs.page && (jobs.page.Truncated || !jobs.page.Complete) ? ` · ${t('jobOutputIncomplete')}` : ''}
                  </p>
                  <pre className="job-output" aria-label={t('jobOutput')}>
                    {jobs.chunks.map((chunk) => (
                      <span key={chunk.Sequence} className={chunk.Stream}>
                        [{chunk.Stream}] {chunk.Text}
                      </span>
                    ))}
                  </pre>
                  <h4>{t('jobResult')}</h4>
                  {jobs.job.Outcome ? (
                    <>
                      {jobs.job.Outcome.Receipt ? (
                        <ToolReceiptView
                          receipt={jobs.job.Outcome.Receipt}
                          content={jobs.job.Outcome.Content}
                          t={t}
                          api={api}
                          session={session}
                          report={report}
                        />
                      ) : (
                        <pre>{JSON.stringify(jobs.job.Outcome.Content, null, 2)}</pre>
                      )}
                    </>
                  ) : (
                    <p>{t('jobPendingResult')}</p>
                  )}
                  {jobs.job.Outcome && (
                    <Artifacts api={api} session={session} items={jobs.job.Outcome.Artifacts} t={t} report={report} />
                  )}
                  {jobs.job.Error && (
                    <details>
                      <summary>{t('details')}</summary>
                      <pre>{JSON.stringify(jobs.job.Error, null, 2)}</pre>
                    </details>
                  )}
                  {jobs.job.Note && (
                    <p>
                      {t('jobReconcileNote')}: {jobs.job.Note}
                    </p>
                  )}
                  {api.holds('Sessions:Write') &&
                    jobs.job.Summary.State === 'ReconcileRequired' &&
                    jobs.job.Summary.Kind !== 'Escapement' && <Reconciliation t={t} jobs={jobs} />}
                </>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
