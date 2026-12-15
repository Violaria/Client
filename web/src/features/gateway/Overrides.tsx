import { services, inferenceServices, providerGroups } from '../configuration/services.ts';
import type { ServiceDirectory } from '@armillary/protocol';
import { useEffect, useState } from 'react';
import type { GatewayPrice as Price, GatewayPriceCondition } from '@armillary/protocol';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { driverName, instanceName } from '../configuration/instanceName.ts';
import { FormDialog } from '../inspector/parts.tsx';
import { CurrencySelect } from './CurrencySelect.tsx';
import { decimal, metricLabel, quote } from './rates.ts';
import { listAll } from './routing.ts';
import { operationId, publication, send } from './client.ts';
import type { Props } from './Billing.tsx';
import { supported } from './billing.ts';
import type { Data } from '../configuration/editor.ts';

type Catalog = { directory: ServiceDirectory; prices: Price[] };
export function Overrides({ api, t, report }: Props) {
  const [data, set] = useState<Catalog>(),
    [selected, select] = useState('OpenAI'),
    [editing, edit] = useState<Price | null>(),
    [round, refresh] = useState(0);
  useEffect(() => {
    let live = true;
    Promise.all([services(api), listAll(api, 'Prices')])
      .then(([directory, prices]) => {
        if (!live) return;
        set({ directory, prices: prices as unknown as Price[] });
      })
      .catch((e) => {
        if (live) report(e);
      });
    return () => {
      live = false;
    };
  }, [api, round]);
  if (!data) return null;
  const { directory, prices } = data;
  const instances = inferenceServices(directory);
  const groups = providerGroups(directory, [
    ...supported,
    ...prices.flatMap((price) => (price.Provider ? [price.Provider] : [])),
  ]);
  const available = groups.flatMap(({ providers }) => providers);
  const provider = available.includes(selected) ? selected : available[0];
  if (!provider) return <p>{t('gatewayUsageNone')}</p>;
  const owners = instances.filter((i) => i.Driver === provider);
  const rows = prices
    .filter((p) => p.Provider === provider || owners.some((i) => i.Id === p.Instance?.Id))
    .sort((a, b) => (a.Model ?? '').localeCompare(b.Model ?? ''));
  return (
    <section className="billing-box">
      <div className="billing-row">
        <label>
          {t('bookProvider')}
          <Select value={provider} onChange={(e) => select(e.target.value)}>
            {groups.map(({ label, providers }) => (
              <optgroup key={label} label={t(label)}>
                {providers.map((p) => (
                  <option key={p} value={p}>
                    {driverName(p)}
                  </option>
                ))}
              </optgroup>
            ))}
          </Select>
        </label>
        <button type="button" className="primary" onClick={() => edit(null)}>
          {t('billingNew')}
        </button>
      </div>
      <small>{t('billingPriority')}</small>
      {!rows.length && <p>{t('gatewayUsageNone')}</p>}
      {rows.map((p) => {
        const owner = owners.find((i) => i.Id === p.Instance?.Id);
        const conditions = [
          p.When?.ServiceTier,
          p.When?.Schedule,
          p.When?.CacheTtl,
          p.When?.InputAtLeast ? '≥ ' + p.When.InputAtLeast : '',
          p.When?.Batch === undefined ? '' : t(p.When.Batch ? 'bookBatch' : 'billingRegular'),
        ].filter(Boolean);
        return (
          <div className="billing-line" key={p.Id}>
            <div>
              <strong>{p.Model ?? p.ModelPattern ?? t('gatewayUsageAll')}</strong>
              <small>
                {owner ? instanceName(owner).label : t('billingAll')} · v{p.Revision}
              </small>
            </div>
            <div>
              <span>{metricLabel(p.Metric, t)}</span>
              <small>{conditions.join(' · ')}</small>
            </div>
            <div>
              <strong>{p.Multiplier ? '× ' + p.Multiplier : quote(p) + ' ' + p.Currency}</strong>
              <small>{p.Multiplier ? t('gatewayPriceBook') : p.Unit === 'Token' ? t('rateTokens') : p.Unit}</small>
            </div>
            <button type="button" onClick={() => edit(p)}>
              {t('rateEdit')}
            </button>
          </div>
        );
      })}
      {editing !== undefined && (
        <FormDialog wide label={t('billingOverride')} close={() => edit(undefined)}>
          <Editor
            {...{ api, t, report, provider, owners, original: editing }}
            done={() => {
              edit(undefined);
              refresh((n) => n + 1);
            }}
          />
        </FormDialog>
      )}
    </section>
  );
}
function Editor({
  api,
  t,
  report,
  provider,
  owners,
  original: p,
  done,
}: Props & { provider: string; owners: Data[]; original: Price | null; done: () => void }) {
  const [id, change] = useState(p?.Instance?.Id ?? ''),
    [model, name] = useState(p?.Model ?? p?.ModelPattern ?? ''),
    [metric, setMetric] = useState(p?.Metric ?? 'Input'),
    [currency, code] = useState(p?.Currency ?? 'USD'),
    [factor, mode] = useState(!!p?.Multiplier),
    [value, set] = useState(p?.Multiplier ?? (p ? quote(p) : '')),
    [busy, wait] = useState(false);
  const [expanded, expand] = useState(!!p?.When);
  const [tier, setTier] = useState(p?.When?.ServiceTier ?? ''),
    [minimum, min] = useState(p?.When?.InputAtLeast?.toString() ?? ''),
    [batch, batchMode] = useState(p?.When?.Batch?.toString() ?? ''),
    [peak, schedule] = useState(p?.When?.Schedule ?? ''),
    [ttl, cache] = useState(p?.When?.CacheTtl ?? '');
  const metrics = [
    ...new Set([
      'Input',
      'Output',
      'CacheRead',
      'CacheWrite',
      'WebSearch',
      'WebFetch',
      'CodeContainers',
      'CodeExecution',
      'XPostsFetched',
      'XUsersFetched',
      'ImageInput',
      'ImageOutputSmall',
      'ImageOutputMedium',
      'ImageOutputLarge',
      'Video720pOutputTokens',
      'Video1080pOutputTokens',
      'Video4kOutputTokens',
      metric,
    ]),
  ];
  const unit =
    p?.Unit ??
    (metric === 'XPostsFetched'
      ? 'Post'
      : metric === 'XUsersFetched'
        ? 'Profile'
        : metric.startsWith('Image')
          ? 'Image'
          : ['WebSearch', 'WebFetch', 'CodeContainers', 'CodeExecution'].includes(metric)
            ? 'Request'
            : 'Token');
  const amount = decimal(value, !factor && unit === 'Token' ? -6 : 0);
  const valid =
    !!amount &&
    /^(0|[1-9]\d{0,17})(\.\d{1,18})?$/.test(amount) &&
    (!model.trim() || /^[^*]+\*?$/.test(model.trim())) &&
    (!minimum || (Number.isSafeInteger(+minimum) && +minimum > 0));
  async function save() {
    const when: GatewayPriceCondition = {
      ...(tier ? { ServiceTier: tier } : {}),
      ...(batch ? { Batch: batch === 'true' } : {}),
      ...(minimum ? { InputAtLeast: +minimum } : {}),
      ...(peak ? { Schedule: peak } : {}),
      ...(ttl ? { CacheTtl: ttl } : {}),
    };
    const selector = model.trim();
    const draft: Price = p
      ? { ...p }
      : {
          Id: operationId(),
          Revision: 1,
          ...(id ? { Instance: { Id: id } } : { Scope: 'Provider', Provider: provider }),
          ...(selector ? (selector.endsWith('*') ? { ModelPattern: selector } : { Model: selector }) : {}),
          Metric: metric,
          Unit: unit,
          Currency: currency,
          ...(Object.keys(when).length ? { When: when } : {}),
          EffectiveFromUnixMs: 0,
        };
    draft.Revision = (p?.Revision ?? 0) + 1;
    draft.EffectiveFromUnixMs = Date.now();
    delete draft.Multiplier;
    delete draft.PricePerUnit;
    if (factor) draft.Multiplier = amount;
    else draft.PricePerUnit = amount;
    wait(true);
    try {
      await send(api, publication('Prices', draft, p?.Revision ?? 0, operationId()));
      toast(t('configPublished'));
      done();
    } catch (e) {
      report(e);
    } finally {
      wait(false);
    }
  }
  return (
    <div className="billing-stack">
      <div className="book-fields">
        <label>
          {t('instance')}
          <Select value={id} disabled={!!p} onChange={(e) => change(e.target.value)}>
            <option value="">
              {driverName(provider)} · {t('billingAll')}
            </option>
            {owners.map((i) => (
              <option key={String(i.Id)} value={String(i.Id)}>
                {instanceName(i).label}
              </option>
            ))}
          </Select>
        </label>
        <label>
          {t('gatewayFieldMetric')}
          <Select
            value={metric}
            disabled={!!p}
            onChange={(e) => {
              setMetric(e.target.value);
              cache('');
              set('');
            }}
          >
            {metrics.map((m) => (
              <option key={m} value={m}>
                {metricLabel(m, t)}
              </option>
            ))}
          </Select>
        </label>
      </div>
      <label>
        {t('billingSelector')}
        <input value={model} disabled={!!p} onChange={(e) => name(e.target.value)} />
      </label>
      <div className="book-fields">
        <label>
          {t('billingMethod')}
          <Select
            value={factor ? 'factor' : 'fixed'}
            onChange={(e) => {
              mode(e.target.value === 'factor');
              set('');
            }}
          >
            <option value="fixed">{t('billingFixed')}</option>
            {supported.includes(provider) && <option value="factor">{t('billingFactor')}</option>}
          </Select>
        </label>
        <label>
          {t('gatewayFieldCurrency')}
          <CurrencySelect
            t={t}
            value={currency}
            disabled={!!p}
            change={code}
            {...(factor ? { options: provider === 'DeepSeek' ? ['USD', 'CNY'] : ['USD'] } : {})}
          />
        </label>
        <label>
          {factor ? t('billingFactor') : unit === 'Token' ? t('rateTokens') : unit}
          <input
            inputMode="decimal"
            value={value}
            onChange={(e) => set(e.target.value)}
            placeholder={factor ? '0.8' : '0.00'}
          />
        </label>
      </div>
      <button type="button" className="billing-disclosure" aria-expanded={expanded} onClick={() => expand(!expanded)}>
        {t('billingMatch')}
        <span aria-hidden="true">{expanded ? '−' : '+'}</span>
      </button>
      {!expanded && (
        <small>
          {[
            tier,
            minimum ? '≥ ' + minimum : '',
            batch ? t(batch === 'true' ? 'bookBatch' : 'billingRegular') : '',
            peak,
            ttl,
          ]
            .filter(Boolean)
            .join(' · ')}
        </small>
      )}
      {expanded && (
        <div className="book-fields">
          <label>
            {t('bookTier')}
            <Select value={tier} disabled={!!p} onChange={(e) => setTier(e.target.value)}>
              <option value="">{t('gatewayUsageAll')}</option>
              {[...new Set(['standard', 'fast', 'flex', 'priority', tier])].filter(Boolean).map((x) => (
                <option key={x}>{x}</option>
              ))}
            </Select>
          </label>
          <label>
            {t('billingMin')}
            <input type="number" min="1" value={minimum} disabled={!!p} onChange={(e) => min(e.target.value)} />
          </label>
          <label>
            {t('bookBatch')}
            <Select disabled={!!p} value={batch} onChange={(e) => batchMode(e.target.value)}>
              <option value="">{t('gatewayUsageAll')}</option>
              <option value="false">{t('billingRegular')}</option>
              <option value="true">{t('bookBatch')}</option>
            </Select>
          </label>
          {provider === 'DeepSeek' && (
            <label>
              {t('billingSchedule')}
              <Select disabled={!!p} value={peak} onChange={(e) => schedule(e.target.value)}>
                <option value="">{t('gatewayUsageAll')}</option>
                <option value="Peak">{t('billingPeak')}</option>
              </Select>
            </label>
          )}
          {metric === 'CacheWrite' && (
            <label>
              {t('billingCached')}
              <Select disabled={!!p} value={ttl} onChange={(e) => cache(e.target.value)}>
                <option value="">{t('gatewayUsageAll')}</option>
                {['30m', '12h'].map((v) => (
                  <option key={v}>{v}</option>
                ))}
              </Select>
            </label>
          )}
        </div>
      )}
      <button type="button" className="primary" disabled={busy || !valid} onClick={() => void save()}>
        {t('configPublish')}
      </button>
    </div>
  );
}
