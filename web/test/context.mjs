import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { validateSnapshot, Projection } from '../src/protocol.ts';
import { translator } from '../src/l10n.ts';
import { eventEffect } from '../src/app/events.ts';
const measurement = {
  requestId: 'r',
  binding: { id: 'b', revision: 1 },
  source: 'vllmTokenize',
  inputTokens: 80,
  reservedOutputTokens: 20,
  configuredContextTokens: 128,
  effectiveContextTokens: 100,
  remainingInputTokens: 0,
  fits: true,
};
const snapshot = {
  cursor: '1',
  session: {
    id: 's',
    state: 'active',
    recipe: { id: 'a', revision: 1 },
    workspaceId: 'w',
    createdAt: 'x',
    cursor: '1',
    lifetime: 'persistent',
    activity: 'idle',
  },
  runs: [],
  messages: [],
  approvals: [],
  configSnapshot: sessionSnapshot,
};
test('optional observation survives snapshot validation; malformed source and counts fail', () => {
  assert.equal(validateSnapshot(snapshot).contextMeasurement, undefined);
  assert.deepEqual(validateSnapshot({ ...snapshot, contextMeasurement: measurement }).contextMeasurement, measurement);
  assert.throws(() => validateSnapshot({ ...snapshot, contextMeasurement: { ...measurement, inputTokens: -1 } }));
  assert.throws(() => validateSnapshot({ ...snapshot, contextMeasurement: { ...measurement, source: 'unknown' } }));
  const event = {
    protocolVersion: '2.0',
    sessionId: 's',
    runId: 'r',
    sequence: '2',
    eventId: 's:2',
    type: 'extension.context.measured',
    payload: measurement,
  };
  assert.equal(new Projection('s', '1').accept(event), true);
  assert.throws(() => new Projection('other', '1').accept(event));
});

test('a settings event advances the projection and reloads the snapshot', () => {
  const event = {
    protocolVersion: '2.0',
    sessionId: 's',
    sequence: '2',
    eventId: 's:2',
    type: 'session.settings',
    payload: { revision: 1, controls: { temperature: 0.4 }, instructionsMode: 'append' },
  };
  assert.equal(new Projection('s', '1').accept(event), true);
  assert.equal(eventEffect(event, '1'), 'snapshot');
});
test('all languages identify previous request, tokenizer and estimate independently', () => {
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    assert(t('contextLast'));
    assert(t('contextSourceVllm').includes('vLLM'));
    assert(t('contextSourceEstimate').includes('UTF-8'));
    assert(t('contextSourceVllmRender').includes('vLLM'));
    assert(t('contextSourceVllmLowerBound').includes('vLLM'));
    const detail = t('contextDetail', { input: '80', output: '20', limit: '100', remaining: '0' });
    for (const number of ['80', '20', '100', '0']) assert(detail.includes(number));
  }
});
test('native renderer overflow remains a non-fitting lower bound after reconnect', () => {
  const lower = { ...measurement, source: 'vllmRenderLowerBound', inputTokens: 129, fits: false };
  assert.deepEqual(validateSnapshot({ ...snapshot, contextMeasurement: lower }).contextMeasurement, lower);
  assert.throws(() => validateSnapshot({ ...snapshot, contextMeasurement: { ...lower, fits: true } }));
  assert.throws(() => validateSnapshot({ ...snapshot, contextMeasurement: { ...lower, remainingInputTokens: 1 } }));
  assert.equal(
    validateSnapshot({ ...snapshot, contextMeasurement: { ...measurement, source: 'vllmRender' } }).contextMeasurement
      .source,
    'vllmRender',
  );
});

test('parallel candidate context retains sequence and aggregate bounds after reconnect', () => {
  const parallel = { ...measurement, reservedOutputTokens: 200, sequenceOutputTokens: 20 };
  assert.deepEqual(validateSnapshot({ ...snapshot, contextMeasurement: parallel }).contextMeasurement, parallel);
  assert.throws(() => validateSnapshot({ ...snapshot, contextMeasurement: { ...parallel, sequenceOutputTokens: 0 } }));
  for (const language of ['en', 'zh-Hans', 'la'])
    assert(translator(language)('contextAggregate', { tokens: '200' }).includes('200'));
});

test('logical input sizes must belong to the displayed measurement and are optional for old records', () => {
  const composition = { requestId: 'r', systemBytes: 6, messageBytes: 3, toolExchangeBytes: 0, toolDefinitionBytes: 9 };
  const composed = { ...snapshot, contextMeasurement: measurement, contextInputComposition: composition };
  assert.deepEqual(validateSnapshot(composed).contextInputComposition, composition);
  assert.throws(() => validateSnapshot({ ...composed, contextMeasurement: { ...measurement, requestId: 'other' } }));
  assert.throws(() =>
    validateSnapshot({ ...composed, contextInputComposition: { ...composition, toolExchangeBytes: -1 } }),
  );
  assert.throws(() => validateSnapshot({ ...snapshot, contextInputComposition: composition }));
});
