import test from 'node:test';
import assert from 'node:assert/strict';
import { capabilities } from '../src/features/research/client.ts';
import { translator } from '../src/l10n.ts';
const catalog = {
  Providers: [{ Id: 'searxng', ParametersSchema: { type: 'object' } }],
  ReaderId: 'htmlText',
  MediaTypes: ['text/html'],
  ConfigKinds: { ResearchScopes: 'ResearchScope' },
  EgressRefs: [],
  SessionToolsAvailable: false,
};
test('Research discovery requires a capability, validates responses and never probes a provider', async () => {
  let calls = 0;
  const api = {
    features: [],
    request: async (target) => {
      calls++;
      assert.equal(target.path, '/Api/V3/Research/Capabilities');
      assert.equal(target.method, 'GET');
      return catalog;
    },
  };
  await assert.rejects(capabilities(api), { code: 'Research.Unsupported' });
  assert.equal(calls, 0);
  api.features = ['ResearchProviders'];
  assert.deepEqual(await capabilities(api), catalog);
  assert.equal(calls, 1);
  api.request = async () => ({ ...catalog, proxySecret: 'private' });
  await assert.rejects(capabilities(api), { code: 'Protocol.Invalid' });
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
      Query: {
        type: 'object',
        properties: { Count: { type: 'integer', minimum: 1, maximum: 20 } },
        additionalProperties: true,
      },
    },
    additionalProperties: false,
  };
  const configs = { SearchInstances: [{ Id: 'brave', Revision: 1, Provider: 'braveWeb' }] };
  const catalog = {
    configs,
    drivers: [],
    research: { ...catalogPlaceholder(), Providers: [{ Id: 'braveWeb', ParametersSchema: parameters }] },
  };
  const body = {
    Id: 'search',
    Revision: 1,
    Instance: { Id: 'brave' },
    NativeParameters: { Query: { Count: 21, custom_option: 'kept' } },
    AllowedOverrides: ['/Query/Count'],
    AllowedDomains: [],
    BlockedDomains: [],
    MaxResults: 10,
  };
  assert.deepEqual(
    specialized('SearchRecipes', body, catalog, ['NativeParameters'], { schema: {}, root: {} }).schema,
    parameters,
  );
  assert.deepEqual(configurationIssues('SearchRecipes', body, catalog), [['NativeParameters', 'Query', 'Count']]);
  body.NativeParameters.Query.Count = 10;
  assert.deepEqual(configurationIssues('SearchRecipes', body, catalog), []);
  assert.equal(body.NativeParameters.Query.custom_option, 'kept');
  assert.equal(reference('SearchRecipes', ['Instance']), 'SearchInstances');
  assert.equal(reference('SearchInstances', ['Scope']), 'ResearchScopes');
  assert.equal(reference('Recipes', ['Research', 'Search', 'web']), 'SearchRecipes');
  assert.equal(reference('Recipes', ['Research', 'FetchScope']), 'ResearchScopes');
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
    Providers: [],
    ReaderId: 'htmlText',
    MediaTypes: ['text/html'],
    ConfigKinds: {},
    EgressRefs: [],
    SessionToolsAvailable: false,
  };
}

const fixtures = JSON.parse(
  await (
    await import('node:fs/promises')
  ).readFile(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url), 'utf8'),
);
const fixture = (type) => structuredClone(fixtures.find((f) => f.Type === type && f.Valid).Value);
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
    features: ['ResearchCollection'],
    request: async (target, input) => {
      assert.equal(target.path, '/Api/V3/Research/Collect');
      assert.equal(target.method, 'POST');
      return accepted(input);
    },
  };
}
function accepted(input) {
  return {
    OperationId: input.OperationId,
    SessionId: input.SessionId,
    EvidenceArtifactId: input.EvidenceArtifactId,
    Source: {
      Space: { Authority: 'host', SpaceId: 'archive' },
      SourceId: 'page',
      Revision: 1,
      Epoch: 1,
      Digest: '0'.repeat(64),
    },
  };
}

