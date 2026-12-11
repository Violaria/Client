import type { JobView, WorkflowStepRun } from '@armillary/protocol';
import { formatDate, stateText, type Translate } from '../../l10n.ts';

export function Orchestration({ job, t }: { job: JobView; t: Translate }) {
  const budget = job.WorkflowBudget;
  return (
    <>
      {budget && (
        <section aria-label={t('workflowBudget')}>
          <h4>{t('workflowBudget')}</h4>
          <p>
            {t('workflowBudgetTurns')}: {budget.Turns} / {budget.MaxTurns}
          </p>
          <p>
            {t('workflowBudgetTokens')}: {budget.ChargedTokens} / {budget.MaxOutputTokens}
          </p>
        </section>
      )}
      {!!job.WorkflowIterations?.length && (
        <section aria-label={t('workflowIterations')}>
          <h4>{t('workflowIterations')}</h4>
          {job.WorkflowIterations.map((item) => (
            <details key={`${item.LoopPath}:${item.Iteration}`}>
              <summary>
                <code>{item.LoopPath}</code> · {t('workflowIteration')} {item.Iteration} · {stateText(t, item.State)}
              </summary>
              {item.StateDigest && (
                <p>
                  {t('workflowStateDigest')}: <code>{item.StateDigest}</code>
                </p>
              )}
            </details>
          ))}
        </section>
      )}
    </>
  );
}
export function StepOrchestration({ step, t }: { step: WorkflowStepRun; t: Translate }) {
  const output = step.Output as { Status?: unknown; Iterations?: unknown } | undefined;
  const status = output?.Status;
  const certainty = {
    NotDispatched: 'workflowNotDispatched',
    NotExecuted: 'workflowNotExecuted',
    Failed: 'workflowKnownFailure',
    Unknown: 'workflowUnknownResult',
  } as const;
  return (
    <>
      {step.Iteration !== undefined && (
        <p>
          {t('workflowIteration')}: {step.Iteration} · <code>{step.LoopPath}</code>
        </p>
      )}
      {(status === 'Completed' || status === 'Exhausted') && typeof output?.Iterations === 'number' && (
        <p>
          {t('workflowLoopResult')}: {stateText(t, status)} · {t('workflowIterations')}: {output.Iterations}
        </p>
      )}
      {step.Retry && (
        <section aria-label={t('workflowRetry')}>
          <p>
            {t('workflowRetryReason')}: {step.Retry.Failure.Code} · {step.Retry.Failure.Class}
          </p>
          <p>
            {t('workflowCertainty')}: {t(certainty[step.Retry.Certainty])}
          </p>
          <p>
            {t('workflowWakeTime')}: <time>{formatDate(step.Retry.NextEligibleUnixMs)}</time>
          </p>
        </section>
      )}
    </>
  );
}
