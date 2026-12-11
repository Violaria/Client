import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Drafts, Publisher, materialize } from '../src/features/configuration/editor.ts';
import { configurationIssues, specialized, shape, issues } from '../src/features/configuration/schema.ts';
import { aliasSchema, aliasCatalog, modelDriver } from '../src/features/configuration/model.ts';
import { Failure, validate } from '../src/protocol.ts';
const source = JSON.parse(
  readFileSync(new URL('../../vendor/armillaryRuntime/crates/drivers/catalogs/tabularium.json', import.meta.url)),
);
class Storage {
  values = new Map();
  getItem(k) {
    return this.values.get(k) ?? null;
  }
  setItem(k, v) {
    this.values.set(k, v);
  }
}
const body = () => ({
  Id: 'brain',
  Revision: 1,
  Instance: { Id: 'local' },
  ProviderModel: 'user-selected-model',
  ContextTokens: 32768,
  MaxOutputTokens: 256,
  Capabilities: ['Chat'],
  Parameters: {},
  Recipe: { Version: '1', Profile: 'Agent', CatalogRevision: 'pinned', Aliases: {} },
});
function catalog(id, rules = source.apis[id].parameters) {
  return {
    configs: {
      Instances: [
        { Id: 'local', Revision: 1, Driver: 'unrelated' },
        { Id: 'local', Revision: 2, Driver: id },
      ],
    },
    drivers: [
      {
        Id: id,
        Version: '1',
        Protocol: 'native',
        Capabilities: ['Chat'],
        RemoteCancellation: false,
        ModelRecipes: { Version: '1', Profiles: ['Agent'], Catalog: { Id: id, Revision: 'pinned', Parameters: rules } },
        ModelParametersSchema: { type: 'object', additionalProperties: true },
      },
    ],
  };
}

test('an instance draft selects its driver and parameter schema; an unknown driver ID selects none', () => {
  const c = catalog('Gemini');
  assert.equal(modelDriver('Instances', { Driver: 'Gemini' }, c).Id, 'Gemini');
  assert.equal(modelDriver('Instances', { Driver: 'geminiGenerateContent' }, c), undefined);
  assert.equal(modelDriver('Bindings', body(), c).Id, 'Gemini');
});

test('all seven native catalogs produce optional typed aliases without enforcing advisory bounds', () => {
  for (const [id, api] of Object.entries(source.apis)) {
    const b = body(),
      c = catalog(id);
    validate('DriverCatalog', { Items: c.drivers });
    assert.equal(modelDriver('Bindings', b, c).Id, id);
    const s = specialized('Bindings', b, c, ['Recipe', 'Aliases'], { schema: {}, root: {} }).schema;
    assert.equal(Object.keys(s.properties).length, Object.keys(api.parameters).length);
    assert.equal(s.required, undefined);
    for (const [name, rule] of Object.entries(api.parameters)) {
      const field = aliasSchema(rule);
      assert(
        !Object.hasOwn(field, 'minimum') && !Object.hasOwn(field, 'maximum') && !Object.hasOwn(field, 'enum'),
        `${id}/${name}`,
      );
      assert.deepEqual(issues(field, field, rule.initial), [], `${id}/${name}`);
    }
    b.Recipe.Aliases = { temperature: 100, future_alias: { nullable: null, disabled: false, empty: [], zero: 0 } };
    assert.deepEqual(configurationIssues('Bindings', b, c), []);
    assert.equal(
      shape(specialized('Bindings', b, c, ['Parameters'], { schema: { type: 'object' }, root: {} }).schema),
      'json',
    );
  }
});

test('catalog drift and unknown drivers preserve old aliases without reinterpreting their types', () => {
  const b = body(),
    c = catalog('vLLM');
  b.Recipe.Aliases = { temperature: 'old representation' };
  assert.deepEqual(configurationIssues('Bindings', b, c), [['Recipe', 'Aliases', 'temperature']]);
  b.Recipe.CatalogRevision = 'older';
  assert.equal(aliasCatalog('Bindings', b, c), undefined);
  assert.deepEqual(configurationIssues('Bindings', b, c), []);
  b.Instance = { Id: 'unregistered' };
  assert.equal(modelDriver('Bindings', b, c), undefined);
  assert.deepEqual(b.Recipe.Aliases, { temperature: 'old representation' });
  const future = catalog('futureEngine', {
    mode: { kind: 'enum', values: ['old'], initial: 'old' },
    opaque: { kind: 'future', initial: {} },
  });
  b.Instance = { Id: 'local' };
  b.Recipe.CatalogRevision = 'pinned';
  b.Recipe.Aliases = { mode: 'new-value', opaque: { new: false } };
  assert.equal(modelDriver('Bindings', b, future).Id, 'futureEngine');
  assert.deepEqual(configurationIssues('Bindings', b, future), []);
});

