import test from 'node:test';
import assert from 'node:assert/strict';
import { Api } from '../src/api.ts';
import { CallDecoder, ownedBySession } from '../src/protocol.ts';
import { sessionLost } from '../src/app/events.ts';
import { Failure } from '../src/protocol.ts';
import { callRequest, controlValue, controlValues } from '../src/features/models/client.ts';
import { grantOf, grantText } from '../src/features/access/client.ts';

const call = {
  id: 'call_1',
  status: 'completed',
  model: {
    route: { id: 'pool', revision: 1 },
    candidate: 'brain',
    recipe: { id: 'brain', revision: 1 },
    instance: { id: 'local', revision: 1 },
    providerModel: 'fixture',
  },
  output: { role: 'assistant', blocks: [{ kind: 'text', text: 'Hello' }] },
  createdAt: '2026-11-13T00:00:00Z',
  updatedAt: '2026-11-13T00:00:01Z',
};
const delta = { sequence: '1', kind: 'output.delta', delta: { block: 0, kind: 'text', text: 'Hel' } };
const completed = { sequence: '2', kind: 'call.completed', call };
const frame = (data, id) =>
  `event: armillary\n${id === undefined ? '' : `id: ${id}\n`}data: ${JSON.stringify(data)}\n\n`;
const bytes = (text) => new TextEncoder().encode(text);

test('a call stream takes deltas without IDs and status events under their own call', () => {
  const decoder = new CallDecoder('call_1');
  const stream = bytes(frame(delta) + ': keep-alive\n\n' + frame(completed, 'call_1:2'));
  // A frame split across reads is decoded once it is complete.
  assert.deepEqual(decoder.push(stream.slice(0, 25)), []);
  const events = decoder.push(stream.slice(25));
  assert.deepEqual(
    events.map((event) => event.kind),
    ['output.delta', 'call.completed'],
  );
  assert.throws(() => new CallDecoder('call_1').push(bytes(frame(completed, 'call_2:2'))), { code: 'events.id' });
  assert.throws(() => new CallDecoder('call_1').push(bytes(frame(delta, 'call_1:1'))), { code: 'events.id' });
  assert.throws(
    () => new CallDecoder('call_1').push(bytes('event: protocol.error\ndata: {"code":"auth.keyRevoked"}\n\n')),
    { code: 'auth.keyRevoked' },
  );
});

test('control fields admit only values their contract allows; an empty field keeps the default', () => {
  const controls = {
    effort: { kind: 'enum', values: ['low', 'high'], default: 'low' },
    thinking: { kind: 'boolean', default: false },
    topK: { kind: 'integer', minimum: 1, maximum: 100, default: 17 },
    temperature: { kind: 'number', minimum: 0, maximum: 2, default: 1 },
  };
  assert.deepEqual(controlValue(controls.effort, ''), {});
  assert.deepEqual(controlValue(controls.effort, 'high'), { value: 'high' });
  assert.deepEqual(controlValue(controls.effort, 'extreme'), { error: 'invalid' });
  assert.deepEqual(controlValue(controls.thinking, 'false'), { value: false });
  assert.deepEqual(controlValue(controls.topK, '17.5'), { error: 'invalid' });
  assert.deepEqual(controlValue(controls.topK, '101'), { error: 'range' });
  assert.deepEqual(controlValue(controls.temperature, '0.7'), { value: 0.7 });
  assert.deepEqual(controlValues(controls, { topK: '23', thinking: 'true' }), { topK: 23, thinking: true });
  assert.equal(controlValues(controls, { topK: '0' }), null);
  const stop = { kind: 'list', maxItems: 2, default: null };
  assert.deepEqual(controlValue(stop, 'END\nSTOP'), { value: ['END', 'STOP'] });
  assert.deepEqual(controlValue(stop, 'a\nb\nc'), { error: 'range' });
  assert.deepEqual(callRequest('hi', ' ', {}), {
    messages: [{ role: 'user', blocks: [{ kind: 'text', text: 'hi' }] }],
  });
  assert.deepEqual(callRequest('hi', 'Be brief.', { topK: 23 }, 'call_0'), {
    messages: [{ role: 'user', blocks: [{ kind: 'text', text: 'hi' }] }],
    system: 'Be brief.',
    controls: { topK: 23 },
    after: 'call_0',
  });
});

test('grant fields name all resources, listed IDs or none', () => {
  assert.deepEqual(grantOf('all'), { kind: 'all' });
  assert.deepEqual(grantOf(' pool, local ,pool,'), { kind: 'ids', ids: ['pool', 'local'] });
  assert.deepEqual(grantOf(''), { kind: 'ids', ids: [] });
  assert.equal(grantText({ kind: 'ids', ids: ['a', 'b'] }), 'a, b');
  assert.equal(grantText({ kind: 'all' }), 'all');
});

test('an artifact belongs to a Session only when its owner names that Session', () => {
  const ref = { owner: { kind: 'session', id: 's' } };
  assert(ownedBySession(ref, 's'));
  assert(!ownedBySession(ref, 'other'));
  assert(!ownedBySession({ owner: { kind: 'call', id: 's' } }, 's'));
});

test('a key that stops authenticating ends the browser session', () => {
  for (const code of ['auth.required', 'auth.keyRevoked', 'auth.keyExpired', 'auth.principalDisabled']) {
    assert(sessionLost(new Failure(code, '')), code);
  }
  assert(!sessionLost(new Failure('auth.scopeMissing', '')));
});

test('following a call delivers its events in order and ends with its terminal event', async () => {
  const saved = globalThis.fetch;
  const requested = [];
  globalThis.fetch = async (path) => {
    requested.push(path);
    const body = new ReadableStream({
      start(controller) {
        controller.enqueue(bytes(frame(delta)));
        controller.enqueue(bytes(frame(completed, 'call_1:2')));
        // The stream stays open: the terminal event, not its end, finishes the call.
      },
    });
    return new Response(body, { headers: { 'Content-Type': 'text/event-stream' } });
  };
  try {
    const api = new Api();
    const kinds = [];
    await api.followCall('call_1', new AbortController().signal, (event) => kinds.push(event.kind));
    assert.deepEqual(kinds, ['output.delta', 'call.completed']);
    assert.deepEqual(requested, ['/api/v2/calls/call_1/events?after=0']);
    assert.equal(api.holds('calls:write'), false);
    api.identity = { access: { scopes: ['calls:write'] } };
    assert.equal(api.holds('calls:write'), true);
  } finally {
    globalThis.fetch = saved;
  }
});
