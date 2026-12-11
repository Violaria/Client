import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { validateSnapshot } from '../src/protocol.ts';
import { translator } from '../src/l10n.ts';
import { reference, base, resolve } from '../src/features/configuration/schema.ts';
const memory = {
  SessionId: 's',
  RunId: 'r',
  LoadedAt: 'now',
  Indexes: [
    {
      Memory: 'project',
      Space: { Id: 'notes', Revision: 1 },
      Revision: 0,
      Exists: false,
      SourceSha256: '0'.repeat(64),
      LoadedSha256: '0'.repeat(64),
      SourceBytes: 0,
      Content: '',
      Truncated: false,
    },
  ],
};
const snapshot = {
  Session: {
    Id: 's',
    State: 'Active',
    Recipe: { Id: 'agent', Revision: 1 },
    WorkspaceId: 'w',
    CreatedAt: 'now',
    Cursor: '1',
    Lifetime: 'Persistent',
    Activity: 'Idle',
  },
  Cursor: '1',
  Messages: [],
  Runs: [{ Id: 'r', SessionId: 's', State: 'Completed', CreatedAt: 'now' }],
  Approvals: [],
  ConfigSnapshot: sessionSnapshot,
  MemoryContext: memory,
};
test('recall observation rejects foreign owners and invalid bounds after reconnect', () => {
  assert.deepEqual(validateSnapshot(JSON.parse(JSON.stringify(snapshot))).MemoryContext, memory);
  for (const change of [{ SessionId: 'other' }, { RunId: 'other' }])
    assert.throws(() => validateSnapshot({ ...snapshot, MemoryContext: { ...memory, ...change } }), {
      code: 'Protocol.Identity',
    });
  assert.throws(() => validateSnapshot({ ...snapshot, MemoryContext: { ...memory, Indexes: [] } }), {
    code: 'Protocol.Invalid',
  });
});
test('memory forms reference versioned spaces and three locales render recall evidence', () => {
  assert.equal(reference('Recipes', ['Memory', 'Bindings', 'project', 'Space']), 'MemorySpaces');
  const schema = base('MemorySpaces');
  assert(resolve(schema.schema, schema.root).required.includes('WorkspaceIds'));
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    const text = t('memoryIndex', { Alias: 'project', Space: 'notes@1', Revision: '2', Bytes: '300' });
    for (const word of ['project', 'notes@1', '2', '300']) assert(text.includes(word));
    assert(t('memoryTruncated'));
    assert(t('memoryMissing'));
  }
});
