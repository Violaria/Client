import { randomId } from '../../id.ts';
import { useEffect, useRef, useState } from 'react';
import type { PhoneDirectory, PhoneResource, PhoneCandidate } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { Vacant } from '../../app/Placeholder.tsx';
import { phoneStates, phoneActions, directoryControl } from './phones.ts';
import { Icon, Menu } from '../../app/Menu.tsx';
import { Copyable, DialogHead } from './DialogParts.tsx';
import { Handoff, type HandoffMenu } from './Handoff.tsx';
import { directory, change, type Change } from './phoneDirectory.ts';
import { PhoneEnrollment } from './PhoneEnrollment.tsx';
import { ScreenSettings } from './ScreenSettings.tsx';
import './phoneDirectory.css';

export function Phones({
  api,
  t,
  openPermissions,
  report,
}: {
  api: Api;
  t: Translate;
  openPermissions: (id: string) => void;
  /** Tells of a request that failed. */
  report: (error: unknown) => void;
}) {
  const [source, setSource] = useState<{ api: Api; data?: PhoneDirectory; failed?: boolean }>();
  const [enrolling, setEnrolling] = useState(false);
  const [busy, setBusy] = useState(false);
  const seq = useRef(0);
  const data = source?.api === api ? source.data : undefined;
  const unavailable = !supports(api, 'PhoneResources')
    ? 'phoneUpgrade'
    : !api.holds('Phones:Read')
      ? 'phoneDenied'
      : undefined;
  async function load() {
    const n = ++seq.current;
    if (unavailable) return;
    try {
      const data = await directory(api);
      if (seq.current === n) {
        setSource({ api, data });
        return data;
      }
    } catch {
      if (seq.current === n) setSource({ api, failed: true });
    }
  }
  useEffect(() => {
    void load();
    return () => {
      seq.current++;
    };
  }, [api, unavailable]);
  /** Sends one change, then reads the directory again; a failure is told in a toast. */
  async function submit(request: Change, question?: string) {
    if (busy) return;
    if (question && !(await confirmAction(question, t(label(request))))) return;
    setBusy(true);
    try {
      await change(api, request);
    } catch (error) {
      report(error);
    } finally {
      await load();
      setBusy(false);
    }
  }
  /** Claims a candidate as a new terminal, or as the next connection of `replaced`. */
  function connect(candidate: PhoneCandidate, replaced?: PhoneResource) {
    const body = { RequestId: randomId(), Token: candidate.Token };
    if (!replaced) return void submit({ op: 'ClaimPhone', body });
    void submit(
      {
        op: 'RebindPhone',
        id: replaced.Phone.PhoneId,
        body: { ...body, BindingRevision: replaced.BindingRevision },
      },
      t('phoneRebindConfirm', { Old: replaced.Phone.Name, New: candidate.Name }),
    );
  }
  const active = data?.Items.filter((r) => r.Binding === 'Active') ?? [];
  const empty = data && !data.Items.length && !data.Candidates.length;
  return (
    <main className="phone-directory" aria-busy={busy}>
      <header className="devices-head">
        <h1>
          {t('phoneNoun')}
          {data && data.Items.length > 1 && <span className="phone-count">{data.Items.length}</span>}
        </h1>
        {data && !data.Enabled && (
          <span className="phone-flag inactive" role="img" aria-label={t('phoneDisabled')} title={t('phoneDisabled')}>
            <Icon name="agent" />
          </span>
        )}
        {!unavailable && (
          <button
            className="icon-button"
            title={t('refresh')}
            aria-label={t('refresh')}
            disabled={busy}
            onClick={() => void load()}
          >
            <Icon name="refresh" />
          </button>
        )}
        {data?.Manage && !empty && !enrolling && (
          <button
            className="icon-button primary"
            title={t('phoneSetup')}
            aria-label={t('phoneSetup')}
            disabled={busy}
            onClick={() => setEnrolling(true)}
          >
            <Icon name="plus" />
          </button>
        )}
      </header>
      {unavailable ? (
        <Vacant icon={unavailable === 'phoneDenied' ? 'lock' : 'device'} label={t(unavailable)} />
      ) : source?.api === api && source.failed ? (
        <p role="alert" className="phone-alert">
          {t('phoneError')}
        </p>
      ) : !data ? (
        <div className="late phone-wait" role="status" aria-label={t('phoneLoading')}>
          <Icon name="clock" />
        </div>
      ) : null}
      {data?.Manage &&
        (enrolling ? (
          <PhoneEnrollment
            api={api}
            t={t}
            nodes={data.Nodes ?? []}
            close={() => setEnrolling(false)}
            busy={busy}
            setBusy={setBusy}
            reload={load}
            claim={(candidate) => submit({ op: 'ClaimPhone', body: { RequestId: randomId(), Token: candidate.Token } })}
          />
        ) : (
          empty && (
            <div className="phone-setup">
              <button disabled={busy} onClick={() => setEnrolling(true)}>
                <Icon name="plus" />
                {t('phoneSetup')}
              </button>
            </div>
          )
        ))}
      {!!data?.Items.length && (
        <section className="mobile-list">
          {data.Items.map((r) => (
            <Terminal
              report={report}
              key={r.Phone.PhoneId + '-' + r.BindingRevision}
              api={api}
              t={t}
              r={r}
              data={data}
              openPermissions={openPermissions}
              busy={busy}
              refresh={() => void load()}
              retire={() =>
                void submit(
                  {
                    op: 'RetirePhone',
                    id: r.Phone.PhoneId,
                    body: { RequestId: randomId(), BindingRevision: r.BindingRevision },
                  },
                  t('phoneRetireConfirm', { Name: r.Phone.Name }),
                )
              }
            />
          ))}
        </section>
      )}
      {!!data?.Candidates.length && (
        <section>
          <h2 className="phone-awaiting">{t('phoneCandidates')}</h2>
          <div className="phone-grid">
            {data.Candidates.map((c) => (
              <article className="phone-record" key={c.Token}>
                <div className="phone-row">
                  <Icon name={c.Kind === 'Usb' ? 'plug' : 'virtual'} />
                  <CandidateInfo c={c} t={t} />
                  <button disabled={busy} onClick={() => connect(c)}>
                    {t('phoneClaim')}
                  </button>
                  {active.length > 0 && (
                    <Menu
                      label={t('phoneRebind')}
                      icon="link"
                      disabled={busy}
                      content={active.map((r) => (
                        <button type="button" key={r.Phone.PhoneId} onClick={() => connect(c, r)}>
                          <Icon name={r.Phone.Kind === 'Usb' ? 'plug' : 'virtual'} />
                          {r.Phone.Name} · {r.NodeName}
                        </button>
                      ))}
                    />
                  )}
                </div>
              </article>
            ))}
          </div>
        </section>
      )}
    </main>
  );
}

