import { useId } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { stateText } from '../../l10n.ts';
import { useCrons } from './useCrons.ts';
import { Select } from '../../app/Select.tsx';
export function Crons({
  api,
  session,
  revision,
  t,
  report,
  closed,
}: {
  api: Api;
  session: string;
  revision: string;
  t: Translate;
  report: (e: unknown) => void;
  closed: boolean;
}) {
  const promptId = useId();
  const c = useCrons(api, session, revision, report),
    disabled = c.busy || !c.ready;
  return (
    <section className="session-crons">
      <details>
        <summary>
          {t('crons')} · {c.list.items.length}
        </summary>
        <button disabled={disabled} onClick={() => void c.refresh()}>
          {t('refresh')}
        </button>
        {c.pending && (
          <aside role="status">
            <p>{t('cronPending')}</p>
            <pre>{JSON.stringify(c.pending.request, null, 2)}</pre>
            <button disabled={disabled} onClick={() => void c.create(true)}>
              {t('cronRetry')}
            </button>
          </aside>
        )}
        <form
          className="cron-form"
          onSubmit={(e) => {
            e.preventDefault();
            void c.create();
          }}
        >
          <fieldset disabled={disabled || closed || !!c.pending}>
            <label>
              {t('cronExpression')}
              <input value={c.draft.cron} onChange={(e) => c.edit({ ...c.draft, cron: e.target.value })} required />
            </label>
            <label>
              {t('cronTimezone')}
              <input
                value={c.draft.timezone}
                onChange={(e) => c.edit({ ...c.draft, timezone: e.target.value })}
                required
              />
            </label>
            <label htmlFor={promptId}>{t('cronPrompt')}</label>
            <textarea
              id={promptId}
              value={c.draft.prompt}
              onChange={(e) => c.edit({ ...c.draft, prompt: e.target.value })}
              required
              rows={3}
            />
            <label>
              <input
                type="checkbox"
                checked={c.draft.recurring}
                onChange={(e) => c.edit({ ...c.draft, recurring: e.target.checked })}
              />
              {t('cronRecurring')}
            </label>
            <label>
              <input
                type="checkbox"
                checked={c.draft.durable}
                onChange={(e) => c.edit({ ...c.draft, durable: e.target.checked })}
              />
              {t('cronDurable')}
            </label>
            {!c.draft.durable && <p className="muted">{t('cronHostLifetime')}</p>}
            <label>
              {t('cronFold')}
              <Select
                value={c.draft.fold}
                onChange={(e) => c.edit({ ...c.draft, fold: e.target.value as 'first' | 'second' | 'both' })}
              >
                <option value="first">{t('triggerFoldFirst')}</option>
                <option value="second">{t('triggerFoldSecond')}</option>
                <option value="both">{t('triggerFoldBoth')}</option>
              </Select>
            </label>
            <label>
              {t('cronExpiry')}
              <input
                value={c.draft.expiry}
                inputMode="numeric"
                onChange={(e) => c.edit({ ...c.draft, expiry: e.target.value })}
              />
            </label>
            <button type="submit">{t('cronCreate')}</button>
          </fieldset>
        </form>
        {[...c.list.items, ...c.list.recent].length === 0 && <p>{t('cronEmpty')}</p>}
        {[...c.list.items, ...c.list.recent].map((task) => (
          <article key={task.id} data-cron-id={task.id}>
            <code>{task.id}</code> · {stateText(t, task.state)}
            <p>
              <code>{task.request.cron}</code> · {task.request.timezone} ·{' '}
              {t(task.durable ? 'cronDurable' : 'cronHostLifetime')}
            </p>
            <p>
              {t('cronNext')}: {task.nextDueUnixMs ?? '—'}
            </p>
            <details>
              <summary>{t('cronPrompt')}</summary>
              <pre>{task.request.prompt}</pre>
            </details>
            {task.error && <code>{task.error.code}</code>}
            <div className="actions">
              {['scheduled', 'missed', 'blocked'].includes(task.state) && (
                <button disabled={disabled} onClick={() => void c.mutate(task, 'delete')}>
                  {t('cronDelete')}
                </button>
              )}
              {task.state === 'missed' && (
                <>
                  <button disabled={disabled || closed} onClick={() => void c.mutate(task, 'run')}>
                    {t('cronRun')}
                  </button>
                  <button disabled={disabled || closed} onClick={() => void c.mutate(task, 'skip')}>
                    {t('cronSkip')}
                  </button>
                </>
              )}
              <button disabled={disabled} onClick={() => void c.page(task)}>
                {t('cronFires')}
              </button>
            </div>
          </article>
        ))}
        {c.current && (
          <section aria-label={t('cronFires')}>
            <h3>
              {t('cronFires')} · <code>{c.current.id}</code>
            </h3>
            {c.history.items.map((f) => (
              <p key={f.id}>
                {t('cronNominal')}: {f.nominalUnixMs} · {t('inputId')}: <code>{f.inputId}</code>
              </p>
            ))}
            {c.history.before && (
              <button disabled={disabled} onClick={() => void c.page(c.current!, c.history.before)}>
                {t('before')}
              </button>
            )}
          </section>
        )}
      </details>
    </section>
  );
}
