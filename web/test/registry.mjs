import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { quenyaTengwar } from '../../tools/tengwar.mjs';
import { join } from 'node:path';
import {
  ApiPrefix,
  ConfigurationKinds,
  ProtocolFaults,
  Features,
  GatewayOperations,
  ProtocolHeaders,
  ProtocolLimits,
  MemoryOperations,
  HttpRoutes,
} from '@armillary/protocol';
import { Api, supports } from '../src/api.ts';
import { Failure } from '../src/protocol.ts';
import { contract, route, tableRoute } from '../src/routes.ts';
import { errorText, languages, normalize, translator } from '../src/l10n.ts';
import { catalogs, defaultLanguage } from '../src/catalogs.ts';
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
  assert.equal(route('ListSessions').path, '/Api/V3/Sessions');
  assert.equal(
    route('GetSessionInput', { SessionId: 'a/b', InputId: '星 1' }).path,
    '/Api/V3/Sessions/a%2Fb/Inputs/%E6%98%9F%201',
  );
  assert.equal(
    route('WorkflowActivities', { SessionId: 's', JobId: 'j' }, { StepPath: 'batch/0', After: '7' }).path,
    '/Api/V3/Sessions/s/Jobs/j/Activities?StepPath=batch%2F0&After=7',
  );
  assert.deepEqual(
    [route('DeleteSessionCron', { SessionId: 's', CronId: 'c' })].map(({ method, path }) => [method, path]),
    [['DELETE', '/Api/V3/Sessions/s/Crons/c']],
  );
});