test('native JSON, default layers, ordered duplicate queries and secret references round-trip without rewriting', async () => {
  const b = body();
  b.Parameters = { reasoning: { future: null, enabled: false }, temperature: 0, empty: [], object: {}, future: '星 ē' };
  b.Recipe = {
    ...b.Recipe,
    Aliases: { temperature: 0.5 },
    Remove: ['/inherited/field'],
    RequestOptions: {
      Headers: { 'X-Future': { Value: 'opaque' }, 'X-Auth': { SecretRef: 'account/private', Prefix: 'Bearer ' } },
      RemoveHeaders: ['X-Inherited'],
      Query: [
        { Name: 'mode', Value: { Value: 'a' } },
        { Name: 'mode', Value: { Value: 'b' } },
      ],
    },
  };
  const storage = new Storage(),
    store = new Drafts(storage, 'host'),
    key = store.select('Bindings', b, '0', 'new');
  store.mode(key, 'json');
  store.mode(key, 'form');
  const reopened = new Drafts(storage, 'host');
  assert.deepEqual(materialize(reopened.get(key)), b);
  validate('ModelBinding', b);
  let sent;
  await new Publisher(reopened, async ({ method, path }, value) => {
    assert.equal(method, 'POST');
    assert.equal(path, '/Api/V3/Config/Bindings');
    sent = structuredClone(value);
    return value;
  }).publish(key);
  assert.deepEqual(sent, b);
  const defaults = {
    Id: 'local',
    Revision: 1,
    Driver: 'vLLM',
    Endpoint: 'http://localhost:8000',
    ResourceGroup: 'gpu',
    MaxConcurrency: 1,
    Parameters: { ContextMeter: 'Utf8Estimate' },
    ModelDefaults: {
      Parameters: b.Parameters,
      Aliases: b.Recipe.Aliases,
      CatalogRevision: 'pinned',
      RequestOptions: b.Recipe.RequestOptions,
    },
  };
  validate('BackendInstance', defaults);
  const c = catalog('vLLM');
  assert.deepEqual(configurationIssues('Instances', defaults, c), []);
  assert(aliasCatalog('Instances', defaults, c));
});

test('partial alias input survives reload and cannot publish; fixing it retains native precedence and unknown fields', async () => {
  const b = body();
  b.Parameters = { temperature: 0, future: false };
  b.Recipe.Aliases = { temperature: 0.7 };
  const storage = new Storage(),
    store = new Drafts(storage, 'host'),
    key = store.select('Bindings', b, '0', 'new');
  store.buffer(key, ['Recipe', 'Aliases', 'temperature'], '-', 'number');
  const restored = new Drafts(storage, 'host');
  let sent = 0;
  await assert.rejects(
    new Publisher(restored, async () => {
      sent++;
    }).publish(key),
    { code: 'Config.Input' },
  );
  assert.equal(sent, 0);
  assert.equal(restored.get(key).buffers['["Recipe","Aliases","temperature"]'].text, '-');
  restored.buffer(key, ['Recipe', 'Aliases', 'temperature'], '-0.5', 'number');
  restored.mode(key, 'json');
  restored.mode(key, 'form');
  assert.equal(materialize(restored.get(key)).Recipe.Aliases.temperature, -0.5);
  assert.deepEqual(materialize(restored.get(key)).Parameters, { temperature: 0, future: false });
});

test('lost model Recipe publication reuses exact native body and retains later draft edits', async () => {
  const b = body();
  b.Parameters = { future: { n: 0, on: false } };
  const storage = new Storage(),
    store = new Drafts(storage, 'host'),
    key = store.select('Bindings', b, '0', 'new'),
    posts = [];
  await assert.rejects(
    new Publisher(store, async ({ method }, v) => {
      if (method === 'POST') posts.push(structuredClone(v));
      throw new Failure('Connection.Failed', 'lost');
    }).publish(key),
    { code: 'Config.Uncertain' },
  );
  const reopened = new Drafts(storage, 'host');
  reopened.buffer(key, ['Parameters'], '{"future":{"n":1}}', 'json');
  await new Publisher(reopened, async ({ method }, v) => {
    if (method === 'POST') {
      posts.push(structuredClone(v));
      return v;
    }
    throw new Failure('Config.Missing', 'missing', true);
  }).publish(key, true);
  assert.deepEqual(posts, [b, b]);
  assert.deepEqual(materialize(reopened.get(key)).Parameters, { future: { n: 1 } });
});

test('recover a pending instance publication from the saved receipt', async () => {
  const storage = new Storage();
  const drafts = new Drafts(storage, 'local');
  const instance = {
    Id: 'local',
    Revision: 1,
    Driver: 'Gemini',
    Endpoint: 'http://localhost',
    ResourceGroup: 'gpu',
    MaxConcurrency: 1,
    Parameters: { ContextMeter: 'Utf8Estimate' },
  };
  const key = drafts.select('Instances', instance, '0', 'new');
  drafts.change(key, { pending: { expected: '0', body: instance } });
  const reopened = new Drafts(storage, 'local');
  await new Publisher(reopened, async ({ method }) => {
    assert.equal(method, 'GET');
    return instance;
  }).publish(key);
  assert.equal(reopened.get(key).pending, undefined);
  assert.deepEqual(materialize(reopened.get(key)), { ...instance, Revision: 2 });
});
