import test from 'node:test';
import assert from 'node:assert/strict';
import { capabilities } from '../src/features/research/client.ts';
import { translator } from '../src/l10n.ts';
const catalog = {
  providers: [{ id: 'searxng', parametersSchema: { type: 'object' } }],
  readerId: 'htmlText',
  mediaTypes: ['text/html'],
  configKinds: { researchScopes: 'ResearchScope' },
  egressRefs: [],
  sessionToolsAvailable: false,
};
test('Research discovery requires a capability, validates responses and never probes a provider', async () => {
  let calls = 0;
  const api = {
    features: [],
    request: async (target) => {
      calls++;
      assert.equal(target.path, '/api/v2/research/capabilities');
      assert.equal(target.method, 'GET');
      return catalog;
    },
  };
  await assert.rejects(capabilities(api), { code: 'research.unsupported' });
  assert.equal(calls, 0);
  api.features = ['researchProviders'];
  assert.deepEqual(await capabilities(api), catalog);
  assert.equal(calls, 1);
  api.request = async () => ({ ...catalog, proxySecret: 'private' });
  await assert.rejects(capabilities(api), { code: 'protocol.invalid' });
  api.request = async () => {
    calls++;
    throw Error('interrupted');
  };
  await assert.rejects(capabilities(api));
  assert.equal(calls, 2);
});
test('Research catalog explains adapter and tool availability in all three languages', () => {
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    for (const key of [
      'researchTitle',
      'researchToolsUnavailable',
      'researchToolsAvailable',
      'researchEmptyEgress',
      'researchUnsupported',
    ])
      assert.notEqual(t(key), key);
  }
});

test('Search recipes retain native fields and reference the selected instance and scope', async () => {
  const { specialized, reference, configurationIssues } = await import('../src/features/configuration/schema.ts');
  const parameters = {
    type: 'object',
    properties: {
      query: {
        type: 'object',
        properties: { count: { type: 'integer', minimum: 1, maximum: 20 } },
        additionalProperties: true,
      },
    },
    additionalProperties: false,
  };
  const configs = { searchInstances: [{ id: 'brave', revision: 1, provider: 'braveWeb' }] };
  const catalog = {
    configs,
    drivers: [],
    research: { ...catalogPlaceholder(), providers: [{ id: 'braveWeb', parametersSchema: parameters }] },
  };
  const body = {
    id: 'search',
    revision: 1,
    instance: { id: 'brave', revision: 1 },
    nativeParameters: { query: { count: 21, custom_option: 'kept' } },
    allowedOverrides: ['/query/count'],
    allowedDomains: [],
    blockedDomains: [],
    maxResults: 10,
  };
  assert.deepEqual(
    specialized('searchRecipes', body, catalog, ['nativeParameters'], { schema: {}, root: {} }).schema,
    parameters,
  );
  assert.deepEqual(configurationIssues('searchRecipes', body, catalog), [['nativeParameters', 'query', 'count']]);
  body.nativeParameters.query.count = 10;
  assert.deepEqual(configurationIssues('searchRecipes', body, catalog), []);
  assert.equal(body.nativeParameters.query.custom_option, 'kept');
  assert.equal(reference('searchRecipes', ['instance']), 'searchInstances');
  assert.equal(reference('searchInstances', ['scope']), 'researchScopes');
  assert.equal(reference('recipes', ['research', 'search', 'web']), 'searchRecipes');
  assert.equal(reference('recipes', ['research', 'fetchScope']), 'researchScopes');
  for (const language of ['en', 'zh-Hans', 'la'])
    for (const key of [
      'researchScopes',
      'researchInstances',
      'researchRecipes',
      'researchPreview',
      'researchReceipt',
      'researchEvidence',
    ])
      assert.notEqual(translator(language)(key), key);
});
function catalogPlaceholder() {
  return {
    providers: [],
    readerId: 'htmlText',
    mediaTypes: ['text/html'],
    configKinds: {},
    egressRefs: [],
    sessionToolsAvailable: false,
  };
}

const fixtures = JSON.parse(
  await (
    await import('node:fs/promises')
  ).readFile(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url), 'utf8'),
);
const fixture = (type) => structuredClone(fixtures.find((f) => f.type === type && f.valid).value);
const { readEvidence, sourceUrl, Collection, collectionReceipt, archives } =
  await import('../src/features/research/evidence.ts');
const { Failure } = await import('../src/protocol.ts');
function storage() {
  const data = new Map();
  return { getItem: (k) => data.get(k) ?? null, setItem: (k, v) => data.set(k, v), removeItem: (k) => data.delete(k) };
}
function collectionApi() {
  return {
    hostId: 'host',
    features: ['researchCollection'],
    request: async (target, input) => {
      assert.equal(target.path, '/api/v2/research/collect');
      assert.equal(target.method, 'POST');
      return accepted(input);
    },
  };
}
function accepted(input) {
  return {
    operationId: input.operationId,
    sessionId: input.sessionId,
    evidenceArtifactId: input.evidenceArtifactId,
    source: {
      space: { authority: 'host', spaceId: 'archive' },
      sourceId: 'page',
      revision: 1,
      epoch: 1,
      digest: '0'.repeat(64),
    },
  };
}

