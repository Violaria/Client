import type { GatewayPrice, ModelBinding } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

export const metrics = {
  Input: 'rateInput',
  Output: 'rateOutput',
  CacheRead: 'rateRead',
  CacheWrite: 'rateWrite',
  CacheWriteHour: 'rateWriteHour',
  WebSearch: 'nativeToolWebSearch',
  XSearch: 'fxXSearch',
  CodeExecution: 'nativeToolCodeExecution',
  XPostsFetched: 'fxPosts',
  XUsersFetched: 'fxProfiles',
  ImageInput: 'fxReference',
  ImageOutputSmall: 'fxSmall',
  ImageOutputMedium: 'fxMedium',
  ImageOutputLarge: 'fxLarge',
  Video720pOutputTokens: 'fx720',
  Video1080pOutputTokens: 'fx1080',
  Video4kOutputTokens: 'fx4k',
  CodeContainers: 'rateContainer',
} as const;
export function metricLabel(metric: string, t: Translate) {
  return Object.hasOwn(metrics, metric) ? t(metrics[metric as keyof typeof metrics]) : metric;
}
export const unitFor = (key: string) => (key === 'WebSearch' || key === 'CodeContainers' ? 'Request' : 'Token');

// Moving the decimal point as text keeps the Protocol's 18-place fractions exact.
export function decimal(text: string, shift: number) {
  if (!/^\d+(\.\d+)?$/.test(text)) return '';
  const [whole = '', frac = ''] = text.split('.');
  const digits = whole + frac;
  const pos = whole.length + shift;
  const a = (pos <= 0 ? '0' : digits.slice(0, pos).padEnd(pos, '0')).replace(/^0+(?=\d)/, '');
  const b = ('0'.repeat(Math.max(0, -pos)) + digits.slice(Math.max(0, pos))).replace(/0+$/, '');
  return a + (b ? '.' + b : '');
}
export function quote(price: GatewayPrice) {
  return decimal(price.PricePerUnit ?? '', price.Unit === 'Token' ? 6 : 0);
}
export type Line = {
  metric: string;
  unit: string;
  source?: GatewayPrice;
  current?: GatewayPrice;
  original?: GatewayPrice;
};
export function lines(
  currency: string,
  driver: string,
  source: GatewayPrice[],
  prices: GatewayPrice[],
  original: GatewayPrice[],
  sameInstance: boolean,
) {
  const rows = new Map<string, Line>();
  function add(metric: string, unit: string) {
    const key = JSON.stringify([metric, unit]);
    if (!rows.has(key)) rows.set(key, { metric, unit });
    return rows.get(key)!;
  }
  for (const m of ['Input', 'Output', 'CacheRead'])
    add(m, 'Token');
  if (sameInstance) for (const p of source) add(p.Metric, p.Unit);
  for (const p of source)
    if (p.Currency === currency && (sameInstance || rows.has(JSON.stringify([p.Metric, p.Unit]))))
      add(p.Metric, p.Unit).source = p;
  for (const p of original) if (p.Currency === currency) add(p.Metric, p.Unit).original = p;
  for (const p of prices) if (p.Currency === currency) add(p.Metric, p.Unit).current = p;
  return [...rows.values()];
}

export function draft(
  lines: Line[],
  amounts: string[],
  target: ModelBinding,
  currency: string,
  id: () => string,
): GatewayPrice[] | undefined {
  const changes: GatewayPrice[] = [];
  const cache = lines
    .filter(
      (l, i) =>
        l.unit === 'Token' && ['CacheRead', 'CacheWrite', 'CacheWriteHour'].includes(l.metric) && amounts[i]?.trim(),
    )
    .map((l) => l.metric);
  for (const [index, l] of lines.entries()) {
    const amount = amounts[index]?.trim() ?? '';
    if (!amount) {
      if (l.current || (l.unit === 'Token' && ['Input', 'Output'].includes(l.metric))) return;
      continue;
    }
    const rate = decimal(amount, l.unit === 'Token' ? -6 : 0);
    if (!/^\d{1,18}(\.\d{1,18})?$/.test(rate)) return;
    const prior = l.original;
    const base = prior ?? l.source;
    const exclusions = new Set(prior?.ExcludeMetrics ?? []);
    // Preserve other component pricing when copying an existing breakdown.
    if (!prior)
      for (const excluded of l.source?.ExcludeMetrics ?? []) {
        if (lines.some((row, i) => row.metric === excluded && amounts[i]?.trim())) exclusions.add(excluded);
      }
    if (l.metric === 'Input' && l.unit === 'Token') for (const k of cache) exclusions.add(k);
    if (
      prior &&
      decimal(prior.PricePerUnit ?? '', 0) === rate &&
      exclusions.size === (prior.ExcludeMetrics?.length ?? 0)
    )
      continue;
    const existing = prior?.Model !== undefined ? prior : undefined;
    changes.push({
      Id: existing?.Id ?? id(),
      Revision: (existing?.Revision ?? 0) + 1,
      Model: target.ProviderModel,
      Instance: target.Instance,
      Metric: l.metric,
      Unit: l.unit,
      Currency: currency,
      PricePerUnit: rate,
      EffectiveFromUnixMs: 0,
      ...(existing?.EffectiveUntilUnixMs !== undefined ? { EffectiveUntilUnixMs: existing.EffectiveUntilUnixMs } : {}),
      ...(base?.Precision !== undefined ? { Precision: base.Precision } : {}),
      ...(exclusions.size ? { ExcludeMetrics: [...exclusions] } : {}),
    });
  }
  return changes;
}