function label(request: Change) {
  return request.op === 'ClaimPhone' ? 'phoneClaim' : request.op === 'RebindPhone' ? 'phoneRebind' : 'phoneRetire';
}

function CandidateInfo({ c, t }: { c: PhoneCandidate; t: Translate }) {
  const label = (
    <span className="phone-label">
      <strong>{c.Name}</strong>
      <span>
        {c.Kind === 'Usb' ? 'USB' : t('phoneEmulator')} · {c.NodeName}
      </span>
    </span>
  );
  return c.Applications.length ? (
    <details>
      <summary>
        {label}
        <Icon name="parts" />
        {c.Applications.length}
      </summary>
      <Apps candidate={c} t={t} />
    </details>
  ) : (
    label
  );
}

function Apps({ candidate, t }: { candidate: Pick<PhoneCandidate, 'Applications'>; t: Translate }) {
  return (
    <ul>
      {candidate.Applications.map((a) => (
        <li key={a.Package}>
          <code>{a.Package}</code>
          <div className="phone-actions">
            {a.Actions.map((action) => (
              <span key={action}>{t(phoneActions[action])}</span>
            ))}
          </div>
        </li>
      ))}
    </ul>
  );
}

/** What needs a person on a terminal: a short state and the reason on hover. */
function attention(r: PhoneResource, control: string | undefined) {
  if (r.Binding === 'Frozen') return ['phoneStateFrozen', 'phoneFrozen'] as const;
  if (r.Outcome === 'Unknown' || r.Outcome === 'Pending') return ['phoneStateReview', 'phoneReview'] as const;
  if (control === 'Review') return ['phoneStateReview', 'handoffReview'] as const;
  if (control === 'Local') return ['phoneStateLocal', 'handoffLocal'] as const;
}

