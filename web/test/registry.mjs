import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  ApiPrefix,
  ConfigurationKinds,
  DefaultLocale,
  ProtocolFaults,
  Features,
  GatewayOperations,
  ProtocolHeaders,
  ProtocolLimits,
  Locales,
  MemoryOperations,
  HttpRoutes,
} from '@armillary/protocol';
import { Api, supports } from '../src/api.ts';
import { Failure } from '../src/protocol.ts';
import { contract, route, tableRoute } from '../src/routes.ts';
import { errorText, languages, normalize, translator } from '../src/l10n.ts';
import { catalogs } from '../src/catalogs.ts';
import { configTypes } from '../src/configSchemas.ts';
import { toolLabel } from '../src/features/conversation/tools.ts';
import { kinds, kindLabels } from '../src/features/configuration/useConfiguration.ts';

const sourceRoot = new URL('../src/', import.meta.url).pathname;
const generated = new Set(['validators.js', 'validators.d.ts', 'catalogs.ts', 'messages.ts', 'configSchemas.ts']);
function sources(directory) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) return sources(path);
    return /\.tsx?$/.test(entry.name) && !generated.has(entry.name) ? [path] : [];
  });
}

test('every registered operation resolves to its registered method and path', () => {
  for (const [path, method, operation, request, response] of HttpRoutes) {
    const parameters = Object.fromEntries([...path.matchAll(/\{([^}]+)\}/g)].map(([, name]) => [name, name]));
    const resolved = route(operation, parameters);
    assert.deepEqual(resolved, {
      operation,
      method: method.toUpperCase(),
      path: path.replace(/[{}]/g, ''),
      request,
      response,
    });
    assert.deepEqual(contract(operation), { request, response });
  }
});

test('path parameters are percent-encoded into their placeholders and the query is appended', () => {
  assert.equal(route('listSessions').path, '/api/v2/sessions');
  assert.equal(
    route('getSessionInput', { sessionId: 'a/b', inputId: '星 1' }).path,
    '/api/v2/sessions/a%2Fb/inputs/%E6%98%9F%201',
  );
  assert.equal(
    route('workflowActivities', { sessionId: 's', jobId: 'j' }, { stepPath: 'batch/0', after: '7' }).path,
    '/api/v2/sessions/s/jobs/j/activities?stepPath=batch%2F0&after=7',
  );
  assert.deepEqual(
    [route('deleteSessionCron', { sessionId: 's', cronId: 'c' })].map(({ method, path }) => [method, path]),
    [['DELETE', '/api/v2/sessions/s/crons/c']],
  );
});

test('every memory and gateway table operation resolves to exactly one registered route', () => {
  for (const [area, table] of [
    ['memory', MemoryOperations],
    ['gateway', GatewayOperations],
  ]) {
    for (const row of table) {
      const resolved = tableRoute(row);
      assert.equal(resolved.operation, row[3]);
      assert.equal(resolved.path, `${ApiPrefix}/${area}/${row[0]}`);
      assert.equal(resolved.method, 'POST');
      assert.deepEqual([resolved.request, resolved.response], [row[1], row[2]]);
    }
  }
  assert.throws(() => tableRoute(['sources/list', 'MemorySourceListOperation', 'MemorySourceList', 'unregistered']));
});

test('page sources hold no API path and no feature list of their own', () => {
  for (const path of sources(sourceRoot)) {
    const text = readFileSync(path, 'utf8');
    assert.equal(text.includes('/api/'), false, `${path} writes an API path`);
    if (!path.endsWith('/api.ts')) assert.equal(text.includes('features.includes'), false, `${path} reads features`);
  }
});

test('page sources name registered headers, limits and the default language through the registry', () => {
  const registered = [
    ...Object.values(ProtocolHeaders),
    String(ProtocolLimits.artifactBytes),
    String(ProtocolLimits.eventFrameBytes),
  ];
  for (const path of sources(sourceRoot)) {
    const text = readFileSync(path, 'utf8');
    for (const literal of registered) assert.equal(text.includes(literal), false, `${path} writes ${literal}`);
  }
  const page = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  assert.match(page, new RegExp(`<html lang="${DefaultLocale}">`));
  assert.equal(normalize('und'), DefaultLocale);
});

test('feature checks read the Host announcement', () => {
  const host = { features: ['workflowWaits'] };
  assert.equal(supports(host, 'workflowWaits'), true);
  for (const [feature] of Features) if (feature !== 'workflowWaits') assert.equal(supports(host, feature), false);
});

test('a failure carries the class the Host reported, and the registry class when the page raised it', async () => {
  assert.equal(new Failure('auth.required', 'x').class, 'unauthorized');
  assert.equal(new Failure('model.http', 'x').class, 'upstream');
  assert.equal(new Failure('unregistered.code', 'x').class, 'invalid');
  const saved = globalThis.fetch;
  let body = {
    error: { code: 'unregistered.code', class: 'conflict', message: 'm', params: {}, requestId: 'r', retryable: false },
  };
  globalThis.fetch = async () => Response.json(body, { status: 409 });
  try {
    const api = new Api();
    await assert.rejects(api.request(route('listSessions')), {
      code: 'unregistered.code',
      class: 'conflict',
      rejected: true,
    });
    body = { error: { code: 'unregistered.code', message: 'no class' } };
    await assert.rejects(api.request(route('listSessions')), { code: 'protocol.invalid', rejected: false });
  } finally {
    globalThis.fetch = saved;
  }
});

