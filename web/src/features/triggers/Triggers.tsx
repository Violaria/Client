import { CodeEditor } from '../../app/CodeEditor.tsx';
import type { AgentRecipe, TriggerView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, stateText, type Translate } from '../../l10n.ts';
import { useTriggers } from './useTriggers.ts';
import { expiryInput, expiryValue } from './state.ts';
import type { Form } from './state.ts';
import { Select } from '../../app/Select.tsx';

/** Longest delivery key the page accepts. */
const EVENT_KEY_LENGTH = 128;
type Controller = ReturnType<typeof useTriggers>;
/** What every part of the page reads: the translator, the controller and whether editing is held back. */
interface Shared {
  t: Translate;
  triggers: Controller;
  blocked: boolean;
}

/** The state of the selected trigger with the commands that change it. */
function TriggerState({ t, triggers, blocked, current }: Shared & { current: TriggerView }) {
  return (
    <section className="approval">
      <h2>
        {current.definition.id} · {stateText(t, current.state)}
      </h2>
      <p>
        {t('revision')}: {current.definition.revision}
      </p>
      {current.nextDueUnixMs !== undefined && (
        <p>
          {t('triggerNext')}: <time>{formatDate(current.nextDueUnixMs)}</time>
        </p>
      )}
      {current.error && (
        <p role="status">
          <code>{current.error.code}</code> · {current.error.message}
        </p>
      )}
      <div className="actions">
        <button
          disabled={blocked || current.state === 'deleted'}
          onClick={() => void triggers.change(current.state === 'enabled' ? 'paused' : 'enabled')}
        >
          {current.state === 'enabled' ? t('triggerPause') : t('triggerEnable')}
        </button>
        <button disabled={blocked || current.state !== 'paused'} onClick={triggers.revise}>
          {t('triggerEdit')}
        </button>
        <button
          disabled={blocked || current.state === 'deleted'}
          onClick={() => {
            if (confirm(t('triggerDeleteConfirm'))) void triggers.change('deleted');
          }}
        >
          {t('triggerDelete')}
        </button>
      </div>
    </section>
  );
}