test('every memory and gateway table operation resolves to exactly one registered route', () => {
  for (const [area, table] of [
    ['Memory', MemoryOperations],
    ['Gateway', GatewayOperations],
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
    String(ProtocolLimits.ArtifactBytes),
    String(ProtocolLimits.EventFrameBytes),
  ];
  for (const path of sources(sourceRoot)) {
    const text = readFileSync(path, 'utf8');
    for (const literal of registered) assert.equal(text.includes(literal), false, `${path} writes ${literal}`);
  }
  const page = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  assert.match(page, new RegExp(`<html lang="${defaultLanguage}">`));
  assert.equal(normalize('und'), defaultLanguage);
});

test('feature checks read the Host announcement', () => {
  const host = { features: ['WorkflowWaits'] };
  assert.equal(supports(host, 'WorkflowWaits'), true);
  for (const [feature] of Features) if (feature !== 'WorkflowWaits') assert.equal(supports(host, feature), false);
});

test('a failure carries the class the Host reported, and the registry class when the page raised it', async () => {
  assert.equal(new Failure('Auth.Required', 'x').class, 'Unauthorized');
  assert.equal(new Failure('Model.Http', 'x').class, 'Upstream');
  assert.equal(new Failure('Unregistered.Code', 'x').class, 'Invalid');
  const saved = globalThis.fetch;
  let body = {
    Error: { Code: 'Unregistered.Code', Class: 'Conflict', Message: 'm', Params: {}, RequestId: 'r', Retryable: false },
  };
  globalThis.fetch = async () => Response.json(body, { status: 409 });
  try {
    const api = new Api();
    await assert.rejects(api.request(route('ListSessions')), {
      code: 'Unregistered.Code',
      class: 'Conflict',
      rejected: true,
    });
    body = { Error: { Code: 'Unregistered.Code', Message: 'no class' } };
    await assert.rejects(api.request(route('ListSessions')), { code: 'Protocol.Invalid', rejected: false });
  } finally {
    globalThis.fetch = saved;
  }
});

test('fault text is chosen by exact code, then by domain, then by class', () => {
  for (const { tag: language } of languages) {
    const t = translator(language);
    const text = (code, classification) => errorText(t, new Failure(code, 'fault', false, classification), 'host');
    // A code of a domain without text is presented by its class, and every registered class has text.
    const code = 'Unregistered.Code';
    assert.equal(text(code, 'Invalid'), t('invalidError', { Code: code }));
    assert.equal(text(code, 'Unauthorized'), t('authError'));
    assert.equal(text(code, 'Forbidden'), t('permissionError'));
    assert.equal(text(code, 'NotFound'), t('notFoundError', { Code: code }));
    assert.equal(text(code, 'Conflict'), t('conflictError', { Code: code }));
    assert.equal(text(code, 'Limit'), t('limitError', { Code: code }));
    assert.equal(text(code, 'RateLimited'), t('gatewayRateLimited'));
    assert.equal(text('Gateway.RateLimited'), t('gatewayRateLimited'));
    assert.equal(text(code, 'Internal'), t('storageError'));
    assert.equal(text(code, 'Unsupported'), t('unsupportedError', { Code: code }));
    assert.equal(text(code, 'Upstream'), t('modelError'));
    assert.equal(text(code, 'Unavailable'), t('unavailableError', { Code: code }));
    assert.equal(text(code, 'Timeout'), t('timeoutError', { Code: code }));
    assert.equal(ProtocolFaults.Classes.length, 12);
    for (const entry of ProtocolFaults.Classes) assert.ok(text(code, entry.Class));
    // An exact code keeps its own text whatever its class.
    assert.equal(text('Config.RevisionConflict', 'Internal'), t('configConflict'));
    assert.equal(text('Research.Unsupported'), t('researchUnsupported'));
    assert.equal(text('Workflow.SignalState'), t('workflowSignalError'));
    // A code without text of its own is presented by its domain, the first segment, whatever its class.
    assert.equal(text('Research.Other', 'Conflict'), t('researchError'));
    assert.equal(text('Mcp.Other'), t('mcpError'));
    assert.equal(text('Config.Other', 'NotFound'), t('configError'));
    assert.equal(text('Session.Other'), t('sessionError'));
    assert.equal(text('Run.InvalidTransition'), t('sessionError'));
    assert.equal(text('Workflow.SignalOther'), t('workflowError'));
    assert.equal(text('Auth.Other'), t('authError'));
    assert.equal(text('Storage.Other'), t('storageError'));
    assert.equal(text('Platform.Sandbox', 'Unsupported'), t('platformError'));
    for (const lost of ['Connection.Failed', 'Connection.Stream', 'Connection.Idle'])
      assert.equal(text(lost), t('connectionError', { Server: 'host' }));
    // The domain is the whole first segment: a code that merely begins with the name of a domain is not in it.
    assert.equal(text('Configuration.Other', 'Conflict'), t('conflictError', { Code: 'Configuration.Other' }));
    assert.equal(text('toString', 'Timeout'), t('timeoutError', { Code: 'toString' }));
  }
});

test('a tool call is labelled by the display key of its pinned definition, not by its name', () => {
  const definition = (name, displayKey) => ({
    Name: name,
    Description: '',
    InputSchema: {},
    OutputSchema: {},
    SideEffect: 'None',
    ImplementationDigest: '0'.repeat(64),
    Attributes: {
      DisplayKey: displayKey,
      Approval: { Kind: 'Never' },
      Scope: 'Both',
      Capture: true,
      SelfRecorded: false,
    },
  });
  const t = translator('en');
  const definitions = [
    definition('Renamed', 'File.Read'),
    definition('Read', 'Vendor.Custom'),
    definition('Run', 'Command'),
  ];
  assert.equal(toolLabel(definitions, 'Renamed', t), t('toolRead'));
  assert.equal(toolLabel(definitions, 'Run', t), t('toolExec'));
  assert.equal(toolLabel(definitions, 'Read', t), 'Read');
  assert.equal(toolLabel(definitions, 'Unpinned', t), 'Unpinned');
  assert.equal(toolLabel([], 'Read', t), 'Read');
  // A worker tool that runs as a plain process is marked; a sandboxed one is not.
  const worker = (name, isolation) => {
    const value = definition(name, 'Worker');
    value.Attributes.Isolation = isolation;
    return value;
  };
  const workers = [worker('Vision.Read', 'Process'), worker('Speech.Read', 'Sandbox')];
  for (const language of ['en', 'zh-Hans', 'la']) {
    const translate = translator(language);
    const marked = toolLabel(workers, 'Vision.Read', translate);
    assert.equal(marked, translate('toolProcessIsolated', { Tool: 'Vision.Read' }));
    assert.ok(marked.startsWith('Vision.Read') && marked.length > 'Vision.Read'.length, marked);
    assert.equal(toolLabel(workers, 'Speech.Read', translate), 'Speech.Read');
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

test('the languages are the locale directories, each with its own name and direction', () => {
  const directories = readdirSync(new URL('../../locales/', import.meta.url), { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && readdirSync(join(entry.parentPath, entry.name)).includes('messages.ftl'))
    .map((entry) => entry.name)
    .sort();
  const tags = languages.map(({ tag }) => tag);
  // A language written in another script by the generator is its folder's tag with that script.
  const derived = tags.filter((tag) => !directories.includes(tag));
  assert.deepEqual(tags.filter((tag) => directories.includes(tag)).sort(), directories);
  for (const tag of derived) assert.ok(directories.includes(tag.split('-')[0]) && /-[A-Z][a-z]{3}$/.test(tag), tag);
  assert.deepEqual(Object.keys(catalogs), tags);
  assert.ok(tags.includes(defaultLanguage));
  for (const { tag, name, dir } of languages) {
    assert.equal(translator(tag)('languageName'), name);
    assert.equal(dir, ['ar', 'he', 'fa', 'ur', 'yi'].includes(tag.split('-')[0]) ? 'rtl' : 'ltr');
    assert.equal(normalize(tag), tag);
    assert.equal(normalize(tag.toUpperCase()), tag);
    assert.equal(normalize(tag.replaceAll('-', '_')), tag);
  }
});

test('the language menu keeps related scripts together and appends new locales in tag order', () => {
  const tags = languages.map(({ tag }) => tag);
  const ordered = 'zh-Hans zh-Hant en ja fr de es pt-BR pt-PT it ru el ar he fa la sa qya qya-Teng'.split(' ');
  assert.deepEqual(tags, [...ordered, ...tags.filter((tag) => !ordered.includes(tag)).sort()]);
  assert.equal(translator('zh-Hant')('languageName'), '繁體中文');
  assert.equal(translator('pt-BR')('languageName'), 'Português');
  assert.equal(translator('pt-PT')('languageName'), 'Português (Portugal)');
  assert.equal(normalize('pt'), 'pt-BR');
  assert.equal(normalize('pt_BR.UTF-8'), 'pt-BR');
  assert.equal(normalize('pt_PT.UTF-8'), 'pt-PT');
  assert.match(translator('pt-BR')('keyFile'), /arquivo/i);
  assert.match(translator('pt-PT')('keyFile'), /ficheiro/i);
  assert.equal(normalize('qya-Latn'), 'qya');
  assert.equal(defaultLanguage, 'en');
});

test('a message a language lacks is shown in English', () => {
  const english = translator(defaultLanguage);
  const keys = (text) => new Set([...text.matchAll(/^([A-Za-z][\w-]*) =/gm)].map(([, key]) => key));
  // Messages without arguments, so each can be shown as it is.
  const plain = [...keys(catalogs[defaultLanguage])].filter((key) => {
    try {
      english(key);
      return true;
    } catch {
      return false;
    }
  });
  for (const { tag } of languages) {
    const t = translator(tag);
    const own = keys(catalogs[tag]);
    for (const key of plain) if (!own.has(key)) assert.equal(t(key), english(key));
  }
});

test('a browser language selects the same tag, then the same script, then the same language', () => {
  assert.equal(normalize('zh-CN'), 'zh-Hans');
  assert.equal(normalize('zh'), 'zh-Hans');
  assert.equal(normalize('zh_CN.UTF-8'), 'zh-Hans');
  if (languages.some(({ tag }) => tag === 'zh-Hant')) {
    assert.equal(normalize('zh-TW'), 'zh-Hant');
    assert.equal(normalize('zh_HK.UTF-8'), 'zh-Hant');
    assert.equal(normalize('zh-Hant-SG'), 'zh-Hant');
  }
  assert.equal(normalize('la_VA'), 'la');
  assert.equal(normalize('en-GB'), 'en');
  assert.equal(normalize('lab'), 'en');
  assert.equal(normalize('xx-XX'), 'en');
});

test('Quenya in the Latin alphabet is written in tengwar of the classical mode', () => {
  const codes = (text) => [...text].map((letter) => letter.codePointAt(0).toString(16)).join(' ');
  // Elen: a short carrier with the acute, lambe with the acute, númen.
  assert.equal(codes(quenyaTengwar('Elen')), 'e02e e046 e022 e046 e010');
  // Long vowels sit on the long carrier; a doubled consonant takes the bar below.
  assert.equal(codes(quenyaTengwar('síla lúmenn')), 'e024 e02c e044 e022 e040 20 e022 e02c e04c e011 e046 e010 e051');
  // Quesse with the acute, númen with two dots below, the a above.
  assert.equal(codes(quenyaTengwar('Quenya')), 'e003 e046 e010 e043 e040');
  // R before a vowel is rómen, otherwise óre; a silme carrying a vowel is turned over.
  assert.equal(codes(quenyaTengwar('aure hrísë')), 'e02b e040 e020 e046 20 e028 e020 e02c e044 e025 e046');
  // Names, words in capitals, digits and punctuation stay as written.
  assert.equal(quenyaTengwar('Armillary CLI 3 · JSON'), 'Armillary CLI 3 · JSON');
});

test('Quenya preserves literal commands, brands, option names and keyboard shortcuts', () => {
  for (const literal of [
    'armillary session create --recipe Local --workspace Project',
    '/gateway usage FROM UNTIL AFTER [--instance INSTANCE]',
    'https://localhost',
    'Alt+Enter · Ctrl+C · F1',
    'Models:Read · Calls:Write · Git · OpenAI',
  ])
    assert.equal(quenyaTengwar('Á yuhta ' + literal), quenyaTengwar('Á yuhta ') + literal);
  assert.equal(quenyaTengwar('ñw'), quenyaTengwar('nw'));
  assert.equal(quenyaTengwar('ndy nty'), '\uE004\uE043 \uE00C\uE043');
  assert.notEqual(quenyaTengwar('i'), 'i');
});
