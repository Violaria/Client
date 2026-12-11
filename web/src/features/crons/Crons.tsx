import { useEffect, useState } from 'react';
import type { SessionCronView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import type { Page } from '../inspector/page.ts';
import {
  Distance,
  Fact,
  Fold,
  FormDialog,
  Group,
  Identifier,
  OpenRow,
  StateDot,
  StateTag,
} from '../inspector/parts.tsx';
import { excerpt } from '../../app/sessionTitle.ts';
import { expiryInstant, expiryText } from './state.ts';
import { useCrons } from './useCrons.ts';

type Controller = ReturnType<typeof useCrons>;
const presets = [
  ['cronHourly', '0 * * * *'],
  ['cronDaily', '0 9 * * *'],
  ['cronWeekdays', '0 9 * * 1-5'],
  ['cronWeekly', '0 9 * * 1'],
] as const;

function CronForm({
  t,
  crons,
  blocked,
  done,
}: {
  t: Translate;
  crons: Controller;
  blocked: boolean;
  done: () => void;
}) {
  const { draft, edit } = crons;
  // The instant is typed as it is shown everywhere else; the draft keeps it in milliseconds.
  const [expiry, setExpiry] = useState(() => expiryText(draft.expiry));
  const instant = expiryInstant(expiry);
  return (
    <form
      className="cron-form"
      onSubmit={(event) => {
        event.preventDefault();
        void crons.create().then((created) => created && done());
      }}
    >
      <label>
        {t('cronPrompt')}
        <textarea
          required
          autoFocus
          rows={4}
          disabled={blocked}
          value={draft.prompt}
          onChange={(event) => edit({ ...draft, prompt: event.target.value })}
        />
      </label>
      <label>
        {t('cronExpression')}
        <input
          required
          className="mono"
          disabled={blocked}
          value={draft.cron}
          onChange={(event) => edit({ ...draft, cron: event.target.value })}
        />
      </label>
      <div className="cron-presets">
        {presets.map(([label, cron]) => (
          <button
            key={cron}
            type="button"
            className="preset"
            aria-pressed={draft.cron === cron}
            onClick={() => edit({ ...draft, cron })}
          >
            {t(label)}
          </button>
        ))}
      </div>
      <label>
        {t('cronTimezone')}
        <input
          required
          disabled={blocked}
          value={draft.timezone}
          onChange={(event) => edit({ ...draft, timezone: event.target.value })}
        />
      </label>
      <label>
        <input
          type="checkbox"
          checked={draft.recurring}
          onChange={(event) => edit({ ...draft, recurring: event.target.checked })}
        />
        {t('cronRecurring')}
      </label>
      <label>
        <input
          type="checkbox"
          checked={draft.durable}
          onChange={(event) => edit({ ...draft, durable: event.target.checked })}
        />
        {t('cronDurable')}
      </label>
      <Fold label={t('inspectMore')}>
        <label>
          {t('cronExpiryTime')}
          <input
            value={expiry}
            placeholder="2027-01-31 18:00 UTC"
            aria-invalid={instant === undefined}
            onChange={(event) => {
              setExpiry(event.target.value);
              const next = expiryInstant(event.target.value);
              if (next !== undefined) edit({ ...draft, expiry: next });
            }}
          />
        </label>
        <label>
          {t('cronFold')}
          <Select
            value={draft.fold}
            onChange={(event) => edit({ ...draft, fold: event.target.value as typeof draft.fold })}
          >
            <option value="First">{t('triggerFoldFirst')}</option>
            <option value="Second">{t('triggerFoldSecond')}</option>
            <option value="Both">{t('triggerFoldBoth')}</option>
          </Select>
        </label>
      </Fold>
      <div className="actions">
        <button className="primary" disabled={blocked || instant === undefined || !draft.prompt.trim()}>
          {t('inspectCreate')}
        </button>
      </div>
    </form>
  );
}

/** One schedule: when it is due, what it sends and when it did. */
function CronDetail({
  t,
  crons,
  task,
  disabled,
  closed,
}: {
  t: Translate;
  crons: Controller;
  task: SessionCronView;
  disabled: boolean;
  closed: boolean;
}) {
  useEffect(() => {
    void crons.page(task);
  }, [task.Id]);
  const history = crons.current?.Id === task.Id ? crons.history : undefined;
  return (
    <div className="cron-detail" data-cron-id={task.Id}>
      <div className="detail-head">
        <StateTag state={task.State} t={t} />
        <span className="detail-actions">
          {task.State === 'Missed' && (
            <>
              <button className="primary" disabled={disabled || closed} onClick={() => void crons.mutate(task, 'Run')}>
                {t('cronRun')}
              </button>
              <button disabled={disabled || closed} onClick={() => void crons.mutate(task, 'Skip')}>
                {t('cronSkip')}
              </button>
            </>
          )}
          {['Scheduled', 'Missed', 'Blocked'].includes(task.State) && (
            <button className="danger" disabled={disabled} onClick={() => void crons.mutate(task, 'Delete')}>
              {t('inspectDelete')}
            </button>
          )}
        </span>
      </div>
      {task.Error && (
        <p className="info-error" role="alert">
          <code>{task.Error.Code}</code> {task.Error.Message}
        </p>
      )}
      <p className="cron-prompt">{task.Request.Prompt}</p>
      <Group>
        {task.NextDueUnixMs !== undefined && <Fact label={t('cronNextTime')}>{formatDate(task.NextDueUnixMs)}</Fact>}
        <Fact label={t('cronExpression')}>
          <code>{task.Request.Cron}</code>
          <small>{task.Request.Timezone}</small>
        </Fact>
        <Fact label={t('inspectLifetime')}>{t(task.Durable ? 'cronDurable' : 'cronHostLifetime')}</Fact>
        <Fact label={t('cronId')}>
          <Identifier value={task.Id} t={t} />
        </Fact>
      </Group>
      {!!history?.Items.length && (
        <Group label={t('cronFires')}>
          {history.Items.map((fire) => (
            <Fact key={fire.Id} label={formatDate(fire.NominalUnixMs)}>
              <Identifier value={fire.InputId} t={t} />
            </Fact>
          ))}
          {history.Before && (
            <div className="info-more">
              <button disabled={disabled} onClick={() => void crons.page(task, history.Before)}>
                {t('inspectEarlier')}
              </button>
            </div>
          )}
        </Group>
      )}
    </div>
  );
}

/** The schedules of a Session, or the one that is open; and the dialog that adds one. */
export function Crons({
  api,
  session,
  revision,
  t,
  report,
  closed,
  page,
  open,
  adding,
  added,
}: {
  api: Api;
  session: string;
  revision: string;
  t: Translate;
  report: (e: unknown) => void;
  closed: boolean;
  page?: Page;
  open: (page: Page) => void;
  adding: boolean;
  added: () => void;
}) {
  const crons = useCrons(api, session, revision, report);
  const disabled = crons.busy || !crons.ready;
  const tasks = [...crons.list.Items, ...crons.list.Recent];
  const task = page?.kind === 'cron' ? tasks.find((item) => item.Id === page.id) : undefined;
  const unconfirmed = crons.pending && !crons.busy && (
    <div className="info-notice" role="status">
      <span>{t('cronPending')}</span>
      <button disabled={disabled} onClick={() => void crons.create(true)}>
        {t('cronRetry')}
      </button>
    </div>
  );
  return (
    <section className="session-crons">
      {adding && (
        <FormDialog label={t('cronCreate')} close={added}>
          {unconfirmed}
          <CronForm t={t} crons={crons} blocked={disabled || closed || !!crons.pending} done={added} />
        </FormDialog>
      )}
      {task && <CronDetail key={task.Id} t={t} crons={crons} task={task} disabled={disabled} closed={closed} />}
      {!page && (tasks.length > 0 || unconfirmed) && (
        <Group label={t('inspectSchedules')}>
          {unconfirmed}
          {tasks.map((item) => {
            const title = excerpt(item.Request.Prompt) || item.Request.Cron;
            return (
              <OpenRow
                key={item.Id}
                icon="clock"
                title={title}
                end={
                  <>
                    {item.NextDueUnixMs !== undefined && (
                      <Distance instant={item.NextDueUnixMs} label={t('cronNextTime')} />
                    )}
                    <StateDot state={item.State} t={t} />
                  </>
                }
                data-cron-id={item.Id}
                open={() => open({ kind: 'cron', id: item.Id, title })}
              />
            );
          })}
        </Group>
      )}
    </section>
  );
}
