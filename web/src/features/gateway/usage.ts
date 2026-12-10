import type { GatewayUsagePage, GatewayUsageQuery, GatewayAttemptState } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { send } from './client.ts';

export const states = ['prepared', 'dispatched', 'streaming', 'settled', 'cancelled', 'uncertain'] as const;
export function word(t: Translate, value: string): string {
  const labels = {
    prepared: 'gatewayUsagePrepared',
    dispatched: 'gatewayUsageDispatchedState',
    streaming: 'gatewayUsageStreaming',
    settled: 'gatewayUsageSettledState',
    cancelled: 'gatewayUsageCancelled',
    uncertain: 'gatewayUsageUncertain',
    not_sent: 'gatewayUsageNotSent',
    provider_rejected: 'gatewayUsageRejected',
    may_have_executed: 'gatewayUsageMayExecuted',
    response_accepted: 'gatewayUsageAccepted',
    reported: 'gatewayUsageReported',
    estimated: 'gatewayUsageEstimated',
    unavailable: 'gatewayUsageUnavailable',
    provider_confirmed: 'gatewayUsageConfirmed',
    partial: 'gatewayUsagePartial',
    healthy: 'gatewayHealthHealthy',
    degraded: 'gatewayHealthDegraded',
    unknown: 'gatewayMissing',
    closed: 'gatewayHealthClosed',
    open: 'gatewayHealthOpen',
    half_open: 'gatewayHealthHalfOpen',
  } as const;
  return Object.hasOwn(labels, value) ? t(labels[value as keyof typeof labels]) : value;
}
export function timestamp(value: number | undefined, t: Translate): string {
  if (value === undefined) return t('gatewayMissing');
  return Number.isNaN(new Date(value).valueOf()) ? `${value} ms (Unix)` : formatDate(value, true);
}
/** A configuration by name; the exact version stays in the raw record. */
export function reference(value: { id: string; revision: number } | undefined, t: Translate): string {
  return value ? value.id : t('gatewayMissing');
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
    throw new Failure('gateway.usageInput', 'Invalid UTC interval or page size', true);
  return {
    fromUnixMs,
    untilUnixMs,
    limit,
    ...(filters.instance.trim() ? { instanceId: filters.instance.trim() } : {}),
    ...(filters.consumer.trim() ? { consumer: filters.consumer.trim() } : {}),
    ...(filters.call.trim() ? { callId: filters.call.trim() } : {}),
    ...(filters.state ? { state: filters.state } : {}),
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
      const page = await send<GatewayUsagePage>(api, { operation: 'usage/query', input: { ...request } });
      return epoch === this.epoch ? { query: request, page } : undefined;
    } catch (error) {
      if (epoch === this.epoch) throw error;
      return undefined;
    }
  }
}