/** The draft of a trigger definition. */
function DefinitionForm({
  t,
  triggers,
  blocked,
  recipes,
  workspaces,
}: Shared & { recipes: AgentRecipe[]; workspaces: string[] }) {
  const draft = triggers.draft;
  function text(key: keyof Form, label: string, multiline = false) {
    const value = String(draft[key]);
    return (
      <label>
        {label}
        {multiline ? (
          <textarea
            value={value}
            onChange={(event) => triggers.edit({ ...draft, [key]: event.target.value })}
            rows={4}
          />
        ) : (
          <input value={value} onChange={(event) => triggers.edit({ ...draft, [key]: event.target.value })} />
        )}
      </label>
    );
  }
  function select(key: keyof Form, label: string, values: Array<[string, string]>) {
    return (
      <label>
        {label}
        <Select value={String(draft[key])} onChange={(event) => triggers.edit({ ...draft, [key]: event.target.value })}>
          {values.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </Select>
      </label>
    );
  }
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void triggers.publish();
      }}
    >
      <fieldset disabled={blocked || triggers.current?.state === 'deleted'}>
        <legend>{t('triggerPublish')}</legend>
        <div className="trigger-grid">
          {text('id', t('identifier'))}
          <label>
            {t('recipe')}
            <Select
              value={`${draft.recipe}:${draft.recipeRevision}`}
              onChange={(event) => {
                const recipe = recipes.find((item) => `${item.id}:${item.revision}` === event.target.value);
                if (recipe) triggers.edit({ ...draft, recipe: recipe.id, recipeRevision: String(recipe.revision) });
              }}
            >
              <option value=":1">—</option>
              {recipes.map((recipe) => (
                <option key={`${recipe.id}:${recipe.revision}`} value={`${recipe.id}:${recipe.revision}`}>
                  {recipe.id} · {recipe.revision}
                </option>
              ))}
            </Select>
          </label>
          {select('workspace', t('workspace'), [
            ['', '—'],
            ...workspaces.map((workspace) => [workspace, workspace] as [string, string]),
          ])}
          {select('schedule', t('triggerSchedule'), [
            ['cron', t('triggerCron')],
            ['event', t('triggerEventKind')],
          ])}
        </div>
        {draft.schedule === 'cron' ? (
          <div className="trigger-grid">
            {text('expression', t('triggerExpression'))}
            {text('timezone', t('triggerTimezone'))}
            <label>
              {t('triggerFold')}
              <Select value={draft.fold} onChange={(event) => triggers.edit({ ...draft, fold: event.target.value })}>
                <option value="first">{t('triggerFoldFirst')}</option>
                <option value="second">{t('triggerFoldSecond')}</option>
                <option value="both">{t('triggerFoldBoth')}</option>
              </Select>
              <small>{t('triggerGap')}</small>
            </label>
            <label>
              <input
                type="checkbox"
                checked={draft.recurring}
                onChange={(event) => triggers.edit({ ...draft, recurring: event.target.checked })}
              />
              {t('triggerRecurring')}
            </label>
            {select('missed', t('triggerMissed'), [
              ['skip', t('triggerSkip')],
              ['once', t('triggerOnce')],
              ['review', t('triggerReview')],
            ])}
            {text('grace', t('triggerGrace'))}
            {text('jitter', t('triggerJitter'))}
          </div>
        ) : (
          <>
            {text('name', t('workflowSignalName'))}
            {text('schema', t('triggerSchema'), true)}
          </>
        )}
        {select('action', t('triggerAction'), [
          ['prompt', t('triggerPrompt')],
          ['workflow', t('triggerWorkflow')],
        ])}
        {draft.action === 'prompt' ? (
          text('input', t('triggerPrompt'), true)
        ) : (
          <>
            {text('workflow', t('triggerWorkflow'))}
            {text('workflowInput', t('workflowInput') + ' (JSON)', true)}
          </>
        )}
        {draft.schedule === 'event' && (
          <label>
            <input
              type="checkbox"
              checked={draft.eventPayload}
              onChange={(event) => triggers.edit({ ...draft, eventPayload: event.target.checked })}
            />
            {t('triggerEventPayload')}
          </label>
        )}
        <div className="trigger-grid">
          {select('overlap', t('triggerOverlap'), [
            ['defer', t('triggerDefer')],
            ['skip', t('triggerSkip')],
          ])}
          <div className="trigger-expiry">
            <label className="config-check">
              <input
                type="checkbox"
                checked={draft.expiration !== '0'}
                onChange={(event) =>
                  triggers.edit({
                    ...draft,
                    expiration: event.target.checked ? String(Date.now() + 7 * 86400000) : '0',
                  })
                }
              />
              {t('triggerExpires')}
            </label>
            {draft.expiration !== '0' && (
              <label>
                {t('triggerExpiresAt')}
                <input
                  type="datetime-local"
                  value={expiryInput(draft.expiration)}
                  onChange={(event) => triggers.edit({ ...draft, expiration: expiryValue(event.target.value) })}
                />
              </label>
            )}
          </div>
        </div>
        {triggers.conflict && (
          <aside className="config-pending" role="status">
            <p>{t('revisionConflict', { target: draft.id })}</p>
            <button type="button" onClick={() => void triggers.rebase()}>
              {t('rebaseDraft')}
            </button>
          </aside>
        )}
        <div className="actions">
          <button disabled={triggers.current?.state === 'enabled'}>{t('triggerPublish')}</button>
          {draft.schedule === 'cron' && (
            <button type="button" onClick={() => void triggers.inspect()}>
              {t('triggerPreview')}
            </button>
          )}
        </div>
      </fieldset>
    </form>
  );
}

/** The next occurrences of the drafted schedule. */
function SchedulePreview({ t, preview }: { t: Translate; preview: NonNullable<Controller['preview']> }) {
  return (
    <section>
      <h2>{t('triggerPreview')}</h2>
      <ol>
        {preview.occurrences.map((occurrence) => (
          <li key={occurrence.nominalUnixMs}>
            <time>{formatDate(occurrence.dueUnixMs)}</time>
          </li>
        ))}
      </ol>
      <small>IANA {preview.timezoneDatabaseVersion}</small>
    </section>
  );
}

/** Delivers one event to an event trigger under a delivery key. */
function EventDelivery({ t, triggers, blocked, current }: Shared & { current: TriggerView }) {
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void triggers.deliver();
      }}
    >
      <fieldset disabled={blocked || current.state !== 'enabled'}>
        <legend>{t('triggerEvent')}</legend>
        <label>
          {t('workflowSignalKey')}
          <input
            required
            maxLength={EVENT_KEY_LENGTH}
            value={triggers.book?.eventKey ?? ''}
            onChange={(event) => triggers.event(event.target.value, triggers.book?.payload ?? '{}')}
          />
        </label>
        <label>
          {t('workflowSignalPayload')}
          <CodeEditor
            value={triggers.book?.payload ?? '{}'}
            onChange={(payload) => triggers.event(triggers.book?.eventKey ?? '', payload)}
            rows={4}
            t={t}
          />
        </label>
        <button>{t('triggerEvent')}</button>
      </fieldset>
    </form>
  );
}

