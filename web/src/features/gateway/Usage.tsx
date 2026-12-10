import { useEffect, useMemo, useRef, useState } from 'react';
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
import { reference, timestamp, word, query, states, UsageReader } from './usage.ts';
import type { Filters, UsageResult } from './usage.ts';
import { Select } from '../../app/Select.tsx';

type Props = { t: Translate };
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
      {value?.quantities.length ? (
        value.quantities.map((q, i) => (
          <p key={i}>
            <code>{q.metric}</code>: {q.quantity ?? t('gatewayMissing')} {q.unit} · {word(t, q.provenance)}
            {q.includedIn && (
              <>
                {' '}
                · {t('gatewayUsageIncluded')}: <code>{q.includedIn}</code>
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
          <p key={r.id}>
            <code>
              {r.id} · {reference(r.quotaGroup, t)} / {r.limitId}
            </code>
            <br />
            {r.quantity} {r.unit} {r.currency} · <code>{r.metric}</code>
            <br />
            {timestamp(r.periodStartUnixMs, t)} → {timestamp(r.periodEndUnixMs, t)}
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
        {t('gatewayHealth')}: {reference(h.instance, t)}
      </h4>
      <dl>
        <Row label={t('gatewayStatus')}>{word(t, h.health)}</Row>
        <Row label={t('gatewayHealthObserved')}>{timestamp(h.observedAtUnixMs, t)}</Row>
        <Row label={t('gatewayHealthWindow')}>{h.windowSeconds}</Row>
        <Row label={t('gatewayHealthSuccessful')}>{h.successful}</Row>
        <Row label={t('gatewayHealthFailed')}>{h.failed}</Row>
        <Row label={t('gatewayHealthCircuit')}>
          {h.circuitEnabled ? word(t, h.circuit) : t('gatewayHealthDisabled')}
        </Row>
        <Row label={t('gatewayHealthCooldown')}>
          {h.cooldownUntilUnixMs === undefined ? t('gatewayUsageNone') : timestamp(h.cooldownUntilUnixMs, t)}
        </Row>
        <Row label={t('gatewayHealthProbeTime')}>{timestamp(h.lastProbeAtUnixMs, t)}</Row>
        <Row label={t('gatewayHealthProbeResult')}>
          {h.lastProbeOk === undefined
            ? t('gatewayMissing')
            : t(h.lastProbeOk ? 'gatewayHealthYes' : 'gatewayHealthNo')}
        </Row>
        <Row label={t('gatewayHealthInflight')}>{t(h.probeInFlight ? 'gatewayHealthYes' : 'gatewayHealthNo')}</Row>
      </dl>
      <Raw value={h} t={t} />
    </section>
  );
}
const candidateStates = {
  selected: 'gatewayCandidateSelected',
  eligible: 'gatewayCandidateEligible',
  rejected: 'gatewayCandidateRejected',
} as const satisfies Record<GatewayCandidateState, string>;

const rejectionReasons = {
  disabled: 'gatewayRejectionDisabled',
  unauthorized: 'gatewayRejectionUnauthorized',
  locality: 'gatewayRejectionLocality',
  capability: 'gatewayRejectionCapability',
  nativeProfile: 'gatewayRejectionNativeProfile',
  parameters: 'gatewayRejectionParameters',
  context: 'gatewayRejectionContext',
  continuation: 'gatewayRejectionContinuation',
  embeddingFingerprint: 'gatewayRejectionEmbeddingFingerprint',
  quota: 'gatewayRejectionQuota',
  cooldown: 'gatewayRejectionCooldown',
  circuit: 'gatewayRejectionCircuit',
  resource: 'gatewayRejectionResource',
  unready: 'gatewayRejectionUnready',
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
        {candidates.map(({ candidateId, state, reason }) => (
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
  const { attempt: a, call: c, accounting } = item,
    d = a.decision,
    target = d.target;
  return (
    <details className="gateway-attempt">
      <summary>
        <span>
          {timestamp(a.createdAtUnixMs, t)} · {reference(target.instance, t)} · {target.model ?? target.driver}
        </span>
        <span>
          {c.consumer} · {word(t, a.state)} · #{a.number}
        </span>
      </summary>
      <dl>
        <Row label={t('gatewayUsageCall')}>
          <code>{c.callId}</code>
        </Row>
        <Row label={t('gatewayUsageAttempt')}>
          <code>{a.attemptId}</code> / {a.number}
        </Row>
        <Row label={t('gatewayUsageOwner')}>
          {c.owner.kind === 'anonymous' ? (
            t('anonymousSessionOwner')
          ) : (
            <code>{Object.values(c.owner).join(' / ')}</code>
          )}
        </Row>
        <Row label={t('gatewayUsagePurpose')}>{c.purpose}</Row>
        <Row label={t('gatewayUsageTarget')}>
          <code>
            {reference(target.instance, t)} / {target.model ?? t('gatewayMissing')} / {target.driver}
          </code>
        </Row>
        <Row label={t('gatewayUsageRoute')}>
          <code>
            {reference(d.route, t)} / {reference(d.policy, t)}
          </code>
        </Row>
        <Row label={t('gatewayUsageSelection')}>
          <code>{d.selectionId ?? t('gatewayMissing')}</code> / {d.selectionOrdinal}
        </Row>
        <Row label={t('gatewayUsageEvidence')}>{word(t, a.dispatchEvidence)}</Row>
        <Row label={t('gatewayUsageDispatched')}>{timestamp(a.dispatchedAtUnixMs, t)}</Row>
        <Row label={t('gatewayUsageStream')}>{timestamp(a.streamStartedAtUnixMs, t)}</Row>
        <Row label={t('gatewayUsageSettled')}>{timestamp(a.settledAtUnixMs, t)}</Row>
        <Row label={t('gatewayUsageAccounting')}>
          {accounting ? t(accounting.pending ? 'gatewayUsagePending' : 'gatewayUsageReconciled') : t('gatewayMissing')}
        </Row>
        <Row label={t('gatewayUsageError')}>
          <code>{[a.errorCode, accounting?.issue].filter(Boolean).join(' / ') || t('gatewayUsageNone')}</code>
        </Row>
      </dl>
      {d.route && <CandidateDecisions candidates={d.candidates} t={t} />}
      <h4>{t('gatewayUsageQuantities')}</h4>
      <Quantities value={a.usage} t={t} />
      {accounting?.observedUsage && (
        <>
          <h4>{t('gatewayUsageObserved')}</h4>
          <Quantities value={accounting.observedUsage} t={t} />
        </>
      )}
      <h4>{t('gatewayUsageCosts')}</h4>
      {a.costs?.length ? (
        a.costs.map((cost, i) => (
          <div key={i}>
            <p>
              {cost.amount ?? t('gatewayMissing')} {cost.currency ?? t('gatewayMissing')} · {word(t, cost.provenance)}
            </p>
            <p>
              {t('gatewayPrices')}: {cost.prices.map((p) => reference(p, t)).join(', ') || t('gatewayMissing')}
            </p>
            {cost.lines?.map((line, j) => (
              <p key={j}>
                <code>
                  {reference(line.price, t)} · {line.metric}
                </code>
                : {line.quantity} {line.unit} → {line.amount} {cost.currency} ({line.rounding}, {line.precision})
              </p>
            ))}
            {!!cost.missingMetrics?.length && (
              <p>
                {t('gatewayUsageMissingMetrics')}: {cost.missingMetrics.join(', ')}
              </p>
            )}
          </div>
        ))
      ) : (
        <p>{t('gatewayMissing')}</p>
      )}
      <h4>{t('gatewayUsagePrices')}</h4>
      {a.priceSnapshot?.length ? (
        a.priceSnapshot.map((p) => (
          <p key={`${p.id}@${p.revision}`}>
            <code>
              {reference(p, t)} · {reference(p.instance, t)} / {p.model ?? '*'} · {p.metric}
            </code>
            <br />
            {p.pricePerUnit} {p.currency} / {p.unit}
            <br />
            {timestamp(p.effectiveFromUnixMs, t)} →{' '}
            {p.effectiveUntilUnixMs === undefined ? '∞' : timestamp(p.effectiveUntilUnixMs, t)}
          </p>
        ))
      ) : (
        <p>{t('gatewayMissing')}</p>
      )}
      <h4>{t('gatewayUsageReservations')}</h4>
      <Reservations items={a.reservations} t={t} />
      <h4>{t('gatewayUsageUnresolved')}</h4>
      <Reservations items={accounting?.unresolvedReservations} t={t} />
      <h4>{t('gatewayUsageExecution')}</h4>
      <p>
        {a.executionBudget ? (
          <>
            <code>
              {a.executionBudget.accountId} / {a.executionBudget.reservationId}
            </code>
            : {a.executionBudget.reservedOutputTokens} output_tokens
          </>
        ) : (
          t('gatewayUsageNotAttached')
        )}
      </p>
      <h4>{t('gatewayUsageWorkflow')}</h4>
      <p>
        {a.workflowBudget ? (
          <>
            <code>
              {a.workflowBudget.sessionId} / {a.workflowBudget.jobId} / {a.workflowBudget.stepId} /{' '}
              {a.workflowBudget.reservationId}
            </code>
            : {a.workflowBudget.reservedOutputTokens} output_tokens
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
      input = next && result ? { ...result.query, afterSequence: result.page.nextSequence } : query(filters);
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
            <input value={filters.instance} onChange={(e) => edit('instance', e.target.value)} />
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
            {t('gatewayUsageRange')}: {timestamp(result.query.fromUnixMs, t)} → {timestamp(result.query.untilUnixMs, t)}{' '}
            · {result.query.instanceId ?? t('gatewayUsageAll')} / {result.query.consumer ?? t('gatewayUsageAll')} /{' '}
            {result.query.callId ?? t('gatewayUsageAll')} /{' '}
            {result.query.state ? word(t, result.query.state) : t('gatewayUsageAll')}
          </p>
          {result.page.items.length ? (
            result.page.items.map((item) => <Attempt key={item.sequence} item={item} t={t} />)
          ) : (
            <p role="status">{t('gatewayUsageEmpty')}</p>
          )}
          {result.page.nextSequence !== undefined && (
            <button disabled={busy} onClick={() => void load(true)}>
              {t('gatewayNext')}: {result.page.nextSequence}
            </button>
          )}
        </div>
      )}
    </section>
  );
}
