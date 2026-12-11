import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { modelDelta } from '../src/app/events.ts';
import { ClientState } from '../src/app/state.ts';
import { transientDelivery } from '../src/features/sourceMemory/client.ts';
import { storedLanguage } from '../src/l10n.ts';
import { SseDecoder, validateSnapshot } from '../src/protocol.ts';

const snapshot = {
  Session: {
    Id: 's',
    State: 'Active',
    Recipe: { Id: 'recipe', Revision: 1 },
    WorkspaceId: 'w',
    CreatedAt: '2026-11-05T00:00:00Z',
    Cursor: '1',
    Lifetime: 'Persistent',
    Activity: 'Idle',
  },
  Cursor: '1',
  Messages: [],
  Runs: [],
  Approvals: [],
  ConfigSnapshot: sessionSnapshot,
};
const frame = (kind, data) => new TextEncoder().encode(`event: ${kind}\ndata: ${JSON.stringify(data)}\n\n`);

test('a snapshot whose pinned configuration misses a required member is invalid', () => {
  assert.equal(validateSnapshot(structuredClone(snapshot)).ConfigSnapshot.Recipe.Id, 'recipe');
  const { ToolDefinitions: _toolDefinitions, ...withoutTools } = sessionSnapshot;
  const { Recipe: _recipe, ...withoutRecipe } = sessionSnapshot;
  for (const configSnapshot of [undefined, null, {}, withoutTools, withoutRecipe]) {
    assert.throws(() => validateSnapshot({ ...snapshot, ConfigSnapshot: configSnapshot }), {
      code: 'Protocol.Invalid',
    });
  }
});

test('a stream fault frame without a code is invalid and never takes a substitute code', () => {
  assert.throws(() => new SseDecoder().push(frame('Protocol.Error', { Code: 'Events.Gap', Params: {} })), {
    code: 'Events.Gap',
  });
  for (const data of [{}, { Code: 7 }, { Params: {} }, null, 'Events.Gap']) {
    assert.throws(() => new SseDecoder().push(frame('Protocol.Error', data)), { code: 'Protocol.Invalid' });
  }
});

test('a model delta carries text and is keyed by its Run', () => {
  assert.deepEqual(modelDelta({ Type: 'Model.Text', RunId: 'r', Payload: { Text: 'a' } }), {
    run: 'r',
    field: 'text',
    text: 'a',
  });
  assert.equal(modelDelta({ Type: 'Model.Reasoning', RunId: 'r', Payload: { Text: 'a' } }).field, 'reasoning');
  assert.equal(modelDelta({ Type: 'Model.Text', Payload: { Text: 'a' } }).run, '');
  assert.throws(() => modelDelta({ Type: 'Model.Text', RunId: 'r', Payload: {} }), { code: 'Protocol.Invalid' });
  assert.throws(() => modelDelta({ Type: 'Model.Text', RunId: 'r', Payload: null }), { code: 'Protocol.Invalid' });
});

test('a stored language preference is a registered tag or absent', () => {
  assert.equal(storedLanguage(null), null);
  assert.equal(storedLanguage('zh-Hans'), 'zh-Hans');
  for (const stored of ['', 'EN', 'zh', 'xx', '{}']) {
    assert.throws(() => storedLanguage(stored), { code: 'Submission.Storage' });
  }
});

test('a transient transfer without a Session or a submission key cannot be submitted', () => {
  assert.deepEqual(transientDelivery({ SessionId: 's', SubmissionKey: 'k' }), { session: 's', key: 'k' });
  assert.throws(() => transientDelivery({ SessionId: 's' }), { code: 'Protocol.Invalid' });
  assert.throws(() => transientDelivery({ SubmissionKey: 'k' }), { code: 'Protocol.Invalid' });
});

test('a stored queue or Cron intent without a numeric attempt count is corrupt', () => {
  const values = new Map();
  const storage = {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key),
  };
  const state = new ClientState(storage, 'host', 'tab');
  const intent = { SchemaVersion: 1, Scope: 'host', Session: 's', Key: 'k' };
  for (const attempts of [undefined, '1', -1, 1.5]) {
    storage.setItem(
      state.key('input-pending', 's'),
      JSON.stringify({ ...intent, Attempts: attempts, Request: { Input: 'a' } }),
    );
    assert.throws(() => state.inputPending('s'), { code: 'Submission.Storage' });
    storage.setItem(state.key('cron-pending', 's'), JSON.stringify({ ...intent, Attempts: attempts, Request: {} }));
    assert.throws(() => state.cronPending('s'), { code: 'Submission.Storage' });
  }
});
