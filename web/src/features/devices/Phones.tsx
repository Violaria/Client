import { randomId } from '../../id.ts';
import { useEffect, useRef, useState } from 'react';
import type { PhoneDirectory, PhoneResource, PhoneCandidate } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { phoneStates, phoneActions, directoryControl } from './phones.ts';
import { Icon, Menu } from '../../app/Menu.tsx';
import { Copyable, DialogHead } from './DialogParts.tsx';
import { Handoff, type HandoffMenu } from './Handoff.tsx';
import { directory, change, pendingKey, readChanges, saveChanges, type Change } from './phoneDirectory.ts';
import { PhoneEnrollment } from './PhoneEnrollment.tsx';
import './phoneDirectory.css';

export function Phones({ api, t, openPermissions }: { api: Api; t: Translate; openPermissions: (id: string) => void }) {
  const [source, setSource] = useState<{ api: Api; data?: PhoneDirectory; failed?: boolean }>();
  const scope = pendingKey(api);
  const [pending, setPending] = useState<{ scope?: string; items: Change[] }>();
  const [expired, setExpired] = useState<Api>();
  const [enrolling, setEnrolling] = useState(false);
  const [busy, setBusy] = useState(false);
  const [target, setTarget] = useState('');
  const seq = useRef(0);
  const data = source?.api === api ? source.data : undefined;
  const retries = pending && pending.scope === scope ? pending.items : [];
  useEffect(() => {
    setPending({ scope, items: readChanges(scope) });
  }, [scope]);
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
  async function submit(request: Change, details?: string) {
    if (busy) return;
    setBusy(true);
    try {
      const label =
        request.op === 'ClaimPhone' ? 'phoneClaim' : request.op === 'RebindPhone' ? 'phoneRebind' : 'phoneRetire';
      if (details && !(await confirmAction(details, t(label)))) return;
      setExpired(undefined);
      // Only preflight a new confirmation. A retry must keep its reserved token and request ID.
      if (details && 'Token' in request.body) {
        const token = request.body.Token;
        const fresh = await load();
        if (!fresh) return;
        if (!fresh.Candidates.some((c) => c.Token === token)) {
          setExpired(api);
          return;
        }
      }
      const rest = retries.filter((r) => r.body.RequestId !== request.body.RequestId);
      const waiting = [...rest, request];
      saveChanges(scope, waiting);
      try {
        await change(api, request);
        saveChanges(scope, rest);
        setPending({ scope, items: rest });
        setTarget('');
      } catch {
        setPending({ scope, items: waiting });
      }
      await load();
    } finally {
      setBusy(false);
    }
  }
  const current = data?.Items.find((r) => r.Phone.PhoneId === target && r.Binding === 'Active');
  function connect(c: PhoneCandidate) {
    const body = { RequestId: randomId(), Token: c.Token };
    const next: Change = current
      ? { op: 'RebindPhone', id: current.Phone.PhoneId, body: { ...body, BindingRevision: current.BindingRevision } }
      : { op: 'ClaimPhone', body };
    const description = [
      current && t('phoneDanger'),
      current && current.Phone.Name + ' · ' + current.NodeName + ' · ' + current.Phone.PhoneId.slice(0, 12) + ' →',
      c.Name + ' · ' + c.NodeName,
      ...c.Applications.map((a) => a.Package + ' · ' + a.Actions.map((action) => t(phoneActions[action])).join(', ')),
    ]
      .filter(Boolean)
      .join(' ');
    void submit(next, description);
  }
  const empty = data && !data.Items.length && !data.Candidates.length;
  return (
    <main className="phone-directory" aria-busy={busy}>
      <header className="devices-head">
        <h1>
          {t('phoneNoun')}
          {data && data.Items.length > 1 && <span className="phone-count">{data.Items.length}</span>}
        </h1>
        {data && !data.Manage && (
          <span className="phone-flag" role="img" aria-label={t('phoneReadOnly')} title={t('phoneReadOnly')}>
            <Icon name="eye" />
          </span>
        )}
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
      {unavailable === 'phoneDenied' ? (
        <details className="phone-locked">
          <summary>
            <Icon name="lock" />
            {t('phoneDenied')}
          </summary>
          <code>Phones:Read · Grants.Phones</code>
        </details>
      ) : unavailable ? (
        <p role="status">{t(unavailable)}</p>
      ) : source?.api === api && source.failed ? (
        <p role="alert" className="phone-alert">
          {t('phoneError')}
        </p>
      ) : !data ? (
        <div className="late phone-wait" role="status" aria-label={t('phoneLoading')}>
          <Icon name="clock" />
        </div>
      ) : null}
      {!unavailable && (
        <div role="status">
          {expired === api && (
            <p>
              {t('phoneCandidates')} · {t('stateExpired')}
            </p>
          )}
          {retries.map((retry) => (
            <p key={retry.body.RequestId}>
              {t(retry.op === 'ClaimPhone' ? 'phoneClaim' : retry.op === 'RebindPhone' ? 'phoneRebind' : 'phoneRetire')}{' '}
              · {'id' in retry ? retry.id.slice(0, 12) : retry.body.RequestId.slice(0, 8)} · {t('phoneChangeLost')}{' '}
              <button disabled={busy} onClick={() => void submit(retry)}>
                {t('phoneResume')}
              </button>
            </p>
          ))}
        </div>
      )}
      {data?.Manage &&
        (enrolling ? (
          <PhoneEnrollment
            key={scope}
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
                  r.Phone.Name + ' · ' + r.NodeName + ' — ' + t('phoneRetireHint'),
                )
              }
            />
          ))}
        </section>
      )}
      {!!data?.Candidates.length && (
        <section>
          <div className="phone-awaiting">
            <h2>{t('phoneCandidates')}</h2>
            {data.Items.some((r) => r.Binding === 'Active') && (
              <label>
                <Icon name="link" />
                <select
                  aria-label={t('phoneRebind')}
                  value={current?.Phone.PhoneId ?? ''}
                  onChange={(e) => setTarget(e.currentTarget.value)}
                >
                  <option value="">{t('configNew')}</option>
                  {data.Items.filter((r) => r.Binding === 'Active').map((r) => (
                    <option key={r.Phone.PhoneId} value={r.Phone.PhoneId}>
                      {r.Phone.Name} · {r.NodeName} · {r.Phone.PhoneId.slice(0, 8)}
                    </option>
                  ))}
                </select>
              </label>
            )}
          </div>
          <div className="phone-grid">
            {data.Candidates.map((c) => (
              <article className="phone-record" key={c.Token}>
                <div className="phone-row">
                  <Icon name={c.Kind === 'Usb' ? 'plug' : 'virtual'} />
                  <CandidateInfo c={c} t={t} />
                  <button disabled={busy} onClick={() => connect(c)}>
                    {t(current ? 'phoneRebind' : 'phoneClaim')}
                  </button>
                </div>
              </article>
            ))}
          </div>
        </section>
      )}
    </main>
  );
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

