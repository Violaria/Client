import { createContext, useContext, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import type {
  GatewayAttemptView,
  GatewayCandidateDecision,
  GatewayCandidateState,
  GatewayHealthView,
  GatewayRejection,
  GatewayReservation,
  GatewayUsage,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { reference, savedInstances, timestamp, word, query, states, UsageReader } from './usage.ts';
import type { Filters, UsageResult } from './usage.ts';
import { Select } from '../../app/Select.tsx';
import type { Data } from '../configuration/editor.ts';
import { instanceName, instanceText, newestInstances } from '../configuration/instanceName.ts';

type Props = { t: Translate };
/** The saved instances, by which an instance reference is shown with its name and driver. */
const Instances = createContext<readonly Data[]>([]);
function InstanceRef({ value, t }: { value: { Id: string; Revision?: number } | undefined } & Props) {
  const instances = useContext(Instances);
  return value ? <span title={value.Id}>{instanceText(value.Id, instances)}</span> : <>{t('gatewayMissing')}</>;
}
function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}
function Raw({ value, t }: { value: unknown } & Props) {
  return (
    <details className="gateway-raw">
      <summary>{t('gatewayUsageRaw')}</summary>
      <pre>{JSON.stringify(value, null, 2)}</pre>
    </details>
  );
}
function Quantities({ value, t }: { value?: GatewayUsage } & Props) {
  return (
    <>
      {value?.Quantities.length ? (
        value.Quantities.map((q, i) => (
          <p key={i}>
            <code>{q.Metric}</code>: {q.Quantity ?? t('gatewayMissing')} {q.Unit} · {word(t, q.Provenance)}
            {q.IncludedIn && (
              <>
                {' '}
                · {t('gatewayUsageIncluded')}: <code>{q.IncludedIn}</code>
              </>
            )}
          </p>
        ))
      ) : (
        <p>{t('gatewayMissing')}</p>
      )}
    </>
  );
}
function Reservations({ items, t }: { items: GatewayReservation[] | undefined } & Props) {
  return (
    <>
      {items === undefined ? (
        <p>{t('gatewayMissing')}</p>
      ) : !items.length ? (
        <p>{t('gatewayUsageNone')}</p>
      ) : (
        items.map((r) => (
          <p key={r.Id}>
            <code>
              {r.Id} · {reference(r.QuotaGroup, t)} / {r.LimitId}
            </code>
            <br />
            {r.Quantity} {r.Unit} {r.Currency} · <code>{r.Metric}</code>
            <br />
            {timestamp(r.PeriodStartUnixMs, t)} → {timestamp(r.PeriodEndUnixMs, t)}
          </p>
        ))
      )}
    </>
  );
}
export function Health({ value: h, t }: { value: GatewayHealthView } & Props) {
  return (
    <section className="gateway-health">
      <h4>
        {t('gatewayHealth')}: <InstanceRef value={h.Instance} t={t} />
      </h4>
      <dl>
        <Row label={t('gatewayStatus')}>{word(t, h.Health)}</Row>
        <Row label={t('gatewayHealthObserved')}>{timestamp(h.ObservedAtUnixMs, t)}</Row>
        <Row label={t('gatewayHealthWindow')}>{h.WindowSeconds}</Row>
        <Row label={t('gatewayHealthSuccessful')}>{h.Successful}</Row>
        <Row label={t('gatewayHealthFailed')}>{h.Failed}</Row>
        <Row label={t('gatewayHealthCircuit')}>
          {h.CircuitEnabled ? word(t, h.Circuit) : t('gatewayHealthDisabled')}
        </Row>
        <Row label={t('gatewayHealthCooldown')}>
          {h.CooldownUntilUnixMs === undefined ? t('gatewayUsageNone') : timestamp(h.CooldownUntilUnixMs, t)}
        </Row>
        <Row label={t('gatewayHealthProbeTime')}>{timestamp(h.LastProbeAtUnixMs, t)}</Row>
        <Row label={t('gatewayHealthProbeResult')}>
          {h.LastProbeOk === undefined
            ? t('gatewayMissing')
            : t(h.LastProbeOk ? 'gatewayHealthYes' : 'gatewayHealthNo')}
        </Row>
        <Row label={t('gatewayHealthInflight')}>{t(h.ProbeInFlight ? 'gatewayHealthYes' : 'gatewayHealthNo')}</Row>
      </dl>
      <Raw value={h} t={t} />
    </section>
  );
}
const candidateStates = {
  Selected: 'gatewayCandidateSelected',
  Eligible: 'gatewayCandidateEligible',
  Rejected: 'gatewayCandidateRejected',
} as const satisfies Record<GatewayCandidateState, string>;

const rejectionReasons = {
  Disabled: 'gatewayRejectionDisabled',
  Unauthorized: 'gatewayRejectionUnauthorized',
  Capability: 'gatewayRejectionCapability',
  NativeProfile: 'gatewayRejectionNativeProfile',
  Parameters: 'gatewayRejectionParameters',
  Context: 'gatewayRejectionContext',
  Continuation: 'gatewayRejectionContinuation',
  EmbeddingFingerprint: 'gatewayRejectionEmbeddingFingerprint',
  Quota: 'gatewayRejectionQuota',
  Cooldown: 'gatewayRejectionCooldown',
  Circuit: 'gatewayRejectionCircuit',
  Resource: 'gatewayRejectionResource',
  Unready: 'gatewayRejectionUnready',
} as const satisfies Record<GatewayRejection, string>;

function CandidateDecisions({ candidates, t }: { candidates: GatewayCandidateDecision[] } & Props) {
  return (
    <table className="gateway-candidates">
      <caption>{t('gatewayCandidates')}</caption>
      <thead>
        <tr>
          <th scope="col">{t('gatewayCandidateId')}</th>
          <th scope="col">{t('gatewayStatus')}</th>
          <th scope="col">{t('gatewayCandidateReason')}</th>
        </tr>
      </thead>
      <tbody>
        {candidates.map(({ CandidateId: candidateId, State: state, Reason: reason }) => (
          <tr key={candidateId}>
            <th scope="row">
              <code>{candidateId}</code>
            </th>
            <td>{t(candidateStates[state])}</td>
            <td>{reason ? t(rejectionReasons[reason]) : '—'}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Attempt({ item, t }: { item: GatewayAttemptView } & Props) {
  const { Attempt: a, Call: c, Accounting: accounting } = item,
    d = a.Decision,
    target = d.Target;
  return (
    <details className="gateway-attempt">
      <summary>
        <span>
          {timestamp(a.CreatedAtUnixMs, t)} · <InstanceRef value={target.Instance} t={t} /> ·{' '}
          {target.Model ?? target.Driver}
        </span>
        <span>
          {c.Consumer} · {word(t, a.State)} · #{a.Number}
        </span>
      </summary>
      <dl>
        <Row label={t('gatewayUsageCall')}>
          <code>{c.CallId}</code>
        </Row>
        <Row label={t('gatewayUsageAttempt')}>
          <code>{a.AttemptId}</code> / {a.Number}
        </Row>
        <Row label={t('gatewayUsageOwner')}>
          {c.Owner.Kind === 'Anonymous' ? (
            t('anonymousSessionOwner')
          ) : (
            <code>{Object.values(c.Owner).join(' / ')}</code>
          )}
        </Row>
        <Row label={t('gatewayUsagePurpose')}>{c.Purpose}</Row>
        <Row label={t('gatewayUsageTarget')}>
          <code>
            <InstanceRef value={target.Instance} t={t} /> / {target.Model ?? t('gatewayMissing')} / {target.Driver}
          </code>
        </Row>
        <Row label={t('gatewayUsageRoute')}>
          <code>
            {reference(d.Route, t)} / {reference(d.Policy, t)}
          </code>
        </Row>
        <Row label={t('gatewayUsageSelection')}>
          <code>{d.SelectionId ?? t('gatewayMissing')}</code> / {d.SelectionOrdinal}
        </Row>
        <Row label={t('gatewayUsageEvidence')}>{word(t, a.DispatchEvidence)}</Row>
        <Row label={t('gatewayUsageDispatched')}>{timestamp(a.DispatchedAtUnixMs, t)}</Row>
        <Row label={t('gatewayUsageStream')}>{timestamp(a.StreamStartedAtUnixMs, t)}</Row>
        <Row label={t('gatewayUsageSettled')}>{timestamp(a.SettledAtUnixMs, t)}</Row>
        <Row label={t('gatewayUsageAccounting')}>
          {accounting ? t(accounting.Pending ? 'gatewayUsagePending' : 'gatewayUsageReconciled') : t('gatewayMissing')}
        </Row>
        <Row label={t('gatewayUsageError')}>
          <code>{[a.ErrorCode, accounting?.Issue].filter(Boolean).join(' / ') || t('gatewayUsageNone')}</code>
        </Row>
      </dl>
      {d.Route && <CandidateDecisions candidates={d.Candidates} t={t} />}
      <h4>{t('gatewayUsageQuantities')}</h4>
      <Quantities value={a.Usage} t={t} />
      {accounting?.ObservedUsage && (
        <>
          <h4>{t('gatewayUsageObserved')}</h4>
          <Quantities value={accounting.ObservedUsage} t={t} />
        </>
      )}
      <h4>{t('gatewayUsageCosts')}</h4>
      {a.Costs?.length ? (
        a.Costs.map((cost, i) => (
          <div key={i}>
            <p>
              {cost.Amount ?? t('gatewayMissing')} {cost.Currency ?? t('gatewayMissing')} · {word(t, cost.Provenance)}
            </p>
            <p>
              {t('gatewayPrices')}: {cost.Prices.map((p) => reference(p, t)).join(', ') || t('gatewayMissing')}
            </p>
            {cost.Lines?.map((line, j) => (
              <p key={j}>
                <code>
                  {reference(line.Price, t)} · {line.Metric}
                </code>
                : {line.Quantity} {line.Unit} → {line.Amount} {cost.Currency} ({line.Rounding}, {line.Precision})
              </p>
            ))}
            {!!cost.MissingMetrics?.length && (
              <p>
                {t('gatewayUsageMissingMetrics')}: {cost.MissingMetrics.join(', ')}
              </p>
            )}
          </div>
        ))
      ) : (
        <p>{t('gatewayMissing')}</p>
      )}
      <h4>{t('gatewayUsagePrices')}</h4>
      {a.PriceSnapshot?.length ? (
        a.PriceSnapshot.map((p) => (
          <p key={`${p.Id}@${p.Revision}`}>
            <code>
              {reference(p, t)} · <InstanceRef value={p.Instance} t={t} /> / {p.Model ?? '*'} · {p.Metric}
            </code>
            <br />
            {p.PricePerUnit} {p.Currency} / {p.Unit}
            <br />
            {timestamp(p.EffectiveFromUnixMs, t)} →{' '}
            {p.EffectiveUntilUnixMs === undefined ? '∞' : timestamp(p.EffectiveUntilUnixMs, t)}
          </p>
        ))
      ) : (
        <p>{t('gatewayMissing')}</p>
      )}
      <h4>{t('gatewayUsageReservations')}</h4>
      <Reservations items={a.Reservations} t={t} />
      <h4>{t('gatewayUsageUnresolved')}</h4>
      <Reservations items={accounting?.UnresolvedReservations} t={t} />
      <h4>{t('gatewayUsageExecution')}</h4>
      <p>
        {a.ExecutionBudget ? (
          <>
            <code>
              {a.ExecutionBudget.AccountId} / {a.ExecutionBudget.ReservationId}
            </code>
            : {a.ExecutionBudget.ReservedOutputTokens} output_tokens
          </>
        ) : (
          t('gatewayUsageNotAttached')
        )}
      </p>
      <h4>{t('gatewayUsageWorkflow')}</h4>
      <p>
        {a.WorkflowBudget ? (
          <>
            <code>
              {a.WorkflowBudget.SessionId} / {a.WorkflowBudget.JobId} / {a.WorkflowBudget.StepId} /{' '}
              {a.WorkflowBudget.ReservationId}
            </code>
            : {a.WorkflowBudget.ReservedOutputTokens} output_tokens
          </>
        ) : (
          t('gatewayUsageNotAttached')
        )}
      </p>
      <Raw value={item} t={t} />
    </details>
  );
}
export function Usage({
  api,
  t,
  report,
  showHeading = true,
}: { api: Api; report: (error: unknown) => void; showHeading?: boolean } & Props) {
  const reader = useMemo(() => new UsageReader(), [api]),
    serial = useRef(0);
  const [filters, setFilters] = useState<Filters>(() => {
    const now = Date.now();
    return {
      from: new Date(now - 86400000).toISOString().slice(0, 16),
      until: new Date(now + 60000).toISOString().slice(0, 16),
      limit: '25',
      instance: '',
      consumer: '',
      call: '',
      state: '',
    };
  });
  const [instances, setInstances] = useState<Data[]>([]);
  useEffect(() => {
    let live = true;
    savedInstances(api)
      .then((items) => {
        if (live) setInstances(items);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [api]);
  const [result, setResult] = useState<UsageResult | null>(null),
    [busy, setBusy] = useState(false),
    [invalid, setInvalid] = useState(false);
  useEffect(() => {
    setResult(null);
    setBusy(false);
    return () => {
      serial.current++;
      reader.invalidate();
    };
  }, [reader]);
  async function load(next = false) {
    let input;
    try {
      input = next && result ? { ...result.query, AfterSequence: result.page.NextSequence } : query(filters);
    } catch {
      setInvalid(true);
      return;
    }
    const request = ++serial.current;
    setBusy(true);
    setInvalid(false);
    try {
      const value = await reader.read(api, input);
      if (value) setResult(value);
    } catch (error) {
      report(error);
    } finally {
      if (request === serial.current) setBusy(false);
    }
  }
  function edit<K extends keyof Filters>(key: K, value: Filters[K]) {
    setFilters((old) => ({ ...old, [key]: value }));
  }
  return (
    <Instances.Provider value={instances}>
      <section className="gateway-usage" aria-label={t('gatewayUsage')}>
        {showHeading && <h2>{t('gatewayUsage')}</h2>}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void load();
          }}
        >
          <div className="gateway-filters">
            <label>
              {t('gatewayUsageStart')}
              <input
                type="datetime-local"
                step="0.001"
                required
                value={filters.from}
                onChange={(e) => edit('from', e.target.value)}
              />
            </label>
            <label>
              {t('gatewayUsageEnd')}
              <input
                type="datetime-local"
                step="0.001"
                required
                value={filters.until}
                onChange={(e) => edit('until', e.target.value)}
              />
            </label>
            <label>
              {t('instance')}
              <Select value={filters.instance} onChange={(e) => edit('instance', e.target.value)}>
                <option value="">{t('gatewayUsageAll')}</option>
                {[...newestInstances(instances).values()]
                  .map((item) => ({ id: String(item.Id), ...instanceName(item) }))
                  .toSorted((x, y) => x.label.localeCompare(y.label) || (x.badge ?? '').localeCompare(y.badge ?? ''))
                  .map((item) => (
                    <option key={item.id} value={item.id} title={item.id}>
                      {item.badge ? `${item.label} · ${item.badge}` : item.label}
                    </option>
                  ))}
              </Select>
            </label>
            <label>
              {t('gatewayUsageConsumer')}
              <input value={filters.consumer} onChange={(e) => edit('consumer', e.target.value)} />
            </label>
            <label>
              {t('gatewayUsageCall')}
              <input value={filters.call} onChange={(e) => edit('call', e.target.value)} />
            </label>
            <label>
              {t('gatewayUsageState')}
              <Select value={filters.state} onChange={(e) => edit('state', e.target.value as Filters['state'])}>
                <option value="">{t('gatewayUsageAll')}</option>
                {states.map((state) => (
                  <option key={state} value={state}>
                    {word(t, state)}
                  </option>
                ))}
              </Select>
            </label>
            <label>
              {t('gatewayUsageLimit')}
              <input
                type="number"
                min="1"
                max="200"
                step="1"
                required
                value={filters.limit}
                onChange={(e) => edit('limit', e.target.value)}
              />
            </label>
          </div>
          <button disabled={busy}>{t('gatewayUsageQuery')}</button>
          {invalid && <p role="alert">{t('gatewayUsageInvalid')}</p>}
        </form>
        {result && (
          <div aria-busy={busy}>
            <p>
              {t('gatewayUsageRange')}: {timestamp(result.query.FromUnixMs, t)} →{' '}
              {timestamp(result.query.UntilUnixMs, t)} ·{' '}
              {result.query.InstanceId ? instanceText(result.query.InstanceId, instances) : t('gatewayUsageAll')} /{' '}
              {result.query.Consumer ?? t('gatewayUsageAll')} / {result.query.CallId ?? t('gatewayUsageAll')} /{' '}
              {result.query.State ? word(t, result.query.State) : t('gatewayUsageAll')}
            </p>
            {result.page.Items.length ? (
              result.page.Items.map((item) => <Attempt key={item.Sequence} item={item} t={t} />)
            ) : (
              <p role="status">{t('gatewayUsageEmpty')}</p>
            )}
            {result.page.NextSequence !== undefined && (
              <button disabled={busy} onClick={() => void load(true)}>
                {t('gatewayNext')}: {result.page.NextSequence}
              </button>
            )}
          </div>
        )}
      </section>
    </Instances.Provider>
  );
}
