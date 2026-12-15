import { Sidebar } from '../../app/Sidebar.tsx';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import type { AgentRecipe, TriggerView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, stateText, type Translate } from '../../l10n.ts';
import { useTriggers } from './useTriggers.ts';
import { expiryInput, expiryValue } from './state.ts';
import type { Form } from './state.ts';
import { Select } from '../../app/Select.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { useEffect, useState } from 'react';
import { listed, revisions } from '../configuration/publishing.ts';
import { isMailbox } from '../configuration/mail.ts';
import { Vacant } from '../../app/Placeholder.tsx';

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
        {current.Definition.Id} · {stateText(t, current.State)}
      </h2>
      <p>
        {t('revision')}: {current.Definition.Revision}
      </p>
      {current.NextDueUnixMs !== undefined && (
        <p>
          {t('triggerNext')}: <time>{formatDate(current.NextDueUnixMs)}</time>
        </p>
      )}
      {current.Error && (
        <p role="status">
          <code>{current.Error.Code}</code> · {current.Error.Message}
        </p>
      )}
      <div className="actions">
        <button
          disabled={blocked || current.State === 'Deleted'}
          onClick={() => void triggers.change(current.State === 'Enabled' ? 'Paused' : 'Enabled')}
        >
          {current.State === 'Enabled' ? t('triggerPause') : t('triggerEnable')}
        </button>
        <button disabled={blocked || current.State !== 'Paused'} onClick={triggers.revise}>
          {t('triggerEdit')}
        </button>
        <button
          disabled={blocked || current.State === 'Deleted'}
          onClick={async () => {
            if (await confirmAction(t('triggerDeleteConfirm'), t('triggerDelete'))) void triggers.change('Deleted');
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
  mailboxes,
}: Shared & { recipes: AgentRecipe[]; workspaces: string[]; mailboxes: string[] }) {
  const draft = triggers.draft;
  // The mailboxes the chosen recipe uses, or all of them before one is chosen.
  const bound = recipes
    .filter((recipe) => recipe.Id === draft.recipe)
    .flatMap((recipe) => Object.values(recipe.CapabilityBindings ?? {}).map((ref) => ref.Id));
  const offered = draft.recipe ? mailboxes.filter((box) => bound.includes(box)) : mailboxes;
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
      <fieldset disabled={blocked || triggers.current?.State === 'Deleted'}>
        <legend>{t('triggerPublish')}</legend>
        <div className="trigger-grid">
          {text('id', t('identifier'))}
          <label>
            {t('recipe')}
            <Select value={draft.recipe} onChange={(event) => triggers.edit({ ...draft, recipe: event.target.value })}>
              <option value="">—</option>
              {[...new Set(recipes.map((recipe) => recipe.Id))].map((id) => (
                <option key={id} value={id}>
                  {id}
                </option>
              ))}
            </Select>
          </label>
          {select('workspace', t('workspace'), [
            ['', '—'],
            ...workspaces.map((workspace) => [workspace, workspace] as [string, string]),
          ])}
          {select('schedule', t('triggerSchedule'), [
            ['Cron', t('triggerCron')],
            ['Event', t('triggerEventKind')],
            ...(mailboxes.length || draft.schedule === 'Mail'
              ? [['Mail', t('triggerMailKind')] as [string, string]]
              : []),
          ])}
        </div>
        {draft.schedule === 'Cron' ? (
          <div className="trigger-grid">
            {text('expression', t('triggerExpression'))}
            {text('timezone', t('triggerTimezone'))}
            <label>
              {t('triggerFold')}
              <Select value={draft.fold} onChange={(event) => triggers.edit({ ...draft, fold: event.target.value })}>
                <option value="First">{t('triggerFoldFirst')}</option>
                <option value="Second">{t('triggerFoldSecond')}</option>
                <option value="Both">{t('triggerFoldBoth')}</option>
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
              ['Skip', t('triggerSkip')],
              ['Once', t('triggerOnce')],
              ['Review', t('triggerReview')],
            ])}
            {text('grace', t('triggerGrace'))}
            {text('jitter', t('triggerJitter'))}
          </div>
        ) : draft.schedule === 'Mail' ? (
          <div className="trigger-grid">
            {select('mailbox', t('mailTitle'), [
              ['', '—'],
              ...(draft.mailbox && !offered.includes(draft.mailbox) ? [draft.mailbox] : []).map(
                (box) => [box, box] as [string, string],
              ),
              ...offered.map((box) => [box, box] as [string, string]),
            ])}
            {text('mailFrom', t('triggerMailFrom'))}
            {text('mailSubject', t('triggerMailSubject'))}
          </div>
        ) : (
          <>
            {text('name', t('workflowSignalName'))}
            {text('schema', t('triggerSchema'), true)}
          </>
        )}
        {select('action', t('triggerAction'), [
          ['Prompt', t('triggerPrompt')],
          ['Workflow', t('triggerWorkflow')],
        ])}
        {draft.action === 'Prompt' ? (
          text('input', t('triggerPrompt'), true)
        ) : (
          <>
            {text('workflow', t('triggerWorkflow'))}
            {text('workflowInput', t('workflowInput') + ' (JSON)', true)}
          </>
        )}
        {draft.schedule === 'Event' && (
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
            ['Defer', t('triggerDefer')],
            ['Skip', t('triggerSkip')],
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
            <p>{t('revisionConflict', { Target: draft.id })}</p>
            <button type="button" onClick={() => void triggers.rebase()}>
              {t('rebaseDraft')}
            </button>
          </aside>
        )}
        <div className="actions">
          <button disabled={triggers.current?.State === 'Enabled'}>{t('triggerPublish')}</button>
          {draft.schedule === 'Cron' && (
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
        {preview.Occurrences.map((occurrence) => (
          <li key={occurrence.NominalUnixMs}>
            <time>{formatDate(occurrence.DueUnixMs)}</time>
          </li>
        ))}
      </ol>
      <small>IANA {preview.TimezoneDatabaseVersion}</small>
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
      <fieldset disabled={blocked || current.State !== 'Enabled'}>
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
      {triggers.history.Items.length === 0 && <Vacant icon="bolt" label={t('triggerEmpty')} />}
      {triggers.history.Items.map((fire) => (
        <article className="approval" key={fire.Id}>
          <h3>{stateText(t, fire.State)}</h3>
          <code>{fire.Id}</code>
          <button disabled={triggers.busy} onClick={() => void triggers.detail(fire)}>
            {t('details')}
          </button>
          <p>
            <time>{formatDate(fire.NominalUnixMs)}</time> · {t('revision')} {fire.Revision}
          </p>
          <code>{fire.OccurrenceKey}</code>
          {fire.State === 'Submitted' && <p>{t('triggerAccepted')}</p>}
          {fire.Error && (
            <p>
              <code>{fire.Error.Code}</code> · {fire.Error.Message}
            </p>
          )}
          {fire.Run && <p>Run: {stateText(t, fire.Run.State)}</p>}
          {fire.Jobs?.map((job) => (
            <p key={job.Id}>
              Job {job.Id}: {stateText(t, job.State)}
            </p>
          ))}
          {fire.SessionId && <button onClick={() => open(fire.SessionId!)}>{t('triggerOpen')}</button>}
          {fire.State === 'Missed' && (
            <div className="actions">
              <button disabled={blocked} onClick={() => void triggers.decide(fire, 'Run')}>
                {t('triggerRun')}
              </button>
              <button disabled={blocked} onClick={() => void triggers.decide(fire, 'Skip')}>
                {t('triggerSkip')}
              </button>
            </div>
          )}
        </article>
      ))}
      {triggers.history.NextCursor && (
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
  workspaces,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  open: (session: string) => void;
  workspaces: string[];
}) {
  const triggers = useTriggers(api, report);
  const [recipes, setRecipes] = useState<AgentRecipe[]>([]);
  const [mailboxes, setMailboxes] = useState<string[]>([]);
  useEffect(() => {
    if (!api.holds('Configuration:Read')) return;
    const controller = new AbortController();
    const { signal } = controller;
    void revisions(api, 'Recipes', signal)
      .then((items) => !signal.aborted && setRecipes(items as unknown as AgentRecipe[]))
      .catch((error) => !signal.aborted && report(error));
    void listed(api, 'CapabilityBindings', signal)
      .then(
        (bindings) => !signal.aborted && setMailboxes(bindings.filter(isMailbox).map((binding) => String(binding.Id))),
      )
      .catch((error) => !signal.aborted && report(error));
    return () => controller.abort();
  }, [api, report]);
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
      <Sidebar
        t={t}
        title={t('triggers')}
        disabled={blocked}
        refresh={() => void triggers.refresh()}
        add={{ label: t('triggerNew'), select: () => void triggers.select('new') }}
        rows={[
          ...triggers.items,
          ...(triggers.current && !triggers.items.some((item) => item.Definition.Id === triggers.current!.Definition.Id)
            ? [triggers.current]
            : []),
        ].map((item) => ({
          key: item.Definition.Id,
          label: item.Definition.Id,
          badge: stateText(t, item.State),
          current: triggers.book?.active === item.Definition.Id,
          select: () => void triggers.select(item.Definition.Id),
        }))}
      />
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
        <DefinitionForm {...shared} recipes={recipes} workspaces={workspaces} mailboxes={mailboxes} />
        {triggers.preview && <SchedulePreview t={t} preview={triggers.preview} />}
        {triggers.current?.Definition.Schedule.Kind === 'Event' && (
          <EventDelivery {...shared} current={triggers.current} />
        )}
        {triggers.current && <FireHistory {...shared} open={open} />}
      </div>
    </main>
  );
}
