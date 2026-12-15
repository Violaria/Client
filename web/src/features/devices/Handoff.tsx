import { useEffect, useRef, useState, useImperativeHandle, type Ref } from 'react';
import type { PhoneView, PhoneHandoffView, PhoneHandoffRequest } from '@armillary/protocol';
import type { PhoneReview } from '@armillary/protocol';
import { phoneActions } from './phones.ts';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { Icon } from '../../app/Menu.tsx';
import { LiveScreen } from './LiveScreen.tsx';
import { DialogHead } from './DialogParts.tsx';
import { requestControl } from './client.ts';

const labels = {
  Busy: 'devicePhoneBusy',
  Paused: 'handoffPaused',
  Human: 'handoffHuman',
  Review: 'handoffReview',
  Local: 'handoffLocal',
  Returned: 'handoffReturned',
} as const;

type Action = PhoneHandoffRequest['Operation'] | 'Resume';
export type HandoffMenu = { open: (action: 'Pause' | 'Resume' | 'Inspect') => void };

export function Handoff({
  ref,
  human,
  review,
  api,
  phone,
  t,
  changed,
  watch,
  control,
}: {
  ref: Ref<HandoffMenu>;
  human: boolean;
  review: boolean;
  api: Api;
  watch: number | undefined;
  control: boolean;
  changed: () => void;
  phone: PhoneView;
  t: Translate;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [result, setResult] = useState<{ api: Api; view: PhoneHandoffView }>();
  const [loaded, setLoaded] = useState<string>();
  const [returning, setReturning] = useState(false);
  const [watching, setWatching] = useState(false);
  const [busy, setBusy] = useState(false);
  const pending = useRef<AbortController | null>(null);
  const [uncertain, setUncertain] = useState(false);
  const view = result?.api === api ? result.view : undefined;
  const state = view?.State;
  useEffect(() => {
    if (!view?.Preview) return;
    const timer = window.setTimeout(() => setResult(undefined), 30000);
    return () => window.clearTimeout(timer);
  }, [view]);
  const screen = control && state === 'Human' ? view?.ScreenUrl : undefined;
  // Returned acknowledges one operation. Read the new connection before
  // offering controls again. The original request must never be repeated.
  useEffect(() => {
    if (state === 'Returned') void run('Inspect', true);
  }, [api, phone.PhoneId, state]);
  function open(action: Action) {
    if (!control || pending.current) return;
    if (!dialog.current?.open) dialog.current?.showModal();
    void run(action);
  }
  useImperativeHandle(ref, () => ({ open }));
  function reset() {
    setWatching(false);
    setReturning(false);
    setLoaded(undefined);
    pending.current?.abort();
    pending.current = null;
    setBusy(false);
    setResult(undefined);
    setUncertain(false);
  }
  useEffect(() => () => pending.current?.abort(), [api, phone.PhoneId]);
  useEffect(() => {
    if (!screen) {
      setLoaded(undefined);
      return;
    }
    const timer = window.setInterval(() => void run('Inspect', true), 5000);
    return () => window.clearInterval(timer);
  }, [api, screen, phone.PhoneId]);
  async function run(action: Action, background = false) {
    if (pending.current || !control) return;
    const task = new AbortController();
    pending.current = task;
    let sent = false;
    try {
      if (!background) setBusy(true);
      if (action === 'Return' || action === 'Resume') {
        const label = t(action === 'Resume' ? 'handoffResume' : 'handoffReturn');
        if (!(await confirmAction(t('handoffConfirm'), label))) {
          if (action === 'Resume' && !view) dialog.current?.close();
          return;
        }
      }
      if (task.signal.aborted) return;
      const next = await requestControl(
        api,
        phone.PhoneId,
        action,
        task.signal,
        () => {
          if (!dialog.current?.open) {
            task.abort();
            task.signal.throwIfAborted();
          }
          sent = true;
          if (action === 'Return') setReturning(true);
          setResult(undefined);
        },
        view,
      );
      if (task.signal.aborted || !dialog.current?.open) return;
      setWatching(false);
      setUncertain(false);
      setReturning(next.State === 'Returned');
      setResult({ api, view: next });
      if (action !== 'Inspect' || !background || next.State !== 'Human') changed();
      if (
        (action === 'Pause' && next.State === 'Paused') ||
        (action === 'Resume' && (next.State === 'Returned' || next.State === 'Ready'))
      ) {
        dialog.current.close();
      }
    } catch {
      if (task.signal.aborted) return;
      setWatching(false);
      setResult(undefined);
      setUncertain(sent);
      setReturning(false);
    } finally {
      if (pending.current === task) {
        pending.current = null;
        setBusy(false);
      } else if (sent) changed();
    }
  }
  const ready = state === 'Ready' || state === 'Busy';
  const live = watch && (watching || ready || state === 'Paused' || (screen && loaded !== screen)) && !view?.Preview;
  const stage = screen || live || returning;
  const primary = human || review ? 'Inspect' : 'Takeover';
  const title = t(review ? 'status' : human ? 'phoneControl' : 'handoffTake');
  return (
    <>
      {watch && (
        <button
          type="button"
          className="chip mobile-access mobile-watch"
          title={t('phoneWatch')}
          aria-label={t('phoneWatch') + ' · ' + phone.Name}
          onClick={() => {
            setWatching(true);
            dialog.current?.showModal();
          }}
        >
          <Icon name="eye" />
        </button>
      )}
      {control && (
        <button
          type="button"
          className="phone-control"
          disabled={busy}
          aria-label={title + ' · ' + phone.Name}
          onClick={() => open(primary)}
        >
          {title}
        </button>
      )}
      <dialog
        onClose={reset}
        ref={dialog}
        className={stage ? 'device-dialog mobile-screen' : 'device-dialog'}
        aria-label={t(watching ? 'phoneWatch' : 'handoffTitle')}
      >
        <DialogHead icon={watching ? 'eye' : 'link'} title={phone.Name} t={t} close={() => dialog.current?.close()} />
        {stage ? (
          <div className="mobile-stage" aria-busy={returning || (!!screen && loaded !== screen)}>
            {live && watch && <LiveScreen api={api} id={phone.PhoneId} revision={watch} t={t} />}
            {returning && (
              <div className="mobile-live" role="status">
                {t('loading')}
              </div>
            )}
            {screen && (
              <iframe
                key={screen}
                title={phone.Name}
                src={screen}
                inert={loaded !== screen}
                className={loaded === screen ? '' : 'mobile-connecting'}
                onLoad={() => setLoaded(screen)}
                referrerPolicy="no-referrer"
                sandbox="allow-scripts allow-same-origin"
                allow="fullscreen; autoplay"
              />
            )}
          </div>
        ) : (
          state !== 'Ready' &&
          !watching && (
            <p role="status" className={busy || state ? 'device-dialog-note' : 'device-dialog-error'}>
              {busy ? t('loading') : state ? t(labels[state]) : t(uncertain ? 'handoffLost' : 'handoffQueryFailed')}
            </p>
          )
        )}
        {view?.Preview && !busy && <Review details={view.Preview} t={t} />}
        {watching ? (
          control && (
            <div className="device-dialog-foot">
              <button type="button" className="head-action" disabled={busy} onClick={() => open(primary)}>
                {title}
              </button>
            </div>
          )
        ) : (
          <div className="device-dialog-foot">
            {!returning && !screen && !busy && (!live || !!view?.Preview) && (
              <button type="button" className="quiet" onClick={() => open('Inspect')}>
                {t('refresh')}
              </button>
            )}
            {(ready || state === 'Paused') && (
              <button type="button" className="head-action" disabled={busy} onClick={() => open('Takeover')}>
                {t('handoffTake')}
              </button>
            )}
            {(state === 'Paused' || state === 'Human') && (
              <button
                type="button"
                className="quiet"
                disabled={busy}
                onClick={() => open(state === 'Paused' ? 'Resume' : 'Return')}
              >
                {t(state === 'Paused' ? 'handoffResume' : 'handoffReturn')}
              </button>
            )}
          </div>
        )}
      </dialog>
    </>
  );
}

function Review({ details, t }: { details: PhoneReview; t: Translate }) {
  const chat = details.Kind === 'SendMessage' || details.Kind === 'OpenChat';
  const fields = chat
    ? details.Kind === 'SendMessage'
      ? (['Account', 'Recipient', 'ContactId', 'Body'] as const)
      : (['Account', 'Recipient', 'ContactId'] as const)
    : details.Kind === 'Checkout'
      ? (['Merchant', 'Items', 'Discount', 'Delivery', 'AddressTail', 'Amount'] as const)
      : (['Institution', 'AccountTail', 'Period', 'Amount'] as const);
  return (
    <section className="phone-review">
      <strong>{t(phoneActions[details.Kind])}</strong>
      <dl>
        <dt>{t('reviewId')}</dt>
        <dd>
          <code>{details.ReviewId}</code>
        </dd>
        {fields.map((field) => (
          <div key={field}>
            <dt>{t(`review${field}` as const)}</dt>
            <dd>
              <bdi>{details[field] ?? t('reviewMissing')}</bdi>
            </dd>
          </div>
        ))}
      </dl>
      <p className="device-dialog-note">{t(chat ? 'reviewBefore' : 'reviewManual')}</p>
    </section>
  );
}
