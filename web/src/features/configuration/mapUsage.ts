import type { Api } from '../../api.ts';
import type { GatewayUsagePage } from '@armillary/protocol';
import { send } from '../gateway/client.ts';
import { accumulate, type Totals } from '../gateway/billing.ts';
import { countCalls, targetKey, type Calls } from './composition.ts';

/** Usage pages read per window: 25 pages of 200 attempts. */
const PAGES = 25;

export async function mapUsage(api: Api, duration: number, signal: AbortSignal) {
  const until = Date.now(),
    counts: Calls = new Map(),
    totals = new Map<string, Totals>(),
    seen = new Set<string>();
  let after: number | undefined,
    partial = false;
  for (let page = 0; ; page++) {
    if (page === PAGES) {
      partial = true;
      break;
    }
    signal.throwIfAborted();
    const result = await send<GatewayUsagePage>(
      api,
      {
        operation: 'Usage/Query',
        input: {
          FromUnixMs: until - duration,
          UntilUnixMs: until,
          Limit: 200,
          ...(after ? { AfterSequence: after } : {}),
        },
      },
      signal,
    );
    signal.throwIfAborted();
    countCalls(result.Items, counts, seen);
    for (const item of result.Items) {
      const target = item.Attempt.Decision.Target.Target;
      if (target.Kind !== 'Model' && target.Kind !== 'Capability') continue;
      const key = targetKey({ kind: target.Kind, id: target.Reference.Id });
      const sum = totals.get(key) ?? new Map<string, bigint>();
      accumulate(sum, item);
      totals.set(key, sum);
    }
    if (!result.NextSequence) break;
    after = result.NextSequence;
  }
  return { counts, totals, partial };
}
