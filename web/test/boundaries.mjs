import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { modelDelta } from '../src/app/events.ts';
import { ClientState } from '../src/app/state.ts';
import { transientDelivery } from '../src/features/sourceMemory/client.ts';
import { storedLanguage } from '../src/l10n.ts';
import { SseDecoder, validateSnapshot } from '../src/protocol.ts';

const snapshot = {
  session: {
    id: 's',
    state: 'active',
    recipe: { id: 'recipe', revision: 1 },
    workspaceId: 'w',
    createdAt: '2026-11-05T00:00:00Z',
    cursor: '1',
    lifetime: 'persistent',
    activity: 'idle',
  },
  cursor: '1',
  messages: [],
  runs: [],
  approvals: [],
  configSnapshot: sessionSnapshot,
};
const frame = (kind, data) => new TextEncoder().encode(`event: ${kind}\ndata: ${JSON.stringify(data)}\n\n`);

test('a snapshot whose pinned configuration misses a required member is invalid', () => {
  assert.equal(validateSnapshot(structuredClone(snapshot)).configSnapshot.recipe.id, 'recipe');
  const { toolDefinitions: _toolDefinitions, ...withoutTools } = sessionSnapshot;
  const { recipe: _recipe, ...withoutRecipe } = sessionSnapshot;
  for (const configSnapshot of [undefined, null, {}, withoutTools, withoutRecipe]) {
    assert.throws(() => validateSnapshot({ ...snapshot, configSnapshot }), { code: 'protocol.invalid' });
  }
});

test('a stream fault frame without a code is invalid and never takes a substitute code', () => {
  assert.throws(() => new SseDecoder().push(frame('protocol.error', { code: 'events.gap', params: {} })), {
    code: 'events.gap',
  });
  for (const data of [{}, { code: 7 }, { params: {} }, null, 'events.gap']) {
    assert.throws(() => new SseDecoder().push(frame('protocol.error', data)), { code: 'protocol.invalid' });
  }
});

test('a model delta carries text and is keyed by its Run', () => {
  assert.deepEqual(modelDelta({ type: 'model.text', runId: 'r', payload: { text: 'a' } }), {
    run: 'r',
    field: 'text',
    text: 'a',
  });
  assert.equal(modelDelta({ type: 'model.reasoning', runId: 'r', payload: { text: 'a' } }).field, 'reasoning');
  assert.equal(modelDelta({ type: 'model.text', payload: { text: 'a' } }).run, '');
  assert.throws(() => modelDelta({ type: 'model.text', runId: 'r', payload: {} }), { code: 'protocol.invalid' });
  assert.throws(() => modelDelta({ type: 'model.text', runId: 'r', payload: null }), { code: 'protocol.invalid' });
});

test('a stored language preference is a registered tag or absent', () => {
  assert.equal(storedLanguage(null), null);
  assert.equal(storedLanguage('zh-Hans'), 'zh-Hans');
  for (const stored of ['', 'EN', 'zh', 'xx', '{}']) {
    assert.throws(() => storedLanguage(stored), { code: 'submission.storage' });
  }
});

test('a transient transfer without a Session or a submission key cannot be submitted', () => {
  assert.deepEqual(transientDelivery({ sessionId: 's', submissionKey: 'k' }), { session: 's', key: 'k' });
  assert.throws(() => transientDelivery({ sessionId: 's' }), { code: 'protocol.invalid' });
  assert.throws(() => transientDelivery({ submissionKey: 'k' }), { code: 'protocol.invalid' });
});

test('a stored queue or Cron intent without a numeric attempt count is corrupt', () => {
  const values = new Map();
  const storage = {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key),
  };
  const state = new ClientState(storage, 'host', 'tab');
  const intent = { schemaVersion: 1, scope: 'host', session: 's', key: 'k' };
  for (const attempts of [undefined, '1', -1, 1.5]) {
    storage.setItem(state.key('input-pending', 's'), JSON.stringify({ ...intent, attempts, request: { input: 'a' } }));
    assert.throws(() => state.inputPending('s'), { code: 'submission.storage' });
    storage.setItem(state.key('cron-pending', 's'), JSON.stringify({ ...intent, attempts, request: {} }));
    assert.throws(() => state.cronPending('s'), { code: 'submission.storage' });
  }
});
