import type { JobView, WorkflowStepRun } from '@armillary/protocol';
import { formatDate, stateText, type Translate } from '../../l10n.ts';

export function Orchestration({ job, t }: { job: JobView; t: Translate }) {
  const budget = job.workflowBudget;
  return (
    <>
      {budget && (
        <section aria-label={t('workflowBudget')}>
          <h4>{t('workflowBudget')}</h4>
          <p>
            {t('workflowBudgetTurns')}: {budget.turns} / {budget.maxTurns}
          </p>
          <p>
            {t('workflowBudgetTokens')}: {budget.chargedTokens} / {budget.maxOutputTokens}
          </p>
        </section>
      )}
      {!!job.workflowIterations?.length && (
        <section aria-label={t('workflowIterations')}>
          <h4>{t('workflowIterations')}</h4>
          {job.workflowIterations.map((item) => (
            <details key={`${item.loopPath}:${item.iteration}`}>
              <summary>
                <code>{item.loopPath}</code> · {t('workflowIteration')} {item.iteration} · {stateText(t, item.state)}
              </summary>
              {item.stateDigest && (
                <p>
                  {t('workflowStateDigest')}: <code>{item.stateDigest}</code>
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
  const output = step.output as { status?: unknown; iterations?: unknown } | undefined;
  const status = output?.status;
  const certainty = {
    notDispatched: 'workflowNotDispatched',
    notExecuted: 'workflowNotExecuted',
    failed: 'workflowKnownFailure',
    unknown: 'workflowUnknownResult',
  } as const;
  return (
    <>
      {step.iteration !== undefined && (
        <p>
          {t('workflowIteration')}: {step.iteration} · <code>{step.loopPath}</code>
        </p>
      )}
      {(status === 'completed' || status === 'exhausted') && typeof output?.iterations === 'number' && (
        <p>
          {t('workflowLoopResult')}: {stateText(t, status)} · {t('workflowIterations')}: {output.iterations}
        </p>
      )}
      {step.retry && (
        <section aria-label={t('workflowRetry')}>
          <p>
            {t('workflowRetryReason')}: {step.retry.failure.code} · {step.retry.failure.class}
          </p>
          <p>
            {t('workflowCertainty')}: {t(certainty[step.retry.certainty])}
          </p>
          <p>
            {t('workflowWakeTime')}: <time>{formatDate(step.retry.nextEligibleUnixMs)}</time>
          </p>
        </section>
      )}
    </>
  );
}
