import type { WorkflowWait } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, stateText, type Translate } from '../../l10n.ts';
import { useSignal } from './useSignal.ts';
export function Wait({
  api,
  session,
  job,
  wait,
  canSignal,
  t,
  refresh,
  report,
}: {
  api: Api;
  session: string;
  job: string;
  wait: WorkflowWait;
  canSignal: boolean;
  t: Translate;
  refresh: () => void;
  report: (error: unknown) => void;
}) {
  const c = useSignal(api, session, job, wait, refresh, report);
  return (
    <article className="workflow-wait" aria-label={wait.StepPath}>
      <h5>
        <code>{wait.StepPath}</code> ·{' '}
        {t(
          wait.Kind === 'Retry' ? 'workflowRetry' : wait.Kind === 'Timer' ? 'workflowWaitTimer' : 'workflowWaitSignal',
        )}{' '}
        · {stateText(t, wait.State)}
      </h5>
      <p>
        {t('workflowWaitDeadline')}: <time>{formatDate(wait.DeadlineUnixMs)}</time>
      </p>
      {wait.WakeUnixMs !== undefined && (
        <p>
          {t('workflowWakeTime')}: <time>{formatDate(wait.WakeUnixMs)}</time>
        </p>
      )}
      {wait.Signal && (
        <p>
          {t('workflowSignalName')}: <code>{wait.Signal}</code>
        </p>
      )}
      {wait.IdempotencyKey && (
        <p>
          {t('workflowSignalKey')}: <code>{wait.IdempotencyKey}</code>
        </p>
      )}
      {wait.Kind === 'Signal' && wait.State === 'Waiting' && canSignal && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void c.send();
          }}
        >
          <label>
            {t('workflowSignalKey')}
            <input
              required
              maxLength={128}
              value={c.key}
              onChange={(e) => c.setKey(e.target.value)}
              disabled={c.busy}
            />
          </label>
          <label>
            {t('workflowSignalPayload')}
            <textarea
              required
              maxLength={65536}
              value={c.payload}
              onChange={(e) => c.setPayload(e.target.value)}
              disabled={c.busy}
            />
          </label>
          <button disabled={c.busy || !c.key.trim() || !c.payload.trim()}>{t('workflowSignal')}</button>
        </form>
      )}
    </article>
  );
}