test('Stored research evidence is validated, Session-owned and never refetched', async () => {
  const page = fixture('ResearchPageEvidence'),
    receipt = structuredClone(
      fixtures.find((f) => f.valid && f.type === 'EffectReceipt' && f.value.kind === 'research').value.research,
    );
  receipt.evidence.owner = { kind: 'session', id: page.sessionId };
  receipt.requestId = page.id;
  receipt.preview = structuredClone(
    fixtures.find(
      (f) =>
        f.valid && f.type === 'ToolPreview' && f.value.kind === 'research' && f.value.research.action.kind === 'fetch',
    ).value,
  );
  let calls = 0;
  const api = {
    artifact: async (session, ref) => {
      calls++;
      assert.equal(session, receipt.evidence.owner.id);
      assert.deepEqual(ref, receipt.evidence);
      return new Blob([JSON.stringify(page)]);
    },
    request: () => assert.fail('Must not refetch or collect'),
  };
  assert.deepEqual(await readEvidence(api, page.sessionId, receipt), { kind: 'page', value: page });
  assert.equal(calls, 1);
  page.sessionId = 'foreign';
  await assert.rejects(readEvidence(api, receipt.evidence.owner.id, receipt), {
    code: 'research.evidenceInvalid',
  });
  assert.equal(sourceUrl('javascript:alert(1)'), undefined);
  assert.equal(sourceUrl('https://user:secret@example.org'), undefined);
  assert.equal(sourceUrl('https://example.org/a'), 'https://example.org/a');
});
test('Selected collection persists the original intent across a lost response and reload', async () => {
  const store = storage(),
    api = collectionApi(),
    requests = [];
  api.request = async (_target, input) => {
    requests.push(structuredClone(input));
    if (requests.length === 1) throw new Failure('connection.failed', 'lost response');
    return accepted(input);
  };
  const first = new Collection(store, api, 's', 'evidence');
  await assert.rejects(first.send({ id: 'archive', revision: 1 }), { code: 'connection.failed' });
  const reloaded = new Collection(store, api, 's', 'evidence');
  assert.ok(reloaded.saved());
  await assert.rejects(reloaded.send({ id: 'other', revision: 1 }), { code: 'submission.pending' });
  const result = await reloaded.send();
  assert.deepEqual(requests[0], requests[1]);
  assert.equal(result.source.sourceId, 'page');
  assert.deepEqual(await new Collection(store, api, 's', 'evidence').send(), result);
  assert.equal(requests.length, 2);
  assert.equal(new Collection(store, { ...api, hostId: 'other' }, 's', 'evidence').saved(), null);
});
test('Collection refuses foreign receipts and fails before sending if durable intent cannot be written', async () => {
  const api = collectionApi(),
    input = { operationId: 'op', sessionId: 's', evidenceArtifactId: 'e', archive: { id: 'a', revision: 1 } };
  for (const change of [
    { operationId: 'other' },
    { sessionId: 'other' },
    { evidenceArtifactId: 'other' },
    { source: { ...accepted(input).source, space: { authority: 'foreign', spaceId: 'archive' } } },
  ])
    assert.throws(() => collectionReceipt(input, { ...accepted(input), ...change }, 'host'), {
      code: 'research.receiptMismatch',
    });
  let calls = 0;
  api.request = async () => {
    calls++;
    throw new Failure('memory.workspace', 'denied', true);
  };
  const unavailable = {
    getItem: () => null,
    setItem: () => {
      throw Error('quota');
    },
    removeItem: () => {},
  };
  await assert.rejects(new Collection(unavailable, api, 's', 'e').send(input.archive), { code: 'submission.storage' });
  assert.equal(calls, 0);
  const state = new Collection(storage(), api, 's', 'e');
  await assert.rejects(state.send(input.archive), { code: 'memory.workspace' });
  assert.equal(state.saved(), null);
});
test('Archive discovery and collection labels retain Host ownership and all three languages', async () => {
  const archive = {
      id: 'archive',
      revision: 1,
      identity: { authority: 'host', spaceId: 'personal' },
      scope: { kind: 'personal', key: 'owner' },
      workspaceIds: ['w'],
      maxSourceBytes: 4096,
      maxTotalBytes: 65536,
      maxVersions: 100,
    },
    api = { hostId: archive.identity.authority, request: async () => [archive] };
  assert.deepEqual(await archives(api), [archive]);
  api.hostId = 'foreign';
  await assert.rejects(archives(api), { code: 'protocol.identity' });
  for (const language of ['en', 'zh-Hans', 'la'])
    for (const key of [
      'researchInspect',
      'researchStoredNote',
      'researchCollect',
      'researchCollectPending',
      'researchCollected',
    ])
      assert.notEqual(translator(language)(key), key);
});
