import type { GatewayBookModel, GatewayPriceBook, GatewayPriceQuoteRequest } from '@armillary/protocol';

export function metricsFor(model: GatewayBookModel) {
  const seen = new Set<string>();
  return model.Rates.flatMap(({ Metric, Unit, When }) => {
    const ttl = When?.CacheTtl;
    const key = [Metric, ttl].join('/');
    if (seen.has(key)) return [];
    seen.add(key);
    return [{ key, metric: Metric, unit: Unit, ttl }];
  });
}

// Rows in the editor are disjoint. The gateway takes total input including both kinds of cache use.
export function requestFor(
  book: GatewayPriceBook,
  model: GatewayBookModel,
  currency: string,
  tier: string,
  at: number,
  counts: Record<string, string>,
): GatewayPriceQuoteRequest | null {
  const request: GatewayPriceQuoteRequest = {
    Provider: book.Provider,
    Model: model.Model,
    AtUnixMs: at,
    Currency: currency,
    Batch: tier === 'batch',
    RequestedTier: tier === 'batch' ? 'standard' : tier,
    InputTokens: 0,
    OutputTokens: 0,
  };
  for (const { key, metric, ttl } of metricsFor(model)) {
    const n = Number(counts[key] ?? '0');
    if (!Number.isSafeInteger(n) || n < 0) return null;
    if (metric === 'Input' || metric === 'CacheRead' || metric === 'CacheWrite') request.InputTokens += n;
    if (metric === 'Output') request.OutputTokens = n;
    if (metric === 'CacheRead') request.CacheReadTokens = n;
    if (metric === 'CacheWrite' && ttl && n) (request.CacheWrites ??= []).push({ CacheTtl: ttl, Tokens: n });
    if (metric === 'WebSearch') request.WebSearchRequests = n;
    if (n && !['Input', 'Output', 'CacheRead', 'CacheWrite', 'WebSearch', 'WebFetch'].includes(metric))
      (request.AdditionalQuantities ??= {})[metric] = n;
    if (metric === 'WebFetch') request.WebFetchRequests = n;
  }
  return Number.isSafeInteger(request.InputTokens) ? request : null;
}