function Terminal({
  r,
  api,
  t,
  data,
  openPermissions,
  busy,
  retire,
  refresh,
  report,
}: {
  r: PhoneResource;
  api: Api;
  t: Translate;
  data: PhoneDirectory;
  openPermissions: (id: string) => void;
  busy: boolean;
  retire: () => void;
  refresh: () => void;
  report: (error: unknown) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [settings, setSettings] = useState(false);
  const show = () => dialog.current?.showModal();
  const p = r.Phone;
  const control = directoryControl(r, data.Enabled);
  const active = r.Binding === 'Active';
  const online = active && ['Connected', 'Busy', 'Human'].includes(p.State);
  const menu = useRef<HandoffMenu>(null);
  const canControl = online && !!p.RemoteHandoff && data.Control;
  const human = control === 'Human' || (p.State === 'Human' && !['Paused', 'Review', 'Local'].includes(control ?? ''));
  const review = r.Outcome === 'Unknown' || r.Outcome === 'Pending';
  const receiptOnly = online && review && data.Control && !canControl;
  const needs = attention(r, control);
  const state = needs
    ? needs[0]
    : !active
      ? 'stateUnavailable'
      : control === 'Paused'
        ? 'statePaused'
        : control === 'Human'
          ? 'devicePhoneHuman'
          : control === 'Busy'
            ? 'devicePhoneBusy'
            : phoneStates[p.State];
  const kind = p.Kind === 'Usb' ? 'USB' : t('phoneEmulator');
  const good = state === 'deviceOnline';
  const text = t(state);
  const reason = needs ? t(needs[1]) : text;
  return (
    <article className="mobile-unit">
      <div className="mobile-row">
        <button
          type="button"
          className="info-row mobile-identity"
          onClick={show}
          aria-label={[p.Name, kind, r.NodeName, reason, t('phoneInfo')].join(' · ')}
        >
          <span className="mobile-kind" title={kind}>
            <Icon name={p.Kind === 'Usb' ? 'plug' : 'virtual'} />
          </span>
          <span className="info-text">
            <span className="mobile-title">
              <strong title={p.Name} className="info-title">
                {p.Name}
              </strong>
              {good ? (
                <span role="img" className="state-dot good" title={text} aria-label={text} />
              ) : (
                <span className={needs ? 'mobile-status' : 'mobile-status quiet'} role="status" title={reason}>
                  {text}
                </span>
              )}
            </span>
            <small title={r.NodeName}>{r.NodeName}</small>
          </span>
        </button>
        <div className="mobile-tools">
          {active && api.holds('Configuration:Read') && (
            <button
              type="button"
              className="icon-button"
              title={t('recipePhones')}
              aria-label={t('recipePhones')}
              onClick={() => openPermissions(p.PhoneId)}
            >
              <Icon name="shield" />
            </button>
          )}
          {online && (r.CanWatch || canControl || receiptOnly) && (
            <Handoff
              ref={menu}
              human={human}
              api={api}
              watch={r.CanWatch ? r.BindingRevision : undefined}
              control={canControl || receiptOnly}
              review={review}
              phone={p}
              t={t}
              changed={refresh}
              report={report}
            />
          )}
        </div>
        {active && (data.Manage || canControl) && (
          <Menu
            className="mobile-more"
            label={t('moreActions')}
            icon="more"
            content={
              <>
                <button type="button" onClick={show}>
                  <Icon name="details" />
                  {t('phoneInfo')}
                </button>
                {data.Manage && supports(api, 'ScreenTargets') && (
                  <button type="button" disabled={!online || busy} onClick={() => setSettings(true)}>
                    <Icon name="device" />
                    {t('screenSettings')}
                  </button>
                )}
                {canControl && !human && control !== 'Local' && control !== 'Review' && (
                  <button type="button" onClick={() => menu.current?.open(control === 'Paused' ? 'Resume' : 'Pause')}>
                    <Icon name={control === 'Paused' ? 'run' : 'pause'} />
                    {t(control === 'Paused' ? 'handoffResume' : 'handoffPause')}
                  </button>
                )}
                {data.Manage && (
                  <>
                    <hr />
                    <button type="button" className="danger" disabled={busy || !online || review} onClick={retire}>
                      <Icon name="eject" />
                      {t('phoneRetire')}
                    </button>
                  </>
                )}
              </>
            }
          />
        )}
      </div>

      {settings && (
        <ScreenSettings
          key={r.BindingRevision}
          api={api}
          t={t}
          target={{ TargetId: r.Phone.PhoneId, BindingRevision: r.BindingRevision, Name: r.Phone.Name }}
          close={() => setSettings(false)}
          editable={online && !busy && !review && good}
        />
      )}
      <dialog
        ref={dialog}
        className="device-dialog mobile-info"
        aria-label={t('phoneInfo')}
        onClick={(e) => {
          if (e.target === dialog.current) dialog.current?.close();
        }}
      >
        <DialogHead
          icon={p.Kind === 'Usb' ? 'plug' : 'virtual'}
          title={p.Name}
          t={t}
          close={() => dialog.current?.close()}
        />
        <div className="mobile-summary">
          <span className="mobile-source">
            <Icon name="server" />
            {r.NodeName} · {kind}
          </span>
          <span className="phone-state" title={reason}>
            <i className={good ? 'state-dot good' : 'state-dot'} />
            {text}
          </span>
        </div>
        {needs && <p className="phone-alert">{reason}</p>}
        <div className="mobile-identifier">
          <span>{t('phoneIdentifier')}</span>
          <Copyable text={p.PhoneId} block t={t} />
        </div>
        {!!p.Applications.length && <Apps candidate={p} t={t} />}
      </dialog>
    </article>
  );
}
