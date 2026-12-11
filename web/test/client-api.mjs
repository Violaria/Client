import test from 'node:test';
import assert from 'node:assert/strict';
import { Api } from '../src/api.ts';
import { CallDecoder, ownedBySession } from '../src/protocol.ts';
import { sessionLost } from '../src/app/events.ts';
import { Failure } from '../src/protocol.ts';
import { callRequest, controlValue, controlValues } from '../src/features/models/client.ts';
import { grantOf, grantText } from '../src/features/access/client.ts';

const call = {
  Id: 'call_1',
  Status: 'Completed',
  Model: {
    Route: { Id: 'pool', Revision: 1 },
    Candidate: 'brain',
    Recipe: { Id: 'brain', Revision: 1 },
    Instance: { Id: 'local', Revision: 1 },
    ProviderModel: 'fixture',
  },
  Output: { Role: 'Assistant', Blocks: [{ Kind: 'Text', Text: 'Hello' }] },
  CreatedAt: '2026-11-13T00:00:00Z',
  UpdatedAt: '2026-11-13T00:00:01Z',
};
const delta = { Sequence: '1', Kind: 'Output.Delta', Delta: { Block: 0, Kind: 'Text', Text: 'Hel' } };
const completed = { Sequence: '2', Kind: 'Call.Completed', Call: call };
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
    events.map((event) => event.Kind),
    ['Output.Delta', 'Call.Completed'],
  );
  assert.throws(() => new CallDecoder('call_1').push(bytes(frame(completed, 'call_2:2'))), { code: 'Events.Id' });
  assert.throws(() => new CallDecoder('call_1').push(bytes(frame(delta, 'call_1:1'))), { code: 'Events.Id' });
  assert.throws(
    () => new CallDecoder('call_1').push(bytes('event: Protocol.Error\ndata: {"Code":"Auth.KeyRevoked"}\n\n')),
    { code: 'Auth.KeyRevoked' },
  );
});

test('control fields admit only values their contract allows; an empty field keeps the default', () => {
  const controls = {
    effort: { Kind: 'Enum', Values: ['low', 'high'], Default: 'low' },
    thinking: { Kind: 'Boolean', Default: false },
    topK: { Kind: 'Integer', Minimum: 1, Maximum: 100, Default: 17 },
    temperature: { Kind: 'Number', Minimum: 0, Maximum: 2, Default: 1 },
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
  const stop = { Kind: 'List', MaxItems: 2, Default: null };
  assert.deepEqual(controlValue(stop, 'END\nSTOP'), { value: ['END', 'STOP'] });
  assert.deepEqual(controlValue(stop, 'a\nb\nc'), { error: 'range' });
  assert.deepEqual(callRequest('hi', ' ', {}), {
    Messages: [{ Role: 'User', Blocks: [{ Kind: 'Text', Text: 'hi' }] }],
  });
  assert.deepEqual(callRequest('hi', 'Be brief.', { topK: 23 }, 'call_0'), {
    Messages: [{ Role: 'User', Blocks: [{ Kind: 'Text', Text: 'hi' }] }],
    System: 'Be brief.',
    Controls: { topK: 23 },
    After: 'call_0',
  });
});

test('grant fields name all resources, listed IDs or none', () => {
  assert.deepEqual(grantOf('All'), { Kind: 'All' });
  assert.deepEqual(grantOf(' pool, local ,pool,'), { Kind: 'Ids', Ids: ['pool', 'local'] });
  assert.deepEqual(grantOf(''), { Kind: 'Ids', Ids: [] });
  assert.equal(grantText({ Kind: 'Ids', Ids: ['a', 'b'] }), 'a, b');
  assert.equal(grantText({ Kind: 'All' }), 'All');
});

test('an artifact belongs to a Session only when its owner names that Session', () => {
  const ref = { Owner: { Kind: 'Session', Id: 's' } };
  assert(ownedBySession(ref, 's'));
  assert(!ownedBySession(ref, 'other'));
  assert(!ownedBySession({ Owner: { Kind: 'Call', Id: 's' } }, 's'));
});

test('a key that stops authenticating ends the browser session', () => {
  for (const code of ['Auth.Required', 'Auth.KeyRevoked', 'Auth.KeyExpired', 'Auth.PrincipalDisabled']) {
    assert(sessionLost(new Failure(code, '')), code);
  }
  assert(!sessionLost(new Failure('Auth.ScopeMissing', '')));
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
    await api.followCall('call_1', new AbortController().signal, (event) => kinds.push(event.Kind));
    assert.deepEqual(kinds, ['Output.Delta', 'Call.Completed']);
    assert.deepEqual(requested, ['/Api/V3/Calls/call_1/Events?After=0']);
    assert.equal(api.holds('calls:write'), false);
    api.identity = { Access: { Scopes: ['calls:write'] } };
    assert.equal(api.holds('calls:write'), true);
  } finally {
    globalThis.fetch = saved;
  }
});
