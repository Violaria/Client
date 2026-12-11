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
const access = { Archive: { Id: 'a', Revision: 1 }, WorkspaceId: 'w' };
const source = {
  Space: { Authority: 'host', SpaceId: 'project' },
  SourceId: 'note',
  Revision: 1,
  Epoch: 1,
  Digest: '0'.repeat(64),
};
const original = {
  Source: source,
  State: 'Active',
  Actor: 'User',
  Provenance: { Kind: 'Document', RecordId: 'note' },
  MediaType: 'text/plain',
  Bytes: 5,
};
const input = {
  ...access,
  Source: {
    OperationId: 'import-once',
    SourceId: 'note',
    ExpectedRevision: 0,
    Actor: 'User',
    Provenance: { Kind: 'Document', RecordId: 'note' },
    MediaType: 'text/plain',
    Content: '98261',
  },
};
test('memory client validates complete contracts and rejects wrong hosts and operations', async () => {
  let calls = 0;
  const api = {
    hostId: 'host',
    features: ['SourceBackedMemory'],
    request: async () => {
      calls++;
      return original;
    },
  };
  const client = new MemoryClient(api);
  assert.deepEqual(await client.call('Sources/Import', input), original);
  assert.equal(calls, 1);
  await assert.rejects(client.call('Sources/Import', { ...input, Source: { ...input.Source, ExpectedRevision: -1 } }), {
    code: 'Protocol.Invalid',
  });
  assert.equal(calls, 1);
  api.request = async () => ({ ...original, Source: { ...source, Space: { Authority: 'other', SpaceId: 'project' } } });
  await assert.rejects(client.call('Sources/Import', input), { code: 'Protocol.Identity' });
  api.features = [];
  await assert.rejects(client.call('Sources/Import', input), { code: 'Memory.Unsupported' });
  validate('MemoryRecallPlan', defaultPlan);
  validate('MemoryRebuildRequest', { ...defaultRebuild, OperationId: 'rebuild' });
});
test('uncertain mutation retries the same content and key, and never silently replaces input', async () => {
  const seen = [];
  let fail = true;
  const client = new MemoryClient({
    hostId: 'host',
    features: ['SourceBackedMemory'],
    request: async (target, v) => {
      assert.deepEqual([target.method, target.path], ['POST', '/Api/V3/Memory/Sources/Import']);
      seen.push(structuredClone(v));
      if (fail) throw new Failure('Connection.Failed', 'lost response');
      return original;
    },
  });
  const mutation = new MemoryMutation(client);
  await assert.rejects(mutation.send('Sources/Import', input));
  assert(mutation.pending);
  await assert.rejects(
    mutation.send('Sources/Import', { ...input, Source: { ...input.Source, Content: 'replacement' } }),
    { code: 'Memory.Pending' },
  );
  fail = false;
  await mutation.retry();
  assert.equal(mutation.pending, undefined);
  assert.deepEqual(seen[0], seen[1]);
  await assert.rejects(mutation.send('Sources/Import', { ...input, Source: {} }), { code: 'Protocol.Invalid' });
  assert.equal(mutation.pending, undefined);
});
test('foreign origins are allowed only inside recipient-bound federation receipts', () => {
  const payload = {
    GrantId: 'g',
    ExportId: 'e',
    Sequence: 1,
    Mode: 'Durable',
    SourceSpace: { Authority: 'local', SpaceId: 'personal' },
    DestinationSpace: source.Space,
  };
  const request = { ...access, Packet: { Payload: payload } };
  const value = {
    GrantId: 'g',
    ExportId: 'e',
    Sequence: 1,
    Mode: 'Durable',
    Items: [{ Origin: { Space: payload.SourceSpace }, Source: { Space: payload.DestinationSpace } }],
  };
  validateResponse('Federation/Receive', request, value, 'host');
  assert.throws(() => validateResponse('Federation/Receive', request, value, 'different'), {
    code: 'Protocol.Identity',
  });
  assert.throws(() => validateResponse('Federation/Receive', request, { ...value, Sequence: 2 }, 'host'), {
    code: 'Protocol.Identity',
  });
  const reordered = {
    ...value,
    Items: [
      {
        Origin: { Space: { SpaceId: 'personal', Authority: 'local' } },
        Source: { Space: { SpaceId: 'project', Authority: 'host' } },
      },
    ],
  };
  validateResponse('Federation/Receive', request, reordered, 'host');
});
test('source selection survives reload and rejects private or foreign Run ownership', () => {
  const context = {
    SessionId: 's',
    RunId: 'r',
    QueryMessageId: 'm',
    QueryDigest: '1'.repeat(64),
    QueryTruncated: false,
    Recalls: [],
  };
  const snapshot = {
    Session: {
      Id: 's',
      State: 'Active',
      Recipe: { Id: 'r', Revision: 1 },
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
    SourceMemoryContext: context,
  };
  assert.deepEqual(validateSnapshot(structuredClone(snapshot)).SourceMemoryContext, context);
  contextOwns(context, 's', [{ id: 'r' }]);
  assert.throws(() => contextOwns(context, 'other', [{ id: 'r' }]), { code: 'Protocol.Identity' });
  assert.throws(() => validateSnapshot({ ...snapshot, SourceMemoryContext: { ...context, RunId: 'different' } }), {
    code: 'Protocol.Identity',
  });
  assert.throws(
    () =>
      validateSnapshot({
        ...snapshot,
        SourceMemoryContext: { ...context, Execution: { Kind: 'Agent', AgentId: 'a', ExecutionId: 'e' } },
      }),
    { code: 'Protocol.Identity' },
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
    throw new Failure('Connection.Failed', 'lost');
  });
  await assert.rejects(broken.send('s', { Input: 'Question only' }, 'approved-submission'));
  assert.equal(state.pending('s').key, 'approved-submission');
  await assert.rejects(broken.send('s', { Input: 'Question only' }, 'different'), { code: 'Submission.Pending' });
  const next = new Submissions(new ClientState(storage, 'host', 'tab'), exclusive, async (_s, p) => {
    assert.equal(p.key, seen.key);
    return { Id: 'run', SessionId: 's', State: 'Completed', CreatedAt: 'now' };
  });
  await next.send('s');
  assert.equal(state.pending('s'), null);
});
test('archive forms and source operations have three-language labels and bounded references', () => {
  assert.equal(reference('Recipes', ['SourceMemory', 'Bindings', 'project', 'Archive']), 'MemoryArchives');
  assert.equal(reference('Agents', ['SourceMemory', 'Bindings', 'role', 'Archive']), 'MemoryArchives');
  const schema = base('MemoryArchives');
  assert(resolve(schema.schema, schema.root).required.includes('Identity'));
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    for (const key of [
      'sourceMemoryTitle',
      'sourceMemoryOriginal',
      'sourceMemoryPlan',
      'sourceMemoryTransient',
      'sourceMemoryGrantRevoke',
      'sourceMemoryUnsupported',
    ])
      assert(t(key).length > 0);
    assert(
      t('sourceMemoryVersion', { Source: 'note', Revision: '2', Bytes: '131', State: t('stateReady') }).includes('131'),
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
  assert.throws(() => decodeOriginal(new Uint8Array([0xc3, 0x28]), 10), { code: 'Memory.Encoding' });
  assert.throws(() => decodeOriginal(bytes, bytes.length - 1), { code: 'Memory.Quota' });
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    assert.notEqual(t('sourceMemoryEncodingError'), 'sourceMemoryEncodingError');
    assert.equal(errorText(t, new Failure('Memory.Encoding', 'invalid'), 'host'), t('sourceMemoryEncodingError'));
  }
});
