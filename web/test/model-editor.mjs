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
  id: 'brain',
  revision: 1,
  instance: { id: 'local', revision: 1 },
  providerModel: 'user-selected-model',
  contextTokens: 32768,
  maxOutputTokens: 256,
  capabilities: ['chat'],
  parameters: {},
  recipe: { version: '1', profile: 'agent', catalogRevision: 'pinned', aliases: {} },
});
function catalog(id, rules = source.apis[id].parameters) {
  return {
    configs: {
      instances: [
        { id: 'local', revision: 1, driver: id },
        { id: 'local', revision: 2, driver: 'unrelated' },
      ],
    },
    drivers: [
      {
        id,
        version: '1',
        protocol: 'native',
        capabilities: ['chat'],
        remoteCancellation: false,
        modelRecipes: { version: '1', profiles: ['agent'], catalog: { id, revision: 'pinned', parameters: rules } },
        modelParametersSchema: { type: 'object', additionalProperties: true },
      },
    ],
  };
}

test('an instance draft selects its driver and parameter schema; an unknown driver ID selects none', () => {
  const c = catalog('Gemini');
  assert.equal(modelDriver('instances', { driver: 'Gemini' }, c).id, 'Gemini');
  assert.equal(modelDriver('instances', { driver: 'geminiGenerateContent' }, c), undefined);
  assert.equal(modelDriver('bindings', body(), c).id, 'Gemini');
});

test('all seven native catalogs produce optional typed aliases without enforcing advisory bounds', () => {
  for (const [id, api] of Object.entries(source.apis)) {
    const b = body(),
      c = catalog(id);
    validate('DriverCatalog', { items: c.drivers });
    assert.equal(modelDriver('bindings', b, c).id, id);
    const s = specialized('bindings', b, c, ['recipe', 'aliases'], { schema: {}, root: {} }).schema;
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
    b.recipe.aliases = { temperature: 100, future_alias: { nullable: null, disabled: false, empty: [], zero: 0 } };
    assert.deepEqual(configurationIssues('bindings', b, c), []);
    assert.equal(
      shape(specialized('bindings', b, c, ['parameters'], { schema: { type: 'object' }, root: {} }).schema),
      'json',
    );
  }
});

test('catalog drift and unknown drivers preserve old aliases without reinterpreting their types', () => {
  const b = body(),
    c = catalog('vLLM');
  b.recipe.aliases = { temperature: 'old representation' };
  assert.deepEqual(configurationIssues('bindings', b, c), [['recipe', 'aliases', 'temperature']]);
  b.recipe.catalogRevision = 'older';
  assert.equal(aliasCatalog('bindings', b, c), undefined);
  assert.deepEqual(configurationIssues('bindings', b, c), []);
  b.instance.revision = 2;
  assert.equal(modelDriver('bindings', b, c), undefined);
  assert.deepEqual(b.recipe.aliases, { temperature: 'old representation' });
  const future = catalog('futureEngine', {
    mode: { kind: 'enum', values: ['old'], initial: 'old' },
    opaque: { kind: 'future', initial: {} },
  });
  b.instance.revision = 1;
  b.recipe.catalogRevision = 'pinned';
  b.recipe.aliases = { mode: 'new-value', opaque: { new: false } };
  assert.equal(modelDriver('bindings', b, future).id, 'futureEngine');
  assert.deepEqual(configurationIssues('bindings', b, future), []);
});

