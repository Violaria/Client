import type { ServiceDirectory } from '@armillary/protocol';
import { services } from '../configuration/services.ts';
import { serviceOptions } from './serviceOptions.tsx';
import { createContext, useContext, useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import type {
  GatewayAttemptState,
  GatewayAttemptView,
  GatewayCandidateDecision,
  GatewayCandidateState,
  GatewayHealthView,
  GatewayRejection,
  GatewayReservation,
  GatewayUsage,
  GatewayUsagePage,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { reference, savedInstances, timestamp, word, states, spent, tensorUsage } from './usage.ts';
import { send } from './client.ts';
import { metricLabel } from './rates.ts';
import { Icon, Menu } from '../../app/Menu.tsx';
import { Segments } from '../inspector/parts.tsx';
import { Select } from '../../app/Select.tsx';
import type { Data } from '../configuration/editor.ts';
import { driverName, instanceText } from '../configuration/instanceName.ts';
import { Vacant } from '../../app/Placeholder.tsx';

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

export const rejectionReasons = {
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
    target = d.Target,
    tensor = tensorUsage(item, t);
  return (
    <details className="gateway-attempt">
      <summary>
        <span
          className={`state-dot ${failed(item) ? 'bad' : a.State === 'Settled' ? 'good' : a.State === 'Cancelled' ? '' : 'run'}`}
          role="img"
          aria-label={word(t, a.State)}
          title={word(t, a.State)}
        />
        <span className="usage-model">
          <strong>{target.Model ?? driverName(target.Driver)}</strong>
          <small>
            <InstanceRef value={target.Instance} t={t} />
          </small>
        </span>
        <span className="usage-consumer">{c.Consumer}</span>
        {a.ErrorCode ? (
          <code className="usage-fault">{a.ErrorCode}</code>
        ) : tensor !== undefined ? (
          <span className="usage-requests">{tensor}</span>
        ) : (
          <span>
            {a.Usage && `${compact.format(amount(item, 'Input'))} → ${compact.format(amount(item, 'Output'))}`}
          </span>
        )}
        <time>{timestamp(a.CreatedAtUnixMs, t)}</time>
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
            <InstanceRef value={target.Instance} t={t} /> / {target.Model ?? t('gatewayMissing')} /{' '}
            {driverName(target.Driver)}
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
      {item.Reestimate && (
        <p>
          {t('billingAdded')} · {timestamp(item.Reestimate.AtUnixMs, t)}
        </p>
      )}
      {(item.Reestimate?.Costs ?? a.Costs)?.length ? (
        (item.Reestimate?.Costs ?? a.Costs ?? []).map((cost, i) => (
          <div key={i}>
            <p>
              {cost.Amount ?? t('gatewayMissing')} {cost.Currency ?? t('gatewayMissing')} · {word(t, cost.Provenance)}
            </p>
            {cost.Conversion && (
              <div className="billing-conversion">
                <span>
                  {t('billingCurrency')} · {cost.Conversion.BillingAmount ?? t('billingGap')}{' '}
                  {cost.Conversion.BillingCurrency}
                </span>
                <strong>
                  {t('billingReport')} · {cost.Conversion.ReportingAmount ?? t('billingGap')}{' '}
                  {cost.Conversion.ReportingCurrency}
                </strong>
                {cost.Conversion.Rates.map((r) => (
                  <small key={r.From + '-' + r.To}>
                    {r.From} → {r.To} · {r.Rate} · {r.Source} · v{r.Revision}
                  </small>
                ))}
              </div>
            )}
            {cost.Lines?.length ? (
              cost.Lines.map((line, j) => (
                <div className="usage-charge" key={j}>
                  <strong>{metricLabel(line.Metric, t)}</strong>
                  <span>
                    {line.Amount} {cost.Currency}
                  </span>
                  <small>
                    {line.Quantity} {line.Unit}
                    {line.Source && <> × {line.Source.PricePerUnit}</>} · {line.Rounding} ({line.Precision})
                  </small>
                  <small>
                    {line.Source && (
                      <>
                        {t(
                          line.Source.Kind === 'Book'
                            ? 'gatewayPriceBook'
                            : line.Source.Kind === 'Instance'
                              ? 'instance'
                              : 'bookProvider',
                        )}{' '}
                        ·{' '}
                      </>
                    )}
                    {line.Source?.Kind !== 'Book' && (
                      <>
                        {line.Price.Id} · v{line.Price.Revision}
                      </>
                    )}
                    {line.Source?.MatchedModel && (
                      <>
                        {line.Source.Kind !== 'Book' && ' · '}
                        {line.Source.MatchedModel} · v{line.Source.BookRevision}
                      </>
                    )}
                    {line.Source?.Multiplier && <> × {line.Source.Multiplier}</>}
                    {line.Source?.When?.Schedule && <> · {line.Source.When.Schedule}</>}
                    {line.Source?.When?.InputAtLeast !== undefined && <> · ≥ {line.Source.When.InputAtLeast}</>}
                    {line.Source?.When?.ServiceTier && <> · {line.Source.When.ServiceTier}</>}
                    {line.Source?.When?.CacheTtl && <> · {line.Source.When.CacheTtl}</>}
                    {line.Source?.When?.Batch && <> · {t('bookBatch')}</>}
                  </small>
                </div>
              ))
            ) : (
              <p>
                {t('gatewayPrices')}: {cost.Prices.map((p) => reference(p, t)).join(', ') || t('gatewayMissing')}
              </p>
            )}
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
      {item.Reestimate && (
        <p>
          {t('billingOriginal')} · {a.Costs?.map((c) => word(t, c.Provenance)).join(', ') || t('gatewayMissing')}
        </p>
      )}
      <h4>{t('gatewayUsagePrices')}</h4>
      {a.PricePlan?.Book && (
        <p>
          {t('gatewayPriceBook')} · {driverName(a.PricePlan.Book.Provider)} / {a.PricePlan.Book.Models[0]?.Model} · v
          {a.PricePlan.Book.Revision}
        </p>
      )}
      {(a.PricePlan?.RequestedTier || a.Usage?.ReportedTier) && (
        <p>
          {t('bookTier')} · {[a.PricePlan?.RequestedTier, a.Usage?.ReportedTier].filter(Boolean).join(' → ')}
        </p>
      )}
      {a.PricePlan?.Batch && <p>{t('bookBatch')}</p>}
      {a.PriceSnapshot?.length
        ? a.PriceSnapshot.map((p) => (
            <p key={`${p.Id}@${p.Revision}`}>
              <code>
                {reference(p, t)} · v{p.Revision} ·{' '}
                {p.Instance ? <InstanceRef value={p.Instance} t={t} /> : driverName(p.Provider ?? '')} /{' '}
                {p.Model ?? p.ModelPattern ?? '*'} · {metricLabel(p.Metric, t)}
              </code>
              <br />
              {p.Multiplier ? (
                <>
                  {t('gatewayPriceBook')} × {p.Multiplier}
                </>
              ) : (
                <>
                  {p.PricePerUnit} {p.Currency} / {p.Unit}
                </>
              )}
              {(p.EffectiveFromUnixMs > 0 || p.EffectiveUntilUnixMs !== undefined) && (
                <>
                  <br />
                  {timestamp(p.EffectiveFromUnixMs, t)} →{' '}
                  {p.EffectiveUntilUnixMs === undefined ? '∞' : timestamp(p.EffectiveUntilUnixMs, t)}
                </>
              )}
            </p>
          ))
        : !a.PricePlan?.Book && <p>{t('gatewayMissing')}</p>}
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
/** The window the page reads, with how many columns its calls are counted in. */
const spans = {
  day: { label: 'mapWindowDay', length: 86_400_000, columns: 24 },
  week: { label: 'mapWindowWeek', length: 7 * 86_400_000, columns: 14 },
  month: { label: 'mapWindowMonth', length: 30 * 86_400_000, columns: 30 },
} as const;
type Span = keyof typeof spans;
/** Pages of up to 200 attempts read per window. */
const PAGES = 60;
/** Models listed before the rest are asked for. */
const RANKED = 8;
/** The caller the Host tests instances as. */
const PROBE = 'Host.Probe';
/** Attempts listed at once. */
const LISTED = 40;

const compact = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 });
const failed = (item: GatewayAttemptView) => !!item.Attempt.ErrorCode || item.Attempt.State === 'Uncertain';
const amount = (item: GatewayAttemptView, metric: string) =>
  Number(item.Attempt.Usage?.Quantities.find((entry) => entry.Metric === metric)?.Quantity ?? 0);
/** The calls of a window over time, with those that failed on top. */
function Columns({ t, items, from, span }: { items: readonly GatewayAttemptView[]; from: number; span: Span } & Props) {
  const { length, columns } = spans[span];
  const step = length / columns;
  const counts = Array.from({ length: columns }, () => ({ all: 0, bad: 0 }));
  for (const item of items) {
    const at = counts[Math.min(columns - 1, Math.max(0, Math.floor((item.Attempt.CreatedAtUnixMs - from) / step)))]!;
    at.all++;
    if (failed(item)) at.bad++;
  }
  const top = Math.max(1, ...counts.map((count) => count.all));
  return (
    <div className="usage-columns" role="img" aria-label={t('gatewayUsageCalls')}>
      {counts.map((count, i) => (
        <span
          key={i}
          title={`${timestamp(from + i * step, t)} · ${count.all}${count.bad ? ` · ${t('gatewayUsageFailed')} ${count.bad}` : ''}`}
        >
          <i style={{ height: `${((count.all - count.bad) / top) * 100}%` }} />
          <i className="bad" style={{ height: `${(count.bad / top) * 100}%` }} />
        </span>
      ))}
    </div>
  );
}

/** What calls used: how many in a window, by which model, at what cost, and each attempt. */
export function Usage({ api, t, report }: { api: Api; report: (error: unknown) => void } & Props) {
  const [span, setSpan] = useState<Span>('day');
  const [instance, setInstance] = useState('');
  const [state, setState] = useState<GatewayAttemptState | ''>('');
  const [consumer, setConsumer] = useState('');
  const [call, setCall] = useState('');
  const [directory, setDirectory] = useState<ServiceDirectory>();
  const [instances, setInstances] = useState<Data[]>([]);
  const [read, setRead] = useState<{ items: GatewayAttemptView[]; from: number; span: Span; partial: boolean }>();
  const [shown, setShown] = useState(LISTED);
  const [ranked, setRanked] = useState(RANKED);
  const [busy, setBusy] = useState(false);
  const [round, setRound] = useState(0);
  useEffect(() => {
    let live = true;
    services(api).then(
      (value) => live && setDirectory(value),
      () => live && setDirectory(undefined),
    );
    savedInstances(api).then(
      (items) => live && setInstances(items),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api]);
  useEffect(() => {
    let live = true;
    const until = Date.now() + 60_000;
    const from = until - spans[span].length;
    void (async () => {
      setBusy(true);
      // The newest part of the window first, a column at a time, so that what is left unread is the oldest.
      const step = spans[span].length / spans[span].columns;
      let items: GatewayAttemptView[] = [];
      let pages = 0;
      for (let column = spans[span].columns - 1; column >= 0 && pages < PAGES && live; column--) {
        const part: GatewayAttemptView[] = [];
        let after: number | undefined;
        do {
          const result = await send<GatewayUsagePage>(api, {
            operation: 'Usage/Query',
            input: {
              FromUnixMs: from + column * step,
              UntilUnixMs: from + (column + 1) * step,
              Limit: 200,
              ...(instance ? { InstanceId: instance } : {}),
              ...(state ? { State: state } : {}),
              ...(consumer.trim() ? { Consumer: consumer.trim() } : {}),
              ...(call.trim() ? { CallId: call.trim() } : {}),
              ...(after ? { AfterSequence: after } : {}),
            },
          });
          // The Host's own tests of its instances say nothing of what is used.
          part.push(...result.Items.filter((item) => item.Call.Consumer !== PROBE || consumer.trim() === PROBE));
          after = result.NextSequence;
          // An empty column costs next to nothing to read.
          if (result.Items.length) pages++;
        } while (after && live);
        items = [...items, ...part.reverse()];
        if (live) setRead({ items, from, span, partial: column > 0 && pages >= PAGES });
      }
      if (live) setShown(LISTED);
    })()
      .catch((error: unknown) => live && report(error))
      .finally(() => live && setBusy(false));
    return () => {
      live = false;
    };
  }, [api, span, instance, state, round]);
  const items = read?.items ?? [];
  const models = new Map<string, GatewayAttemptView[]>();
  for (const item of items) {
    const target = item.Attempt.Decision.Target;
    const key = `${instanceText(target.Instance?.Id, instances)}\n${target.Model ?? target.Driver}`;
    models.set(key, [...(models.get(key) ?? []), item]);
  }
  const rows = [...models.values()].sort((a, b) => b.length - a.length);
  const bad = items.filter(failed).length;
  const tokens = (metric: string) => compact.format(items.reduce((sum, item) => sum + amount(item, metric), 0));
  return (
    <Instances.Provider value={instances}>
      <section className="gateway-usage" aria-label={t('gatewayUsage')} aria-busy={busy}>
        <div className="usage-bar">
          <Segments
            label={t('gatewayUsageStart')}
            items={(Object.keys(spans) as Span[]).map((key) => [key, t(spans[key].label)] as const)}
            value={span}
            choose={setSpan}
          />
          <Select aria-label={t('instance')} value={instance} onChange={(event) => setInstance(event.target.value)}>
            <option value="">{t('instancesAll')}</option>
            {serviceOptions(directory, t)}
          </Select>
          <Select
            aria-label={t('gatewayUsageState')}
            value={state}
            onChange={(event) => setState(event.target.value as GatewayAttemptState | '')}
          >
            <option value="">{t('gatewayUsageStates')}</option>
            {states.map((item) => (
              <option key={item} value={item}>
                {word(t, item)}
              </option>
            ))}
          </Select>
          <Menu
            panel
            icon="tune"
            label={t('gatewayUsageFilter')}
            content={
              <form
                className="usage-filter"
                onSubmit={(event) => {
                  event.preventDefault();
                  setRound(round + 1);
                }}
              >
                <label>
                  {t('gatewayUsageConsumer')}
                  <input value={consumer} onChange={(event) => setConsumer(event.target.value)} />
                </label>
                <label>
                  {t('gatewayUsageCall')}
                  <input value={call} onChange={(event) => setCall(event.target.value)} />
                </label>
                <button className="primary">{t('gatewayUsageFilter')}</button>
              </form>
            }
          />
          <button
            type="button"
            className="icon-button"
            aria-label={t('refresh')}
            title={t('refresh')}
            disabled={busy}
            onClick={() => setRound(round + 1)}
          >
            <Icon name="refresh" />
          </button>
        </div>
        {read && (
          <>
            <dl className="usage-tiles">
              <div>
                <dt>{t('gatewayUsageCalls')}</dt>
                <dd>
                  {compact.format(items.length)}
                  {read.partial ? '+' : ''}
                </dd>
              </div>
              <div className={bad ? 'bad' : ''}>
                <dt>{t('gatewayUsageFailed')}</dt>
                <dd>{compact.format(bad)}</dd>
              </div>
              <div>
                <dt>{t('gatewayUsageInput')}</dt>
                <dd>{tokens('Input')}</dd>
              </div>
              <div>
                <dt>{t('gatewayUsageOutput')}</dt>
                <dd>{tokens('Output')}</dd>
              </div>
              <div>
                <dt>{t('gatewayUsageCost')}</dt>
                <dd>{spent(items, t) || '—'}</dd>
              </div>
            </dl>
            <Columns t={t} items={items} from={read.from} span={read.span} />
            {rows.length > 0 && (
              <div className="usage-models">
                {rows.slice(0, ranked).map((list) => {
                  const target = list[0]!.Attempt.Decision.Target;
                  return (
                    <div key={list[0]!.Sequence}>
                      <span className="usage-model">
                        <strong>{target.Model ?? driverName(target.Driver)}</strong>
                        <small>
                          <InstanceRef value={target.Instance} t={t} />
                        </small>
                      </span>
                      <progress max={rows[0]!.length} value={list.length} aria-hidden="true" />
                      <span>{compact.format(list.length)}</span>
                      <span className="usage-cost">{spent(list, t)}</span>
                    </div>
                  );
                })}
                {rows.length > ranked && (
                  <button type="button" className="quiet" onClick={() => setRanked(rows.length)}>
                    {t('inspectMore')}
                  </button>
                )}
              </div>
            )}
            <div className="usage-attempts">
              {items.slice(0, shown).map((item) => (
                <Attempt key={item.Sequence} item={item} t={t} />
              ))}
              {!items.length && <Vacant icon="gauge" label={t('gatewayUsageEmpty')} />}
              {items.length > shown && (
                <button type="button" className="quiet" onClick={() => setShown(shown + LISTED)}>
                  {t('inspectMore')}
                </button>
              )}
            </div>
          </>
        )}
      </section>
    </Instances.Provider>
  );
}
