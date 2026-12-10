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
    <article className="workflow-wait" aria-label={wait.stepPath}>
      <h5>
        <code>{wait.stepPath}</code> ·{' '}
        {t(
          wait.kind === 'retry' ? 'workflowRetry' : wait.kind === 'timer' ? 'workflowWaitTimer' : 'workflowWaitSignal',
        )}{' '}
        · {stateText(t, wait.state)}
      </h5>
      <p>
        {t('workflowWaitDeadline')}: <time>{formatDate(wait.deadlineUnixMs)}</time>
      </p>
      {wait.wakeUnixMs !== undefined && (
        <p>
          {t('workflowWakeTime')}: <time>{formatDate(wait.wakeUnixMs)}</time>
        </p>
      )}
      {wait.signal && (
        <p>
          {t('workflowSignalName')}: <code>{wait.signal}</code>
        </p>
      )}
      {wait.idempotencyKey && (
        <p>
          {t('workflowSignalKey')}: <code>{wait.idempotencyKey}</code>
        </p>
      )}
      {wait.kind === 'signal' && wait.state === 'waiting' && canSignal && (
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