function Terminal({
  r,
  api,
  t,
  data,
  openPermissions,
  busy,
  retire,
  refresh,
}: {
  r: PhoneResource;
  api: Api;
  t: Translate;
  data: PhoneDirectory;
  openPermissions: (id: string) => void;
  busy: boolean;
  retire: () => void;
  refresh: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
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
  const state = !active
    ? 'stateUnavailable'
    : control === 'Paused'
      ? 'statePaused'
      : control === 'Human'
        ? 'devicePhoneHuman'
        : control === 'Busy'
          ? 'devicePhoneBusy'
          : phoneStates[p.State];

  const kind = p.Kind === 'Usb' ? 'USB' : t('phoneEmulator');
  const good = state === 'deviceOnline' && !review;
  const label = t(state);
  return (
    <article className="mobile-unit">
      <div className="mobile-row">
        <button
          type="button"
          className="info-row mobile-identity"
          onClick={show}
          aria-label={[p.Name, kind, r.NodeName, label, t('phoneInfo')].join(' · ')}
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
                <span role="img" className="state-dot good" title={label} aria-label={label} />
              ) : (
                <span className="mobile-status" role="status">
                  {label}
                </span>
              )}
            </span>
            <small title={r.NodeName}>{r.NodeName}</small>
          </span>
        </button>
        <div className="mobile-tools">
          {p.Applications.length > 0 && (
            <button
              type="button"
              className="chip mobile-access"
              title={t('phoneApps')}
              aria-label={t('phoneApps')}
              onClick={show}
            >
              <Icon name="parts" />
              {p.Applications.length}
            </button>
          )}
          {active && api.holds('Configuration:Read') && (
            <button
              type="button"
              className="chip mobile-access"
              title={t('recipePhones')}
              aria-label={t('recipePhones')}
              onClick={() => openPermissions(p.PhoneId)}
            >
              <Icon name="shield" />
              <span>{t('phonePermissions')}</span>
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
                {canControl && !human && (
                  <>
                    <button type="button" onClick={() => menu.current?.open('Inspect')}>
                      <Icon name="link" />
                      {t('status')}
                    </button>
                    {control !== 'Local' && control !== 'Review' && (
                      <button
                        type="button"
                        onClick={() => menu.current?.open(control === 'Paused' ? 'Resume' : 'Pause')}
                      >
                        <Icon name={control === 'Paused' ? 'run' : 'pause'} />
                        {t(control === 'Paused' ? 'handoffResume' : 'handoffPause')}
                      </button>
                    )}
                  </>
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
      {r.Binding === 'Frozen' && <p className="phone-alert">{t('phoneFrozen')}</p>}
      {review ? (
        <p className="phone-alert">{t('phoneReview')}</p>
      ) : (
        control === 'Review' && <p className="phone-alert">{t('handoffReview')}</p>
      )}
      {control === 'Local' && <p className="phone-alert">{t('handoffLocal')}</p>}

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
          <span>{kind}</span>
          <span className="phone-state">
            <i className={good ? 'state-dot good' : 'state-dot'} />
            {label}
          </span>
        </div>
        <div className="mobile-summary">
          <span className="mobile-source">
            <Icon name="server" />
            {r.NodeName}
          </span>
          <span>
            {t('phoneRevision')} {r.BindingRevision}
          </span>
        </div>
        <div className="mobile-identifier">
          <span>{t('phoneIdentifier')}</span>
          <Copyable text={p.PhoneId} block t={t} />
        </div>
        {r.Outcome === 'Confirmed' && <span>{t('phoneSuccess')}</span>}
        {!!p.Applications.length && <Apps candidate={p} t={t} />}
      </dialog>
    </article>
  );
}