test('fault text is chosen by exact code, then by domain, then by class', () => {
  for (const [language] of Locales) {
    const t = translator(language);
    const text = (code, classification) => errorText(t, new Failure(code, 'fault', false, classification), 'host');
    // A code of a domain without text is presented by its class, and every registered class has text.
    const code = 'unregistered.code';
    assert.equal(text(code, 'invalid'), t('invalidError', { code }));
    assert.equal(text(code, 'unauthorized'), t('authError'));
    assert.equal(text(code, 'forbidden'), t('permissionError'));
    assert.equal(text(code, 'notFound'), t('notFoundError', { code }));
    assert.equal(text(code, 'conflict'), t('conflictError', { code }));
    assert.equal(text(code, 'limit'), t('limitError', { code }));
    assert.equal(text(code, 'internal'), t('storageError'));
    assert.equal(text(code, 'unsupported'), t('unsupportedError', { code }));
    assert.equal(text(code, 'upstream'), t('modelError'));
    assert.equal(text(code, 'unavailable'), t('unavailableError', { code }));
    assert.equal(text(code, 'timeout'), t('timeoutError', { code }));
    assert.equal(ProtocolFaults.classes.length, 11);
    for (const entry of ProtocolFaults.classes) assert.ok(text(code, entry.class));
    // An exact code keeps its own text whatever its class.
    assert.equal(text('config.revisionConflict', 'internal'), t('configConflict'));
    assert.equal(text('research.unsupported'), t('researchUnsupported'));
    assert.equal(text('workflow.signalState'), t('workflowSignalError'));
    // A code without text of its own is presented by its domain, the first segment, whatever its class.
    assert.equal(text('research.other', 'conflict'), t('researchError'));
    assert.equal(text('mcp.other'), t('mcpError'));
    assert.equal(text('config.other', 'notFound'), t('configError'));
    assert.equal(text('session.other'), t('sessionError'));
    assert.equal(text('run.invalidTransition'), t('sessionError'));
    assert.equal(text('workflow.signalOther'), t('workflowError'));
    assert.equal(text('auth.other'), t('authError'));
    assert.equal(text('storage.other'), t('storageError'));
    assert.equal(text('platform.sandbox', 'unsupported'), t('platformError'));
    for (const lost of ['connection.failed', 'connection.stream', 'connection.idle'])
      assert.equal(text(lost), t('connectionError', { server: 'host' }));
    // The domain is the whole first segment: a code that merely begins with the name of a domain is not in it.
    assert.equal(text('configuration.other', 'conflict'), t('conflictError', { code: 'configuration.other' }));
    assert.equal(text('toString', 'timeout'), t('timeoutError', { code: 'toString' }));
  }
});

test('a tool call is labelled by the display key of its pinned definition, not by its name', () => {
  const definition = (name, displayKey) => ({
    name,
    description: '',
    inputSchema: {},
    outputSchema: {},
    sideEffect: 'none',
    implementationDigest: '0'.repeat(64),
    attributes: { displayKey, approval: { kind: 'never' }, scope: 'both', capture: true, selfRecorded: false },
  });
  const t = translator('en');
  const definitions = [
    definition('Renamed', 'file.read'),
    definition('Read', 'vendor.custom'),
    definition('Run', 'command'),
  ];
  assert.equal(toolLabel(definitions, 'Renamed', t), t('toolRead'));
  assert.equal(toolLabel(definitions, 'Run', t), t('toolExec'));
  assert.equal(toolLabel(definitions, 'Read', t), 'Read');
  assert.equal(toolLabel(definitions, 'Unpinned', t), 'Unpinned');
  assert.equal(toolLabel([], 'Read', t), 'Read');
  // A worker tool that runs as a plain process is marked; a sandboxed one is not.
  const worker = (name, isolation) => {
    const value = definition(name, 'worker');
    value.attributes.isolation = isolation;
    return value;
  };
  const workers = [worker('vision.read', 'process'), worker('speech.read', 'sandbox')];
  for (const language of ['en', 'zh-Hans', 'la']) {
    const translate = translator(language);
    const marked = toolLabel(workers, 'vision.read', translate);
    assert.equal(marked, translate('toolProcessIsolated', { tool: 'vision.read' }));
    assert.ok(marked.startsWith('vision.read') && marked.length > 'vision.read'.length, marked);
    assert.equal(toolLabel(workers, 'speech.read', translate), 'speech.read');
  }
});

test('configuration kinds are the registered kinds, each with a schema and a label', () => {
  assert.deepEqual(
    kinds,
    ConfigurationKinds.map(([kind]) => kind),
  );
  assert.deepEqual(configTypes, Object.fromEntries(ConfigurationKinds));
  const t = translator('en');
  for (const kind of kinds) assert.ok(t(kindLabels[kind]));
  assert.deepEqual(Object.keys(kindLabels).sort(), [...kinds].sort());
});

test('languages are the registered languages, each with a catalog and a locale directory', () => {
  const tags = Locales.map(([tag]) => tag);
  assert.deepEqual(
    languages,
    Locales.map(([tag, name]) => ({ tag, name })),
  );
  assert.deepEqual(Object.keys(catalogs), tags);
  const directories = readdirSync(new URL('../../locales/', import.meta.url), { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && readdirSync(join(entry.parentPath, entry.name)).includes('messages.ftl'))
    .map((entry) => entry.name);
  assert.deepEqual(directories.sort(), [...tags].sort());
  for (const tag of tags) {
    assert.equal(normalize(tag), tag);
    assert.equal(normalize(tag.toUpperCase()), tag);
    assert.equal(normalize(tag.replaceAll('-', '_')), tag);
  }
});

test('a browser language selects the registered language with the same primary subtag', () => {
  assert.equal(normalize('zh-CN'), 'zh-Hans');
  assert.equal(normalize('zh'), 'zh-Hans');
  assert.equal(normalize('la_VA'), 'la');
  assert.equal(normalize('en-GB'), 'en');
  assert.equal(normalize('fr-FR'), 'en');
  assert.equal(normalize('lab'), 'en');
});