/** The fires of the selected trigger, newest first, with the decision a missed fire awaits. */
function FireHistory({ t, triggers, blocked, open }: Shared & { open: (session: string) => void }) {
  return (
    <section>
      <h2>{t('triggerHistory')}</h2>
      {triggers.history.items.length === 0 && <p>{t('triggerEmpty')}</p>}
      {triggers.history.items.map((fire) => (
        <article className="approval" key={fire.id}>
          <h3>{stateText(t, fire.state)}</h3>
          <code>{fire.id}</code>
          <button disabled={triggers.busy} onClick={() => void triggers.detail(fire)}>
            {t('details')}
          </button>
          <p>
            <time>{formatDate(fire.nominalUnixMs)}</time> · {t('revision')} {fire.revision}
          </p>
          <code>{fire.occurrenceKey}</code>
          {fire.state === 'submitted' && <p>{t('triggerAccepted')}</p>}
          {fire.error && (
            <p>
              <code>{fire.error.code}</code> · {fire.error.message}
            </p>
          )}
          {fire.run && <p>Run: {stateText(t, fire.run.state)}</p>}
          {fire.jobs?.map((job) => (
            <p key={job.id}>
              Job {job.id}: {stateText(t, job.state)}
            </p>
          ))}
          {fire.sessionId && <button onClick={() => open(fire.sessionId!)}>{t('triggerOpen')}</button>}
          {fire.state === 'missed' && (
            <div className="actions">
              <button disabled={blocked} onClick={() => void triggers.decide(fire, 'run')}>
                {t('triggerRun')}
              </button>
              <button disabled={blocked} onClick={() => void triggers.decide(fire, 'skip')}>
                {t('triggerSkip')}
              </button>
            </div>
          )}
        </article>
      ))}
      {triggers.history.nextCursor && (
        <button disabled={triggers.busy} onClick={() => void triggers.page()}>
          {t('triggerMore')}
        </button>
      )}
    </section>
  );
}

export function Triggers({
  api,
  t,
  report,
  open,
  recipes,
  workspaces,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  open: (session: string) => void;
  recipes: AgentRecipe[];
  workspaces: string[];
}) {
  const triggers = useTriggers(api, report);
  const blocked = triggers.busy || !!triggers.book?.pending;
  const shared: Shared = { t, triggers, blocked };
  if (!triggers.supported)
    return (
      <main>
        <p>{t('triggerUnavailable')}</p>
      </main>
    );
  return (
    <main className="trigger-page">
      <aside className="trigger-index">
        <div className="section-head">
          <h1>{t('triggers')}</h1>
          <button disabled={triggers.busy} onClick={() => void triggers.refresh()}>
            {t('refresh')}
          </button>
        </div>

        <label>
          {t('triggers')}
          <Select
            value={triggers.book?.active ?? 'new'}
            disabled={blocked}
            onChange={(event) => void triggers.select(event.target.value)}
          >
            <option value="new">{t('triggerNew')}</option>
            {triggers.items.map((item) => (
              <option key={item.definition.id} value={item.definition.id}>
                {item.definition.id} · {stateText(t, item.state)}
              </option>
            ))}
            {triggers.current &&
              !triggers.items.some((item) => item.definition.id === triggers.current!.definition.id) && (
                <option value={triggers.current.definition.id}>
                  {triggers.current.definition.id} · {stateText(t, triggers.current.state)}
                </option>
              )}
          </Select>
        </label>
      </aside>
      <div className="trigger-editor">
        {triggers.book?.pending && (
          <aside className="approval" role="status">
            <p>{t('triggerPending')}</p>
            <details>
              <summary>{t('details')}</summary>
              <pre>{JSON.stringify(triggers.book.pending.body, null, 2)}</pre>
            </details>
            <button disabled={triggers.busy} onClick={() => void triggers.retry()}>
              {t('triggerRetry')}
            </button>
          </aside>
        )}
        {triggers.current && <TriggerState {...shared} current={triggers.current} />}
        <DefinitionForm {...shared} recipes={recipes} workspaces={workspaces} />
        {triggers.preview && <SchedulePreview t={t} preview={triggers.preview} />}
        {triggers.current?.definition.schedule.kind === 'event' && (
          <EventDelivery {...shared} current={triggers.current} />
        )}
        {triggers.current && <FireHistory {...shared} open={open} />}
      </div>
    </main>
  );
}
