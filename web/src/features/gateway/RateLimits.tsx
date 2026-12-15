import { useEffect, useState } from 'react';
import type { GatewayRateLimit, GatewayRateReading } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { Api } from '../../api.ts';
import { Icon } from '../../app/Menu.tsx';
import { activeRate } from './client.ts';
import { configDefinitions } from '../../configSchemas.ts';

const measures = [
  ['RequestsPerMinute', 'gatewayRequestsMinute'],
  ['InputTokensPerMinute', 'gatewayInputMinute'],
  ['OutputTokensPerMinute', 'gatewayOutputMinute'],
  ['Concurrent', 'gatewayConcurrent'],
] as const;

export function RateFields({
  t,
  value,
  change,
}: {
  t: Translate;
  value?: GatewayRateLimit;
  change: (next: GatewayRateLimit | undefined) => void;
}) {
  return (
    <div className="rate-fields rate-numbers" role="group" aria-label={t('gatewayRateLimits')}>
      {measures.map(([key, label]) => {
        const range = (
          configDefinitions.GatewayRateLimit as {
            properties: Record<keyof GatewayRateLimit, { minimum: number; maximum: number }>;
          }
        ).properties[key];
        return (
          <label className="setting-number" key={key}>
            {t(label)}
            <input
              type="number"
              step={1}
              min={range.minimum}
              max={range.maximum}
              placeholder={t('gatewayUnlimited')}
              value={value?.[key] ?? ''}
              onChange={(e) => {
                const next = { ...value };
                if (e.target.value === '') delete next[key];
                else next[key] = e.target.valueAsNumber;
                change(Object.keys(next).length ? next : undefined);
              }}
            />
          </label>
        );
      })}
    </div>
  );
}

export function RateSummary({ t, value }: { t: Translate; value: GatewayRateLimit }) {
  return (
    <>
      {measures.map(
        ([key, label]) =>
          value[key] !== undefined && (
            <div key={key}>
              <dt>{t(label)}</dt>
              <dd>{value[key]}</dd>
            </div>
          ),
      )}
    </>
  );
}

export function RateUsage({
  api,
  t,
  id,
  policyId,
  revision,
  report,
}: {
  api: Api;
  t: Translate;
  id: string;
  report: (error: unknown) => void;
} & ({ policyId: string; revision: number } | { policyId?: never; revision?: never })) {
  const [reading, setReading] = useState<GatewayRateReading>();
  const [refresh, setRefresh] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const policy = policyId === undefined ? undefined : { Id: policyId, Revision: revision };
    void activeRate(api, id, policy, signal).then(
      (item) => {
        if (!signal.aborted) setReading(item);
      },
      (error) => {
        if (!signal.aborted) {
          setReading(undefined);
          report(error);
        }
      },
    );
    return () => controller.abort();
  }, [api, id, policyId, revision, refresh]);
  if (!reading) return null;
  const { Rate, Usage } = reading;
  if (!measures.some(([key]) => Rate[key] !== undefined && Usage[key] > 0)) return null;
  return (
    <section className="rate-readings" aria-label={t('gatewayUsage')}>
      <div className="rate-heading">
        <h3>{t('gatewayUsage')}</h3>
        <button
          type="button"
          className="icon-button"
          aria-label={t('refresh')}
          title={t('refresh')}
          onClick={() => setRefresh((n) => n + 1)}
        >
          <Icon name="refresh" />
        </button>
      </div>
      <div className="rate-numbers">
        {measures.map(([key, label]) => {
          const limit = Rate[key];
          if (limit === undefined) return null;
          return (
            <div key={key} className="rate-measure" data-full={Usage[key] >= limit}>
              <span>{t(label)}</span>
              <b>
                {Usage[key]} / {limit}
              </b>
              <progress aria-label={t(label)} value={Usage[key]} max={limit} />
            </div>
          );
        })}
      </div>
    </section>
  );
}
