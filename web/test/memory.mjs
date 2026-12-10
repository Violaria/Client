import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { validateSnapshot } from '../src/protocol.ts';
import { translator } from '../src/l10n.ts';
import { reference, base, resolve } from '../src/features/configuration/schema.ts';
const memory = {
  sessionId: 's',
  runId: 'r',
  loadedAt: 'now',
  indexes: [
    {
      memory: 'project',
      space: { id: 'notes', revision: 1 },
      revision: 0,
      exists: false,
      sourceSha256: '0'.repeat(64),
      loadedSha256: '0'.repeat(64),
      sourceBytes: 0,
      content: '',
      truncated: false,
    },
  ],
};
const snapshot = {
  session: {
    id: 's',
    state: 'active',
    recipe: { id: 'agent', revision: 1 },
    workspaceId: 'w',
    createdAt: 'now',
    cursor: '1',
    lifetime: 'persistent',
    activity: 'idle',
  },
  cursor: '1',
  messages: [],
  runs: [{ id: 'r', sessionId: 's', state: 'completed', createdAt: 'now' }],
  approvals: [],
  configSnapshot: sessionSnapshot,
  memoryContext: memory,
};
test('recall observation rejects foreign owners and invalid bounds after reconnect', () => {
  assert.deepEqual(validateSnapshot(JSON.parse(JSON.stringify(snapshot))).memoryContext, memory);
  for (const change of [{ sessionId: 'other' }, { runId: 'other' }])
    assert.throws(() => validateSnapshot({ ...snapshot, memoryContext: { ...memory, ...change } }), {
      code: 'protocol.identity',
    });
  assert.throws(() => validateSnapshot({ ...snapshot, memoryContext: { ...memory, indexes: [] } }), {
    code: 'protocol.invalid',
  });
});
test('memory forms reference versioned spaces and three locales render recall evidence', () => {
  assert.equal(reference('recipes', ['memory', 'bindings', 'project', 'space']), 'memorySpaces');
  const schema = base('memorySpaces');
  assert(resolve(schema.schema, schema.root).required.includes('workspaceIds'));
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    const text = t('memoryIndex', { alias: 'project', space: 'notes@1', revision: '2', bytes: '300' });
    for (const word of ['project', 'notes@1', '2', '300']) assert(text.includes(word));
    assert(t('memoryTruncated'));
    assert(t('memoryMissing'));
  }
});
