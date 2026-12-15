import { useEffect, useState } from 'react';
import type { GatewayBillingRule as Rule, GatewayBillingSettings, GatewayExchangeRate } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { CurrencySelect } from './CurrencySelect.tsx';
import { send } from './client.ts';
import { expiredQuote } from './billing.ts';
import { toast } from '../../app/Toast.tsx';

type Props = { api: Api; t: Translate };
function useQuote(api: Api, from: string, to: string) {
  const [quote, set] = useState<Rule | null>();
  useEffect(() => {
    let live = true;
    set(undefined);
    if (!from || !to || from === to) return;
    const load = () =>
      send<Rule>(api, { operation: 'Billing/Exchange', input: { From: from, To: to } })
        .then((v) => {
          if (live) set(v);
        })
        .catch(() => {
          if (live) set(null);
        });
    void load();
    const refresh = setInterval(load, 300000);
    return () => {
      live = false;
      clearInterval(refresh);
    };
  }, [api, from, to]);
  return quote && quote.From === from && quote.To === to ? quote : quote === null ? null : undefined;
}
function origin(q: Rule) {
  return q.Source + ' · ' + new Date(q.EffectiveFromUnixMs!).toLocaleString();
}
function Value({ t, quote }: { t: Translate; quote?: Rule | null }) {
  return (
    <div className="billing-value">
      {quote ? (
        <>
          <strong>
            1 {quote.From} = {quote.Rate} {quote.To}
          </strong>
          <small>{origin(quote)}</small>
        </>
      ) : (
        <span>{quote === null ? t('billingGap') : t('fxLoading')}</span>
      )}
    </div>
  );
}
export function Exchange({
  api,
  t,
  settings,
  reload,
  report,
}: { settings: GatewayBillingSettings; reload: () => void; report: (e: unknown) => void } & Props) {
  const [from, setFrom] = useState(settings.ReportingCurrency === 'USD' ? 'CNY' : 'USD'),
    [to, setTo] = useState(settings.ReportingCurrency),
    [busy, wait] = useState(false);
  const q = useQuote(api, from, to);
  const prior = settings.Rates.find((r) => r.From === from && r.To === to);
  const current =
    prior &&
    q &&
    prior.Source === q.Source &&
    prior.EffectiveFromUnixMs === q.EffectiveFromUnixMs &&
    prior.Rate === q.Rate;
  async function track() {
    wait(true);
    try {
      await send(api, { operation: 'Billing/Subscribe', input: { From: from, To: to } });
      reload();
      toast(t('configPublished'));
    } catch (e) {
      report(e);
    } finally {
      wait(false);
    }
  }
  return (
    <section className="billing-box">
      <h3>{t('billingRate')}</h3>
      <div className="billing-row">
        <label>
          {t('gatewayRateFrom')}
          <CurrencySelect t={t} value={from} change={setFrom} disabled={busy} />
        </label>
        <button
          type="button"
          aria-label={t('fxReverse')}
          disabled={busy}
          onClick={() => {
            setFrom(to);
            setTo(from);
          }}
        >
          ⇄
        </button>
        <label>
          {t('fxTarget')}
          <CurrencySelect t={t} value={to} change={setTo} disabled={busy} />
        </label>
      </div>
      <div className="billing-row">
        {from !== to ? <Value t={t} quote={q} /> : <span>{t('fxDifferent')}</span>}
        <button
          type="button"
          className="primary"
          disabled={busy || !q || !!current || from === to}
          onClick={() => void track()}
        >
          {t(current ? 'fxEnabled' : 'fxTrack')}
        </button>
      </div>
      <small>{t('fxPolicy')}</small>
      {settings.Rates.map((r) => (
        <div className="billing-line" key={r.From + '-' + r.To}>
          <div>
            <strong>
              1 {r.From} = {r.Rate} {r.To}
            </strong>
            <small>
              {origin(r)} · v{r.Revision}
            </small>
          </div>
          <span>
            {t(expiredQuote(r) ? 'billingGap' : r.EffectiveFromUnixMs! > Date.now() ? 'billingFuture' : 'billingLive')}
          </span>
        </div>
      ))}
    </section>
  );
}
export async function pricedBudget(api: Api, from: string, to: string): Promise<GatewayExchangeRate> {
  if (!from || !to || from === to) throw new Error('Gateway.ExchangeRateMissing');
  const q = await send<Rule>(api, { operation: 'Billing/Exchange', input: { From: from, To: to } });
  return { From: from, Rate: q.Rate!, Source: q.Source + ' ' + new Date(q.EffectiveFromUnixMs!).toISOString() };
}
function BudgetRow({
  api,
  t,
  rate,
  to,
  change,
  remove,
}: Props & { rate: GatewayExchangeRate; to: string; change: (r: GatewayExchangeRate) => void; remove: () => void }) {
  const from = rate.From;
  const q = useQuote(api, from, to);
  return (
    <div className="billing-row">
      <label>
        {t('gatewayRateFrom')}
        <CurrencySelect t={t} value={from} change={(v) => change({ From: v, Rate: '' })} />
      </label>
      {from && from !== to && to ? <Value t={t} quote={q} /> : <span>{t('fxDifferent')}</span>}
      <button type="button" onClick={remove}>
        {t('fxRemove')}
      </button>
    </div>
  );
}
export function BudgetRates({
  api,
  t,
  to,
  rows,
  change,
}: Props & { rows: GatewayExchangeRate[]; to: string; change: (next: GatewayExchangeRate[]) => void }) {
  return (
    <section className="billing-box">
      <h4>{t('gatewayExchangeRates')}</h4>
      {rows.map((r, i) => (
        <BudgetRow
          key={i}
          api={api}
          t={t}
          to={to}
          rate={r}
          change={(v) => change(rows.map((x, j) => (j === i ? v : x)))}
          remove={() => change(rows.filter((_, j) => i !== j))}
        />
      ))}
      <small>{t('fxBudget')}</small>
      <button type="button" onClick={() => change([...rows, { From: '', Rate: '' }])}>
        {t('fxAdd')}
      </button>
    </section>
  );
}
