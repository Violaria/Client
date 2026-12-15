import { accumulate, formatted, type Totals } from './billing.ts';
import type { GatewayAttemptView, GatewayUsagePage, GatewayUsageQuery, GatewayAttemptState } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { send } from './client.ts';
import { route } from '../../routes.ts';
import { object, type Data } from '../configuration/editor.ts';

export const states = ['Prepared', 'Dispatched', 'Streaming', 'Settled', 'Cancelled', 'Uncertain'] as const;
export function word(t: Translate, value: string): string {
  const labels = {
    Prepared: 'gatewayUsagePrepared',
    Dispatched: 'gatewayUsageDispatchedState',
    Streaming: 'gatewayUsageStreaming',
    Settled: 'gatewayUsageSettledState',
    Cancelled: 'gatewayUsageCancelled',
    Uncertain: 'gatewayUsageUncertain',
    NotSent: 'gatewayUsageNotSent',
    ProviderRejected: 'gatewayUsageRejected',
    MayHaveExecuted: 'gatewayUsageMayExecuted',
    ResponseAccepted: 'gatewayUsageAccepted',
    Reported: 'gatewayUsageReported',
    Estimated: 'gatewayUsageEstimated',
    Unavailable: 'gatewayUsageUnavailable',
    ProviderConfirmed: 'gatewayUsageConfirmed',
    Partial: 'gatewayUsagePartial',
    Healthy: 'gatewayHealthHealthy',
    Degraded: 'gatewayHealthDegraded',
    Unknown: 'gatewayMissing',
    Closed: 'gatewayHealthClosed',
    Open: 'gatewayHealthOpen',
    HalfOpen: 'gatewayHealthHalfOpen',
  } as const;
  return Object.hasOwn(labels, value) ? t(labels[value as keyof typeof labels]) : value;
}
export function timestamp(value: number | undefined, t: Translate): string {
  if (value === undefined) return t('gatewayMissing');
  return Number.isNaN(new Date(value).valueOf()) ? `${value} ms (Unix)` : formatDate(value, true);
}
/** A configuration by name; the exact version stays in the raw record. */
export function reference(value: { Id: string; Revision: number } | undefined, t: Translate): string {
  return value ? value.Id : t('gatewayMissing');
}
export type Filters = {
  from: string;
  until: string;
  limit: string;
  instance: string;
  consumer: string;
  call: string;
  state: GatewayAttemptState | '';
};
export function query(filters: Filters): GatewayUsageQuery {
  // datetime-local fields are explicitly UTC; never use the browser's local zone.
  const parse = (text: string) => {
    if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d{1,3})?)?$/.test(text)) return NaN;
    const ms = Date.parse(`${text}Z`);
    return Number.isFinite(ms) && new Date(ms).toISOString().slice(0, 16) === text.slice(0, 16) ? ms : NaN;
  };
  const fromUnixMs = parse(filters.from),
    untilUnixMs = parse(filters.until),
    limit = Number(filters.limit);
  if (
    !Number.isSafeInteger(fromUnixMs) ||
    fromUnixMs < 0 ||
    !Number.isSafeInteger(untilUnixMs) ||
    untilUnixMs <= fromUnixMs ||
    !Number.isInteger(limit) ||
    limit < 1 ||
    limit > 200
  )
    throw new Failure('Gateway.UsageInput', 'Invalid UTC interval or page size', true);
  return {
    FromUnixMs: fromUnixMs,
    UntilUnixMs: untilUnixMs,
    Limit: limit,
    ...(filters.instance.trim() ? { InstanceId: filters.instance.trim() } : {}),
    ...(filters.consumer.trim() ? { Consumer: filters.consumer.trim() } : {}),
    ...(filters.call.trim() ? { CallId: filters.call.trim() } : {}),
    ...(filters.state ? { State: filters.state } : {}),
  };
}
export type UsageResult = { query: GatewayUsageQuery; page: GatewayUsagePage };
// Only the latest request may update the page or its error. A failed page fetch
// retains the last accepted query/cursor; edits never alter a pagination request.
export class UsageReader {
  private epoch = 0;
  invalidate() {
    this.epoch++;
  }
  async read(api: Pick<Api, 'features' | 'request'>, input: GatewayUsageQuery): Promise<UsageResult | undefined> {
    const epoch = ++this.epoch,
      request = structuredClone(input);
    try {
      const page = await send<GatewayUsagePage>(api, { operation: 'Usage/Query', input: { ...request } });
      return epoch === this.epoch ? { query: request, page } : undefined;
    } catch (error) {
      if (epoch === this.epoch) throw error;
      return undefined;
    }
  }
}

/** Every saved revision of every backend instance, by which usage names the instances it shows. */
export async function savedInstances(api: Pick<Api, 'request'>): Promise<Data[]> {
  const items = await api.request(route('ListConfig', { Kind: 'Instances' }));
  return Array.isArray(items) ? items.filter(object) : [];
}

export const spent = (items: readonly GatewayAttemptView[], t: Translate) => {
  const totals: Totals = new Map();
  for (const item of items) accumulate(totals, item);
  return formatted(totals, t('billingGap'));
};

/** Only the ledger knows the settled request count and price. */
export function tensorUsage(item: GatewayAttemptView, t: Translate) {
  const target = item.Attempt.Decision.Target.Target;
  if (target.Kind !== 'Capability' || target.Capability.Id !== 'Tensor.Infer') return;
  const count = item.Attempt.Usage?.Quantities.find((q) => q.Metric === 'Request' && q.Unit === 'Request')?.Quantity;
  if (count === undefined) return t('gatewayMissing');
  return t('gatewayUsageCalls') + ' × ' + count + ' · ' + (spent([item], t) || '—');
}
