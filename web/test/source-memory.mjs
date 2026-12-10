import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import {
  MemoryClient,
  MemoryMutation,
  validateResponse,
  contextOwns,
  defaultPlan,
  defaultRebuild,
  decodeOriginal,
} from '../src/features/sourceMemory/client.ts';
import { Failure, validate, validateSnapshot } from '../src/protocol.ts';
import { ClientState, Submissions } from '../src/app/state.ts';
import { translator, errorText } from '../src/l10n.ts';
import { reference, base, resolve } from '../src/features/configuration/schema.ts';
const access = { archive: { id: 'a', revision: 1 }, workspaceId: 'w' };
const source = {
  space: { authority: 'host', spaceId: 'project' },
  sourceId: 'note',
  revision: 1,
  epoch: 1,
  digest: '0'.repeat(64),
};
const original = {
  source,
  state: 'active',
  actor: 'user',
  provenance: { kind: 'document', recordId: 'note' },
  mediaType: 'text/plain',
  bytes: 5,
};
const input = {
  ...access,
  source: {
    operationId: 'import-once',
    sourceId: 'note',
    expectedRevision: 0,
    actor: 'user',
    provenance: { kind: 'document', recordId: 'note' },
    mediaType: 'text/plain',
    content: '98261',
  },
};
test('memory client validates complete contracts and rejects wrong hosts and operations', async () => {
  let calls = 0;
  const api = {
    hostId: 'host',
    features: ['sourceBackedMemory'],
    request: async () => {
      calls++;
      return original;
    },
  };
  const client = new MemoryClient(api);
  assert.deepEqual(await client.call('sources/import', input), original);
  assert.equal(calls, 1);
  await assert.rejects(client.call('sources/import', { ...input, source: { ...input.source, expectedRevision: -1 } }), {
    code: 'protocol.invalid',
  });
  assert.equal(calls, 1);
  api.request = async () => ({ ...original, source: { ...source, space: { authority: 'other', spaceId: 'project' } } });
  await assert.rejects(client.call('sources/import', input), { code: 'protocol.identity' });
  api.features = [];
  await assert.rejects(client.call('sources/import', input), { code: 'memory.unsupported' });
  validate('MemoryRecallPlan', defaultPlan);
  validate('MemoryRebuildRequest', { ...defaultRebuild, operationId: 'rebuild' });
});
test('uncertain mutation retries the same content and key, and never silently replaces input', async () => {
  const seen = [];
  let fail = true;
  const client = new MemoryClient({
    hostId: 'host',
    features: ['sourceBackedMemory'],
    request: async (target, v) => {
      assert.deepEqual([target.method, target.path], ['POST', '/api/v2/memory/sources/import']);
      seen.push(structuredClone(v));
      if (fail) throw new Failure('connection.failed', 'lost response');
      return original;
    },
  });
  const mutation = new MemoryMutation(client);
  await assert.rejects(mutation.send('sources/import', input));
  assert(mutation.pending);
  await assert.rejects(
    mutation.send('sources/import', { ...input, source: { ...input.source, content: 'replacement' } }),
    { code: 'memory.pending' },
  );
  fail = false;
  await mutation.retry();
  assert.equal(mutation.pending, undefined);
  assert.deepEqual(seen[0], seen[1]);
  await assert.rejects(mutation.send('sources/import', { ...input, source: {} }), { code: 'protocol.invalid' });
  assert.equal(mutation.pending, undefined);
});
test('foreign origins are allowed only inside recipient-bound federation receipts', () => {
  const payload = {
    grantId: 'g',
    exportId: 'e',
    sequence: 1,
    mode: 'durable',
    sourceSpace: { authority: 'local', spaceId: 'personal' },
    destinationSpace: source.space,
  };
  const request = { ...access, packet: { payload } };
  const value = {
    grantId: 'g',
    exportId: 'e',
    sequence: 1,
    mode: 'durable',
    items: [{ origin: { space: payload.sourceSpace }, source: { space: payload.destinationSpace } }],
  };
  validateResponse('federation/receive', request, value, 'host');
  assert.throws(() => validateResponse('federation/receive', request, value, 'different'), {
    code: 'protocol.identity',
  });
  assert.throws(() => validateResponse('federation/receive', request, { ...value, sequence: 2 }, 'host'), {
    code: 'protocol.identity',
  });
  const reordered = {
    ...value,
    items: [
      {
        origin: { space: { spaceId: 'personal', authority: 'local' } },
        source: { space: { spaceId: 'project', authority: 'host' } },
      },
    ],
  };
  validateResponse('federation/receive', request, reordered, 'host');
});
test('source selection survives reload and rejects private or foreign Run ownership', () => {
  const context = {
    sessionId: 's',
    runId: 'r',
    queryMessageId: 'm',
    queryDigest: '1'.repeat(64),
    queryTruncated: false,
    recalls: [],
  };
  const snapshot = {
    session: {
      id: 's',
      state: 'active',
      recipe: { id: 'r', revision: 1 },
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
    sourceMemoryContext: context,
  };
  assert.deepEqual(validateSnapshot(structuredClone(snapshot)).sourceMemoryContext, context);
  contextOwns(context, 's', snapshot.runs);
  assert.throws(() => contextOwns(context, 'other', snapshot.runs), { code: 'protocol.identity' });
  assert.throws(() => validateSnapshot({ ...snapshot, sourceMemoryContext: { ...context, runId: 'different' } }), {
    code: 'protocol.identity',
  });
  assert.throws(
    () =>
      validateSnapshot({
        ...snapshot,
        sourceMemoryContext: { ...context, execution: { kind: 'agent', agentId: 'a', executionId: 'e' } },
      }),
    { code: 'protocol.identity' },
  );
});
test('explicit contribution submission key persists across a lost Run response without storing evidence', async () => {
  const values = new Map();
  const storage = {
    getItem: (k) => values.get(k) ?? null,
    setItem: (k, v) => values.set(k, v),
    removeItem: (k) => values.delete(k),
  };
  const state = new ClientState(storage, 'host', 'tab'),
    exclusive = async (_k, fn) => fn();
  let seen;
  const broken = new Submissions(state, exclusive, async (_s, p) => {
    seen = structuredClone(p);
    throw new Failure('connection.failed', 'lost');
  });
  await assert.rejects(broken.send('s', { input: 'Question only' }, 'approved-submission'));
  assert.equal(state.pending('s').key, 'approved-submission');
  await assert.rejects(broken.send('s', { input: 'Question only' }, 'different'), { code: 'submission.pending' });
  const next = new Submissions(new ClientState(storage, 'host', 'tab'), exclusive, async (_s, p) => {
    assert.equal(p.key, seen.key);
    return { id: 'run', sessionId: 's', state: 'completed', createdAt: 'now' };
  });
  await next.send('s');
  assert.equal(state.pending('s'), null);
});
test('archive forms and source operations have three-language labels and bounded references', () => {
  assert.equal(reference('recipes', ['sourceMemory', 'bindings', 'project', 'archive']), 'memoryArchives');
  assert.equal(reference('agents', ['sourceMemory', 'bindings', 'role', 'archive']), 'memoryArchives');
  const schema = base('memoryArchives');
  assert(resolve(schema.schema, schema.root).required.includes('identity'));
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    for (const key of [
      'sourceMemoryTitle',
      'sourceMemoryOriginal',
      'sourceMemoryPlan',
      'sourceMemoryTransient',
      'sourceMemoryDurable',
      'sourceMemoryGrantRevoke',
      'sourceMemoryUnsupported',
    ])
      assert(t(key).length > 0);
    assert(
      t('sourceMemoryVersion', { source: 'note', revision: '2', bytes: '131', state: t('stateReady') }).includes('131'),
    );
  }
});

