import { driverName } from '../configuration/instanceName.ts';
import { useEffect, useState } from 'react';
import type { GatewayBookModel, GatewayPriceBook, GatewayPriceQuote } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { CurrencySelect } from './CurrencySelect.tsx';
import { send } from './client.ts';
import { decimal, metricLabel } from './rates.ts';
import { metricsFor, requestFor } from './priceQuote.ts';
import './priceBook.css';
import { Segments } from '../inspector/parts.tsx';
import { Currencies, Missing } from './Billing.tsx';
import { Overrides } from './Overrides.tsx';
import { billingSettings, converted, expiredQuote } from './billing.ts';
import type { GatewayBillingSettings } from '@armillary/protocol';

type Props = { api: Api; t: Translate; report: (error: unknown) => void };
const providers = ['OpenAI', 'DeepSeek', 'Gemini', 'Seed', 'Grok', 'Meta'] as const;
function localTime() {
  const date = new Date();
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}

export function PriceBook(props: Props) {
  const tabs = ['billingPublic', 'billingRules', 'billingFx', 'billingHistory'] as const;
  const [page, choose] = useState<(typeof tabs)[number]>('billingPublic');
  return (
    <section className="price-book">
      <Segments
        label={props.t('gatewayPriceBook')}
        items={tabs.map((k) => [k, props.t(k)] as const)}
        value={page}
        choose={choose}
      />
      {page === 'billingPublic' ? (
        <Public {...props} />
      ) : page === 'billingFx' ? (
        <Currencies {...props} />
      ) : page === 'billingRules' ? (
        <Overrides {...props} />
      ) : (
        <Missing {...props} />
      )}
    </section>
  );
}
function Public({ api, t, report }: Props) {
  const [provider, setProvider] = useState<string>(providers[0]);
  const [book, setBook] = useState<GatewayPriceBook>();
  const [selected, setSelected] = useState('');
  useEffect(() => {
    let active = true;
    setBook(undefined);
    send<GatewayPriceBook>(api, { operation: 'PriceBooks/Read', input: { Provider: provider } })
      .then((value) => {
        if (active) {
          setBook(value);
          setSelected(value.Models[0]!.Model);
        }
      })
      .catch((error) => {
        if (active) report(error);
      });
    return () => {
      active = false;
    };
  }, [api, provider]);
  const model = book?.Models.find((entry) => entry.Model === selected);
  return (
    <section className="price-book">
      <div className="book-fields">
        <label>
          {t('bookProvider')}
          <Select aria-label={t('bookProvider')} value={provider} onChange={(e) => setProvider(e.target.value)}>
            {providers.map((p) => (
              <option key={p} value={p}>
                {driverName(p)}
              </option>
            ))}
          </Select>
        </label>
        {book && book.Provider === provider && (
          <label>
            {t('capabilityModel')}
            <Select aria-label={t('capabilityModel')} value={selected} onChange={(e) => setSelected(e.target.value)}>
              {book.Models.map((entry) => (
                <option key={entry.Model}>{entry.Model}</option>
              ))}
            </Select>
          </label>
        )}
      </div>
      {book && book.Provider === provider && model && (
        <Estimate key={provider + model.Model} {...{ book, model, api, t, report }} />
      )}
    </section>
  );
}