test('native JSON, default layers, ordered duplicate queries and secret references round-trip without rewriting', async () => {
  const b = body();
  b.parameters = { reasoning: { future: null, enabled: false }, temperature: 0, empty: [], object: {}, future: '星 ē' };
  b.recipe = {
    ...b.recipe,
    aliases: { temperature: 0.5 },
    remove: ['/inherited/field'],
    requestOptions: {
      headers: { 'X-Future': { value: 'opaque' }, 'X-Auth': { secretRef: 'account/private', prefix: 'Bearer ' } },
      removeHeaders: ['X-Inherited'],
      query: [
        { name: 'mode', value: { value: 'a' } },
        { name: 'mode', value: { value: 'b' } },
      ],
    },
  };
  const storage = new Storage(),
    store = new Drafts(storage, 'host'),
    key = store.select('bindings', b, '0', 'new');
  store.mode(key, 'json');
  store.mode(key, 'form');
  const reopened = new Drafts(storage, 'host');
  assert.deepEqual(materialize(reopened.get(key)), b);
  validate('ModelBinding', b);
  let sent;
  await new Publisher(reopened, async ({ method, path }, value) => {
    assert.equal(method, 'POST');
    assert.equal(path, '/api/v2/config/bindings');
    sent = structuredClone(value);
    return value;
  }).publish(key);
  assert.deepEqual(sent, b);
  const defaults = {
    id: 'local',
    revision: 1,
    driver: 'vLLM',
    endpoint: 'http://localhost:8000',
    resourceGroup: 'gpu',
    maxConcurrency: 1,
    parameters: { contextMeter: 'utf8Estimate' },
    modelDefaults: {
      parameters: b.parameters,
      aliases: b.recipe.aliases,
      catalogRevision: 'pinned',
      requestOptions: b.recipe.requestOptions,
    },
  };
  validate('BackendInstance', defaults);
  const c = catalog('vLLM');
  assert.deepEqual(configurationIssues('instances', defaults, c), []);
  assert(aliasCatalog('instances', defaults, c));
});

test('partial alias input survives reload and cannot publish; fixing it retains native precedence and unknown fields', async () => {
  const b = body();
  b.parameters = { temperature: 0, future: false };
  b.recipe.aliases = { temperature: 0.7 };
  const storage = new Storage(),
    store = new Drafts(storage, 'host'),
    key = store.select('bindings', b, '0', 'new');
  store.buffer(key, ['recipe', 'aliases', 'temperature'], '-', 'number');
  const restored = new Drafts(storage, 'host');
  let sent = 0;
  await assert.rejects(
    new Publisher(restored, async () => {
      sent++;
    }).publish(key),
    { code: 'config.input' },
  );
  assert.equal(sent, 0);
  assert.equal(restored.get(key).buffers['["recipe","aliases","temperature"]'].text, '-');
  restored.buffer(key, ['recipe', 'aliases', 'temperature'], '-0.5', 'number');
  restored.mode(key, 'json');
  restored.mode(key, 'form');
  assert.equal(materialize(restored.get(key)).recipe.aliases.temperature, -0.5);
  assert.deepEqual(materialize(restored.get(key)).parameters, { temperature: 0, future: false });
});

test('lost model Recipe publication reuses exact native body and retains later draft edits', async () => {
  const b = body();
  b.parameters = { future: { n: 0, on: false } };
  const storage = new Storage(),
    store = new Drafts(storage, 'host'),
    key = store.select('bindings', b, '0', 'new'),
    posts = [];
  await assert.rejects(
    new Publisher(store, async ({ method }, v) => {
      if (method === 'POST') posts.push(structuredClone(v));
      throw new Failure('connection.failed', 'lost');
    }).publish(key),
    { code: 'config.uncertain' },
  );
  const reopened = new Drafts(storage, 'host');
  reopened.buffer(key, ['parameters'], '{"future":{"n":1}}', 'json');
  await new Publisher(reopened, async ({ method }, v) => {
    if (method === 'POST') {
      posts.push(structuredClone(v));
      return v;
    }
    throw new Failure('config.missing', 'missing', true);
  }).publish(key, true);
  assert.deepEqual(posts, [b, b]);
  assert.deepEqual(materialize(reopened.get(key)).parameters, { future: { n: 1 } });
});

test('recover a pending instance publication from the saved receipt', async () => {
  const storage = new Storage();
  const drafts = new Drafts(storage, 'local');
  const instance = {
    id: 'local',
    revision: 1,
    driver: 'Gemini',
    endpoint: 'http://localhost',
    resourceGroup: 'gpu',
    maxConcurrency: 1,
    parameters: { contextMeter: 'utf8Estimate' },
  };
  const key = drafts.select('instances', instance, '0', 'new');
  drafts.change(key, { pending: { expected: '0', body: instance } });
  const reopened = new Drafts(storage, 'local');
  await new Publisher(reopened, async ({ method }) => {
    assert.equal(method, 'GET');
    return instance;
  }).publish(key);
  assert.equal(reopened.get(key).pending, undefined);
  assert.deepEqual(materialize(reopened.get(key)), { ...instance, revision: 2 });
});