test('offline HTTP operation IDs use browser random bytes when randomUUID is absent', async () => {
  const { randomId } = await import('../src/id.ts');
  const fallback = {
    getRandomValues: (bytes) => {
      for (let i = 0; i < bytes.length; i++) bytes[i] = i;
      return bytes;
    },
  };
  assert.equal(randomId(fallback), '00010203-0405-4607-8809-0a0b0c0d0e0f');
  assert.equal(
    randomId({
      getRandomValues: () => {
        throw Error('unused');
      },
      randomUUID: () => 'native',
    }),
    'native',
  );
});

test('file ingestion preserves UTF-8 BOM and exact bytes, rejects invalid encoding and byte overflow', () => {
  const text = '\ufeff原文 Saturnus 7319\r\n';
  const bytes = new TextEncoder().encode(text);
  assert.equal(decodeOriginal(bytes, bytes.length), text);
  assert.deepEqual(new TextEncoder().encode(decodeOriginal(bytes, bytes.length)), bytes);
  assert.throws(() => decodeOriginal(new Uint8Array([0xc3, 0x28]), 10), { code: 'memory.encoding' });
  assert.throws(() => decodeOriginal(bytes, bytes.length - 1), { code: 'memory.quota' });
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    assert.notEqual(t('sourceMemoryEncodingError'), 'sourceMemoryEncodingError');
    assert.equal(errorText(t, new Failure('memory.encoding', 'invalid'), 'host'), t('sourceMemoryEncodingError'));
  }
});