function Estimate({ api, t, book, model, report }: Props & { book: GatewayPriceBook; model: GatewayBookModel }) {
  const [s, settings] = useState<GatewayBillingSettings>();
  useEffect(() => {
    let live = true;
    const refresh = () =>
      billingSettings(api)
        .then((x) => {
          if (live) settings(x);
        })
        .catch((error) => {
          if (live) {
            settings(undefined);
            report(error);
          }
        });
    void refresh();
    const interval = setInterval(refresh, 300000);
    return () => {
      live = false;
      clearInterval(interval);
    };
  }, [api]);
  const [currency, setCurrency] = useState(book.Currencies.includes('USD') ? 'USD' : book.Currencies[0]!);
  const [region, setRegion] = useState('global');
  const [tier, setTier] = useState('standard');
  const [time, setTime] = useState(localTime);
  const [counts, setCounts] = useState<Record<string, string>>({ 'Input/': '10000', 'Output/': '1000' });
  const [quote, setQuote] = useState<GatewayPriceQuote>();
  const fx = s?.CurrentRates.find((r) => r.From === currency && r.To === s.ReportingCurrency && !expiredQuote(r));
  const modes = [...new Set(model.Rates.map((r) => (r.When?.Batch ? 'batch' : (r.When?.ServiceTier ?? 'standard'))))];
  const mode = modes.includes(tier) ? tier : 'standard';
  const at = new Date(time).getTime();
  const request = requestFor(book, model, currency, mode, at, counts);
  const regional = model.Rates.some((r) => r.When?.Region === 'us');
  if (request && regional) request.Region = region === 'us' ? 'us' : 'global';
  const validTime = Number.isFinite(at) && at >= 0;
  const signature = JSON.stringify(request);
  useEffect(() => {
    let active = true;
    setQuote(undefined);
    if (!validTime || !request) return;
    const timer = setTimeout(() => {
      send<GatewayPriceQuote>(api, { operation: 'PriceBooks/Quote', input: { ...request } })
        .then((value) => {
          if (active) setQuote(value);
        })
        .catch((error) => {
          if (active) report(error);
        });
    }, 180);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [api, signature, validTime]);
  const issue = !validTime
    ? 'bookPeriod'
    : !request
      ? 'bookCountError'
      : quote?.Unavailable === 'Calendar'
        ? 'bookCalendar'
        : quote?.Unavailable === 'Model'
          ? 'bookPeriod'
          : quote?.Unavailable
            ? 'bookNoRate'
            : undefined;
  return (
    <>
      <div className="book-fields">
        <label>
          {t('gatewayFieldCurrency')}
          <CurrencySelect
            t={t}
            options={book.Currencies}
            value={currency}
            change={setCurrency}
            disabled={book.Currencies.length === 1}
          />
        </label>
        {regional && (
          <label>
            {t('fxRegion')}
            <Select value={region} onChange={(e) => setRegion(e.target.value)}>
              <option value="global">{t('fxGlobal')}</option>
              <option value="us">{t('fxUs')}</option>
            </Select>
          </label>
        )}
        {modes.length > 1 && (
          <label>
            {t('bookTier')}
            <Select aria-label={t('bookTier')} value={mode} onChange={(e) => setTier(e.target.value)}>
              {modes.map((name) => (
                <option key={name} value={name}>
                  {name === 'standard' ? t('bookStandard') : name === 'batch' ? t('bookBatch') : name}
                </option>
              ))}
            </Select>
          </label>
        )}
        <label>
          {t('bookAt')}
          <input type="datetime-local" value={time} onChange={(e) => setTime(e.target.value)} />
        </label>
      </div>
      <div className="book-table">
        <div className="book-row book-legend">
          <span>{t('gatewayFieldMetric')}</span>
          <span>{t('bookCount')}</span>
          <span>{t('gatewayFieldPricePerUnit')}</span>
          <span>{t('gatewayUsageCost')}</span>
        </div>
        {metricsFor(model).map(({ metric, key, ttl, unit }) => {
          const line = quote?.Lines.find((row) => row.Metric === metric && row.CacheTtl === ttl);
          const name =
            metric === 'Input'
              ? t('bookUncached')
              : metric === 'WebFetch'
                ? t('nativeToolWebFetch')
                : metricLabel(metric, t);
          const label = ttl ? name + ' · ' + ttl : name;
          const price = line && (line.Per === 1000 ? decimal(line.Price, -3) : line.Price);
          return (
            <div className="book-row" key={key}>
              <span>{label}</span>
              <input
                type="number"
                min="0"
                step="1"
                aria-label={label}
                value={counts[key] ?? '0'}
                onChange={(e) => setCounts({ ...counts, [key]: e.target.value })}
              />
              <span>
                {price ?? '—'}
                <small>
                  {t(
                    unit === 'Token'
                      ? 'rateTokens'
                      : unit === 'Image'
                        ? 'fxImage'
                        : unit === 'Post'
                          ? 'fxPost'
                          : unit === 'Profile'
                            ? 'fxProfile'
                            : 'rateRequests',
                  )}
                </small>
              </span>
              <strong>{line?.Amount ?? '—'}</strong>
            </div>
          );
        })}
        <div className="book-total" aria-live="polite">
          <span>{t('bookQuote')}</span>
          {issue ? (
            <span>{t(issue)}</span>
          ) : (
            <strong>
              {currency} {quote?.Total ?? '—'}
            </strong>
          )}
        </div>
      </div>
      {s && quote?.Total && currency !== s.ReportingCurrency && (
        <div className="billing-line">
          <span>
            {t('billingReport')} · {s.ReportingCurrency}
          </span>
          <strong>{fx?.Rate ? converted(quote.Total, fx.Rate) + ' · v' + fx.Revision : t('billingGap')}</strong>
        </div>
      )}
      <footer>
        <span>{t('bookNotice')}</span>
        <span>
          {t('bookChecked', { Date: model.CheckedOn })} · v{book.Revision}
        </span>
        <a
          href={model.Sources[book.Provider === 'DeepSeek' && currency === 'CNY' ? 1 : 0]}
          target="_blank"
          rel="noopener noreferrer"
        >
          {t('bookSource')}
        </a>
      </footer>
    </>
  );
}
