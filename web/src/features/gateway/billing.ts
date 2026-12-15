import type {
  GatewayAttemptView,
  GatewayBillingRule,
  GatewayPrice,
  GatewayPriceBook,
  GatewayBillingSettings,
  GatewayPricingRange,
  GatewayPricingReview,
  GatewayPricingGroup,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { send } from './client.ts';

export const supported = ['DeepSeek', 'OpenAI', 'Gemini', 'Grok', 'Meta', 'Seed'];
export const billingSettings = (api: Api) =>
  send<GatewayBillingSettings>(api, { operation: 'Billing/Read', input: {} });
export function expiredQuote(rate: GatewayBillingRule, now = Date.now()) {
  return (
    rate.Source === 'https://exchangerate.fun/' &&
    (rate.EffectiveFromUnixMs === undefined || now - rate.EffectiveFromUnixMs > 3 * 3600_000)
  );
}
export function localDate(ms: number) {
  const date = new Date(ms);
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}
export async function review(api: Api, range: GatewayPricingRange, apply = false) {
  const groups = new Map<string, GatewayPricingGroup>();
  let cursor = 0;
  for (;;) {
    const response = await send<GatewayPricingReview>(api, {
      operation: apply ? 'Billing/Reestimate' : 'Billing/Review',
      input: { ...range, ...(cursor ? { AfterSequence: cursor } : {}) },
    });
    for (const group of response.Groups) {
      const key = JSON.stringify([group.Provider, group.Model]),
        old = groups.get(key);
      groups.set(key, {
        ...group,
        Missing: group.Missing + (old?.Missing ?? 0),
        Eligible: group.Eligible + (old?.Eligible ?? 0),
        Recorded: group.Recorded + (old?.Recorded ?? 0),
      });
    }
    if (!response.NextSequence) return [...groups.values()];
    if (response.NextSequence <= cursor) throw new Error('Protocol.Identity');
    cursor = response.NextSequence;
  }
}
export function covered(
  book: GatewayPriceBook | undefined,
  prices: GatewayPrice[],
  id: string,
  driver: string,
  model: string,
  currency: string,
  now: number,
) {
  const name = book?.Models.find(
    (m) =>
      m.EffectiveFromUnixMs <= now &&
      (m.EffectiveUntilUnixMs ?? Infinity) > now &&
      (m.Model === model ||
        m.Aliases.includes(model) ||
        m.Patterns.some((p) => {
          const prefix = p.slice(0, -1),
            date = model.slice(prefix.length);
          if (!model.startsWith(prefix) || !/^(\d{8}|\d{4}-\d\d-\d\d)$/.test(date)) return false;
          const iso = date.replace(/^(\d{4})(\d\d)(\d\d)$/, '$1-$2-$3');
          return Number.isFinite(Date.parse(iso)) && new Date(iso).toISOString().startsWith(iso);
        })),
  );
  const code = book && !book.Currencies.includes(currency) ? 'USD' : currency;
  return ['Input', 'Output'].every(
    (metric) =>
      name?.Rates.some((r) => r.Metric === metric && r.Amounts[code] !== undefined) ||
      prices.some(
        (p) =>
          (p.Instance?.Id === id || p.Provider === driver) &&
          (!p.Model || p.Model === model) &&
          (!p.ModelPattern || model.startsWith(p.ModelPattern.slice(0, -1))) &&
          p.Metric === metric &&
          p.Currency === code &&
          p.PricePerUnit !== undefined &&
          !p.When &&
          p.EffectiveFromUnixMs <= now &&
          (p.EffectiveUntilUnixMs ?? Infinity) > now,
      ),
  );
}
const scale = 10n ** 18n;
const fixed = (x: string) => {
  const [whole, part = ''] = x.split('.');
  return BigInt(whole!) * scale + BigInt(part.padEnd(18, '0'));
};
const display = (n: bigint) =>
  String(n / scale) + ('.' + String(n % scale).padStart(18, '0')).replace(/0+$/, '').replace(/\.$/, '');
export function converted(value: string, rate: string) {
  return display((fixed(value) * fixed(rate) + scale - 1n) / scale);
}
export type Totals = Map<string, bigint>;
export function accumulate(totals: Totals, item: GatewayAttemptView) {
  for (const cost of item.Reestimate?.Costs ?? item.Attempt.Costs ?? []) {
    const x = cost.Conversion;
    const key = x ? x.ReportingCurrency : cost.Currency,
      amount = x ? x.ReportingAmount : cost.Amount;
    if (key && amount) totals.set(key, (totals.get(key) ?? 0n) + fixed(amount));
    else if (x) totals.set('?', 0n);
  }
}
export function formatted(totals: Totals, gap: string) {
  return [...totals].map(([code, n]) => (code === '?' ? gap : display(n) + ' ' + code)).join(' + ');
}