test('Stored research evidence is validated, Session-owned and never refetched', async () => {
  const page = fixture('ResearchPageEvidence'),
    receipt = structuredClone(
      fixtures.find((f) => f.Valid && f.Type === 'EffectReceipt' && f.Value.Kind === 'Research').Value.Research,
    );
  receipt.Evidence.Owner = { Kind: 'Session', Id: page.SessionId };
  receipt.RequestId = page.Id;
  receipt.Preview = structuredClone(
    fixtures.find(
      (f) =>
        f.Valid && f.Type === 'ToolPreview' && f.Value.Kind === 'Research' && f.Value.Research.Action.Kind === 'Fetch',
    ).Value,
  );
  let calls = 0;
  const api = {
    artifact: async (session, ref) => {
      calls++;
      assert.equal(session, receipt.Evidence.Owner.Id);
      assert.deepEqual(ref, receipt.Evidence);
      return new Blob([JSON.stringify(page)]);
    },
    request: () => assert.fail('Must not refetch or collect'),
  };
  assert.deepEqual(await readEvidence(api, page.SessionId, receipt), { kind: 'page', value: page });
  assert.equal(calls, 1);
  page.SessionId = 'foreign';
  await assert.rejects(readEvidence(api, receipt.Evidence.Owner.Id, receipt), {
    code: 'Research.EvidenceInvalid',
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
    if (requests.length === 1) throw new Failure('Connection.Failed', 'lost response');
    return accepted(input);
  };
  const first = new Collection(store, api, 's', 'evidence');
  await assert.rejects(first.send({ Id: 'archive', Revision: 1 }), { code: 'Connection.Failed' });
  const reloaded = new Collection(store, api, 's', 'evidence');
  assert.ok(reloaded.saved());
  await assert.rejects(reloaded.send({ Id: 'other', Revision: 1 }), { code: 'Submission.Pending' });
  const result = await reloaded.send();
  assert.deepEqual(requests[0], requests[1]);
  assert.equal(result.Source.SourceId, 'page');
  assert.deepEqual(await new Collection(store, api, 's', 'evidence').send(), result);
  assert.equal(requests.length, 2);
  assert.equal(new Collection(store, { ...api, hostId: 'other' }, 's', 'evidence').saved(), null);
});
test('Collection refuses foreign receipts and fails before sending if durable intent cannot be written', async () => {
  const api = collectionApi(),
    input = { OperationId: 'op', SessionId: 's', EvidenceArtifactId: 'e', Archive: { Id: 'a', Revision: 1 } };
  for (const change of [
    { OperationId: 'other' },
    { SessionId: 'other' },
    { EvidenceArtifactId: 'other' },
    { Source: { ...accepted(input).Source, Space: { Authority: 'foreign', SpaceId: 'archive' } } },
  ])
    assert.throws(() => collectionReceipt(input, { ...accepted(input), ...change }, 'host'), {
      code: 'Research.ReceiptMismatch',
    });
  let calls = 0;
  api.request = async () => {
    calls++;
    throw new Failure('Memory.Workspace', 'denied', true);
  };
  const unavailable = {
    getItem: () => null,
    setItem: () => {
      throw Error('quota');
    },
    removeItem: () => {},
  };
  await assert.rejects(new Collection(unavailable, api, 's', 'e').send(input.Archive), { code: 'Submission.Storage' });
  assert.equal(calls, 0);
  const state = new Collection(storage(), api, 's', 'e');
  await assert.rejects(state.send(input.Archive), { code: 'Memory.Workspace' });
  assert.equal(state.saved(), null);
});
test('Archive discovery and collection labels retain Host ownership and all three languages', async () => {
  const archive = {
      Id: 'archive',
      Revision: 1,
      Identity: { Authority: 'host', SpaceId: 'personal' },
      Scope: { Kind: 'Personal', Key: 'owner' },
      WorkspaceIds: ['w'],
      MaxSourceBytes: 4096,
      MaxTotalBytes: 65536,
      MaxVersions: 100,
    },
    api = { hostId: archive.Identity.Authority, request: async () => [archive] };
  assert.deepEqual(await archives(api), [archive]);
  api.hostId = 'foreign';
  await assert.rejects(archives(api), { code: 'Protocol.Identity' });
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
