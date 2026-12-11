import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { validateSnapshot, Projection } from '../src/protocol.ts';
import { translator } from '../src/l10n.ts';
import { eventEffect } from '../src/app/events.ts';
const measurement = {
  RequestId: 'r',
  Binding: { Id: 'b', Revision: 1 },
  Source: 'VllmTokenize',
  InputTokens: 80,
  ReservedOutputTokens: 20,
  ConfiguredContextTokens: 128,
  EffectiveContextTokens: 100,
  RemainingInputTokens: 0,
  Fits: true,
};
const snapshot = {
  Cursor: '1',
  Session: {
    Id: 's',
    State: 'Active',
    Recipe: { Id: 'a', Revision: 1 },
    WorkspaceId: 'w',
    CreatedAt: 'x',
    Cursor: '1',
    Lifetime: 'Persistent',
    Activity: 'Idle',
  },
  Runs: [],
  Messages: [],
  Approvals: [],
  ConfigSnapshot: sessionSnapshot,
};
test('optional observation survives snapshot validation; malformed source and counts fail', () => {
  assert.equal(validateSnapshot(snapshot).ContextMeasurement, undefined);
  assert.deepEqual(validateSnapshot({ ...snapshot, ContextMeasurement: measurement }).ContextMeasurement, measurement);
  assert.throws(() => validateSnapshot({ ...snapshot, ContextMeasurement: { ...measurement, InputTokens: -1 } }));
  assert.throws(() => validateSnapshot({ ...snapshot, ContextMeasurement: { ...measurement, Source: 'unknown' } }));
  const event = {
    ProtocolVersion: '3.0',
    SessionId: 's',
    RunId: 'r',
    Sequence: '2',
    EventId: 's:2',
    Type: 'Extension.Context.Measured',
    Payload: measurement,
  };
  assert.equal(new Projection('s', '1').accept(event), true);
  assert.throws(() => new Projection('other', '1').accept(event));
});

test('a settings event advances the projection and reloads the snapshot', () => {
  const event = {
    ProtocolVersion: '3.0',
    SessionId: 's',
    Sequence: '2',
    EventId: 's:2',
    Type: 'Session.Settings',
    Payload: { Revision: 1, Controls: { temperature: 0.4 }, InstructionsMode: 'Append' },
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
    const detail = t('contextDetail', { Input: '80', Output: '20', Limit: '100', Remaining: '0' });
    for (const number of ['80', '20', '100', '0']) assert(detail.includes(number));
  }
});
test('native renderer overflow remains a non-fitting lower bound after reconnect', () => {
  const lower = { ...measurement, Source: 'VllmRenderLowerBound', InputTokens: 129, Fits: false };
  assert.deepEqual(validateSnapshot({ ...snapshot, ContextMeasurement: lower }).ContextMeasurement, lower);
  assert.throws(() => validateSnapshot({ ...snapshot, ContextMeasurement: { ...lower, Fits: true } }));
  assert.throws(() => validateSnapshot({ ...snapshot, ContextMeasurement: { ...lower, RemainingInputTokens: 1 } }));
  assert.equal(
    validateSnapshot({ ...snapshot, ContextMeasurement: { ...measurement, Source: 'VllmRender' } }).ContextMeasurement
      .Source,
    'VllmRender',
  );
});

test('parallel candidate context retains sequence and aggregate bounds after reconnect', () => {
  const parallel = { ...measurement, ReservedOutputTokens: 200, SequenceOutputTokens: 20 };
  assert.deepEqual(validateSnapshot({ ...snapshot, ContextMeasurement: parallel }).ContextMeasurement, parallel);
  assert.throws(() => validateSnapshot({ ...snapshot, ContextMeasurement: { ...parallel, SequenceOutputTokens: 0 } }));
  for (const language of ['en', 'zh-Hans', 'la'])
    assert(translator(language)('contextAggregate', { Tokens: '200' }).includes('200'));
});

test('logical input sizes must belong to the displayed measurement and are optional for old records', () => {
  const composition = { RequestId: 'r', SystemBytes: 6, MessageBytes: 3, ToolExchangeBytes: 0, ToolDefinitionBytes: 9 };
  const composed = { ...snapshot, ContextMeasurement: measurement, ContextInputComposition: composition };
  assert.deepEqual(validateSnapshot(composed).ContextInputComposition, composition);
  assert.throws(() => validateSnapshot({ ...composed, ContextMeasurement: { ...measurement, RequestId: 'other' } }));
  assert.throws(() =>
    validateSnapshot({ ...composed, ContextInputComposition: { ...composition, ToolExchangeBytes: -1 } }),
  );
  assert.throws(() => validateSnapshot({ ...snapshot, ContextInputComposition: composition }));
});
