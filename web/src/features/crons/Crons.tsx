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
          {t('crons')} · {c.list.Items.length}
        </summary>
        <button disabled={disabled} onClick={() => void c.refresh()}>
          {t('refresh')}
        </button>
        {c.pending && (
          <aside role="status">
            <p>{t('cronPending')}</p>
            <pre>{JSON.stringify(c.pending.Request, null, 2)}</pre>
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
                onChange={(e) => c.edit({ ...c.draft, fold: e.target.value as 'First' | 'Second' | 'Both' })}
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
        {[...c.list.Items, ...c.list.Recent].length === 0 && <p>{t('cronEmpty')}</p>}
        {[...c.list.Items, ...c.list.Recent].map((task) => (
          <article key={task.Id} data-cron-id={task.Id}>
            <code>{task.Id}</code> · {stateText(t, task.State)}
            <p>
              <code>{task.Request.Cron}</code> · {task.Request.Timezone} ·{' '}
              {t(task.Durable ? 'cronDurable' : 'cronHostLifetime')}
            </p>
            <p>
              {t('cronNext')}: {task.NextDueUnixMs ?? '—'}
            </p>
            <details>
              <summary>{t('cronPrompt')}</summary>
              <pre>{task.Request.Prompt}</pre>
            </details>
            {task.Error && <code>{task.Error.Code}</code>}
            <div className="actions">
              {['Scheduled', 'Missed', 'Blocked'].includes(task.State) && (
                <button disabled={disabled} onClick={() => void c.mutate(task, 'delete')}>
                  {t('cronDelete')}
                </button>
              )}
              {task.State === 'Missed' && (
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
              {t('cronFires')} · <code>{c.current.Id}</code>
            </h3>
            {c.history.Items.map((f) => (
              <p key={f.Id}>
                {t('cronNominal')}: {f.NominalUnixMs} · {t('inputId')}: <code>{f.InputId}</code>
              </p>
            ))}
            {c.history.Before && (
              <button disabled={disabled} onClick={() => void c.page(c.current!, c.history.Before)}>
                {t('before')}
              </button>
            )}
          </section>
        )}
      </details>
    </section>
  );
}
