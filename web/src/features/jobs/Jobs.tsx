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
}: Shared & { job: JobView; steps: NonNullable<JobView['workflowSteps']>; selected: string }) {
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
          key={target(step.stepPath ?? step.nodeId, step.attempt)}
          id={target(step.stepPath ?? step.nodeId, step.attempt)}
        >
          <summary>
            <code>{step.stepPath ?? step.nodeId}</code> · {t('workflowAttempt')} {step.attempt} ·{' '}
            {stateText(t, step.state)}
          </summary>
          <StepOrchestration step={step} t={t} />
          <h5>{t('workflowInput')}</h5>
          <pre>{JSON.stringify(step.input, null, 2)}</pre>
          <h5>{t('workflowOutput')}</h5>
          <pre>{JSON.stringify(step.output ?? null, null, 2)}</pre>
          {step.error && <pre>{JSON.stringify(step.error, null, 2)}</pre>}
          <Artifacts api={api} session={session} items={nodeArtifacts(step.output, session)} t={t} report={report} />
          {supports(api, 'workflowAgents') && (
            <Activity
              key={`${selected}:${step.stepPath ?? step.nodeId}`}
              api={api}
              session={session}
              job={selected}
              path={step.stepPath ?? step.nodeId}
              canReconcile={api.holds('sessions:write') && job.summary.state === 'reconcileRequired'}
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
            <code>{jobs.notice.id}</code> · {stateText(t, jobs.notice.state)}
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
                {jobs.list.items.length === 0 && <p>{t('jobEmpty')}</p>}
                {jobs.list.items.map((job) => (
                  <button
                    key={job.id}
                    aria-current={jobs.selected === job.id || undefined}
                    onClick={() => jobs.select(job.id)}
                  >
                    <code>{job.id.slice(0, 8)}</code>
                    <span>{job.kind}</span>
                    <span>{stateText(t, job.state)}</span>
                    {admissionText(t, job) && <span className="job-admission">{admissionText(t, job)}</span>}
                  </button>
                ))}
              </div>
              <div className="actions">
                <button onClick={jobs.latest}>{t('jobPrevious')}</button>
                <button onClick={jobs.older} disabled={!jobs.list.nextCursor}>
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
                    {t('jobId')}: <code>{jobs.job.summary.id}</code>
                  </p>
                  <p>
                    {stateText(t, jobs.job.summary.state)} · {jobs.job.summary.kind}
                  </p>
                  {admissionText(t, jobs.job.summary) && <p role="status">{admissionText(t, jobs.job.summary)}</p>}
                  <p>
                    {t('jobParentRun')}: <code>{jobs.job.summary.runId}</code>
                  </p>
                  {supports(api, 'jobNotices') &&
                    api.holds('sessions:write') &&
                    ['completed', 'failed', 'interrupted', 'cancelled'].includes(jobs.job.summary.state) && (
                      <button disabled={jobs.busy} onClick={() => void jobs.enqueueNotice()}>
                        {t('jobNotice')}
                      </button>
                    )}
                  {api.holds('sessions:write') && ['queued', 'running', 'waiting'].includes(jobs.job.summary.state) && (
                    <button disabled={jobs.busy || jobs.job.summary.cancelRequested} onClick={() => void jobs.cancel()}>
                      {t('cancelJob')}
                    </button>
                  )}
                  {api.holds('sessions:write') &&
                    jobs.job.summary.kind === 'escapement' &&
                    ['failed', 'interrupted'].includes(jobs.job.summary.state) &&
                    !jobs.job.summary.cancelRequested && (
                      <button disabled={jobs.busy} onClick={() => void jobs.resume()}>
                        {t('resumeWorkflow')}
                      </button>
                    )}
                  {jobs.job.summary.kind === 'terminal' && supports(api, 'terminalJobs') && (
                    <TerminalPanel
                      key={`${session}:${jobs.selected}`}
                      api={api}
                      session={session}
                      job={jobs.selected}
                      t={t}
                    />
                  )}
                  <Orchestration job={jobs.job} t={t} />
                  {!!jobs.job.workflowWaits?.length && (
                    <section aria-label={t('workflowWaits')}>
                      <h4>{t('workflowWaits')}</h4>
                      {jobs.job.workflowWaits.map((wait) => (
                        <Wait
                          key={`${jobs.selected}:${wait.stepPath}`}
                          api={api}
                          session={session}
                          job={jobs.selected}
                          wait={wait}
                          canSignal={
                            api.holds('sessions:write') &&
                            supports(api, 'workflowWaits') &&
                            ['waiting', 'running'].includes(jobs.job!.summary.state) &&
                            !jobs.job!.summary.cancelRequested
                          }
                          t={t}
                          refresh={jobs.refresh}
                          report={report}
                        />
                      ))}
                    </section>
                  )}
                  {jobs.job.summary.kind === 'escapement' && (
                    <WorkflowSteps
                      api={api}
                      session={session}
                      tools={tools}
                      t={t}
                      report={report}
                      job={jobs.job}
                      steps={jobs.job.workflowSteps ?? []}
                      selected={jobs.selected}
                    />
                  )}
                  <details>
                    <summary>{t('jobPreview')}</summary>
                    <ToolPreviewView preview={jobs.job.preview} t={t} />
                  </details>
                  <h4>{t('jobOutput')}</h4>
                  <p>
                    {t('jobOutputCursor')}: {jobs.page?.nextCursor ?? '0'}
                    {jobs.page && (jobs.page.truncated || !jobs.page.complete) ? ` · ${t('jobOutputIncomplete')}` : ''}
                  </p>
                  <pre className="job-output" aria-label={t('jobOutput')}>
                    {jobs.chunks.map((chunk) => (
                      <span key={chunk.sequence} className={chunk.stream}>
                        [{chunk.stream}] {chunk.text}
                      </span>
                    ))}
                  </pre>
                  <h4>{t('jobResult')}</h4>
                  {jobs.job.outcome ? (
                    <>
                      {jobs.job.outcome.receipt ? (
                        <ToolReceiptView
                          receipt={jobs.job.outcome.receipt}
                          content={jobs.job.outcome.content}
                          t={t}
                          api={api}
                          session={session}
                          report={report}
                        />
                      ) : (
                        <pre>{JSON.stringify(jobs.job.outcome.content, null, 2)}</pre>
                      )}
                    </>
                  ) : (
                    <p>{t('jobPendingResult')}</p>
                  )}
                  {jobs.job.outcome && (
                    <Artifacts api={api} session={session} items={jobs.job.outcome.artifacts} t={t} report={report} />
                  )}
                  {jobs.job.error && (
                    <details>
                      <summary>{t('details')}</summary>
                      <pre>{JSON.stringify(jobs.job.error, null, 2)}</pre>
                    </details>
                  )}
                  {jobs.job.note && (
                    <p>
                      {t('jobReconcileNote')}: {jobs.job.note}
                    </p>
                  )}
                  {api.holds('sessions:write') &&
                    jobs.job.summary.state === 'reconcileRequired' &&
                    jobs.job.summary.kind !== 'escapement' && <Reconciliation t={t} jobs={jobs} />}
                </>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
