import test from 'node:test';
import assert from 'node:assert/strict';
import { accumulate, covered, converted, expiredQuote, formatted, review } from '../src/features/gateway/billing.ts';
import { send } from '../src/features/gateway/client.ts';
const features = ['ModelGatewayManagement'];
test('reported amounts use exact decimal arithmetic and never count an estimate twice', () => {
  const t = new Map();
  const cost = { Currency: 'USD', Amount: '2', Conversion: { ReportingCurrency: 'GBP', ReportingAmount: '0.1' } };
  accumulate(t, { Attempt: { Costs: [cost] } });
  accumulate(t, { Attempt: { Costs: [cost] }, Reestimate: { Costs: [{ Amount: '0.2', Currency: 'GBP' }] } });
  assert.equal(formatted(t, '?'), '0.3 GBP');
  accumulate(t, { Attempt: { Costs: [{ Conversion: { ReportingCurrency: 'CNY' } }] } });
  assert.equal(formatted(t, '?'), '0.3 GBP + ?');
  assert.equal(converted('0.000000000000000001', '0.3'), '0.000000000000000001');
});
test('connected model price marks distinguish aliases, real dates, manual lines and expiry', () => {
  const book = {
    Currencies: ['USD'],
    Models: [
      {
        Model: 'gpt',
        Aliases: ['alt'],
        Patterns: ['gpt-*'],
        EffectiveFromUnixMs: 5,
        EffectiveUntilUnixMs: 10,
        Rates: ['Input', 'Output'].map((Metric) => ({ Metric, Amounts: { USD: '1' } })),
      },
    ],
  };
  const mark = (model, at = 6) => covered(book, [], 'a', 'OpenAI', model, 'GBP', at);
  assert.ok(mark('gpt') && mark('alt') && mark('gpt-2026-11-03'));
  assert.ok(!mark('gpt-2026-02-30') && !mark('gpt', 10));
  const rules = ['Input', 'Output'].map((Metric) => ({
    Metric,
    Instance: { Id: 'b' },
    ModelPattern: 'gpu-*',
    PricePerUnit: '0',
    Currency: 'USD',
    EffectiveFromUnixMs: 1,
  }));
  assert.ok(covered(undefined, rules, 'b', 'vLLM', 'gpu-1', 'USD', 2));
  assert.ok(!covered(undefined, rules.slice(0, 1), 'b', 'vLLM', 'gpu-1', 'USD', 2));
});
test('missing price pages preserve the requested range and reject swapped receipts', async () => {
  const query = { FromUnixMs: 1, UntilUnixMs: 100 };
  const api = {
    features,
    request: async (route, input) => ({
      Request: input,
      Groups: [{ Provider: 'DeepSeek', Model: 'flash', Eligible: 1, Missing: 1, Recorded: 0 }],
      ...(input.AfterSequence ? {} : { NextSequence: 2 }),
    }),
  };
  assert.equal((await review(api, query))[0].Eligible, 2);
  await assert.rejects(
    send(
      { features, request: async () => ({ Request: { ...query, Provider: 'other' }, Groups: [] }) },
      { operation: 'Billing/Reestimate', input: query },
    ),
    { code: 'Protocol.Identity' },
  );
});
test('the session controller checks a managed guest and does not infer an online connection', async () => {
  const { sessionOnline } = await import('../src/features/folders/folders.ts');
  assert.equal(await sessionOnline({ request: async () => [] }, 'none'), false);
  await assert.rejects(sessionOnline({ request: async () => [{ Id: 'x' }] }, 'x'));
});

test('Grok fetched items and Seed images keep their own quote quantities', async () => {
  const { requestFor } = await import('../src/features/gateway/priceQuote.ts');
  for (const [Provider, Metric, Unit] of [
    ['Grok', 'XPostsFetched', 'Post'],
    ['Seed', 'ImageOutputMedium', 'Image'],
  ]) {
    const model = { Model: 'model', Rates: [{ Metric, Unit }] };
    const request = requestFor({ Provider }, model, 'USD', 'standard', 42, { [Metric + '/']: '11' });
    assert.equal(request.InputTokens, 0);
    assert.deepEqual(request.AdditionalQuantities, { [Metric]: 11 });
  }
});
test('currency pair quotes reject stale identity and swapped receipts', async () => {
  const q = {
    Kind: 'ExchangeRates',
    Revision: 1,
    From: 'USD',
    To: 'CNY',
    Rate: '7',
    EffectiveFromUnixMs: 1000,
    Source: 'Feed',
  };
  const api = { features, request: async () => q };
  const operation = 'Billing/Exchange';
  assert.deepEqual(await send(api, { operation, input: { From: 'USD', To: 'CNY' } }), q);
  await assert.rejects(send(api, { operation, input: { From: 'CNY', To: 'USD' } }));
});

test('rate previews follow the Host expiry boundary without aging existing contract rates', () => {
  const q = { Source: 'https://exchangerate.fun/', EffectiveFromUnixMs: 1000 };
  assert.equal(expiredQuote(q, 10801000), false);
  assert.equal(expiredQuote(q, 10801001), true);
  assert.equal(expiredQuote({ Source: q.Source }), true);
  assert.equal(expiredQuote({ ...q, Source: 'contract' }, 10801001), false);
});
