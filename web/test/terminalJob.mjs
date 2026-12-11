import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { ProtocolLimits } from '@armillary/protocol';
import { Filter } from '../src/features/terminalJob/filter.ts';
import { Screen, input, request, view } from '../src/features/terminalJob/model.ts';
import { TerminalSubmissions, receipt } from '../src/features/terminalJob/intent.ts';
import { digest } from '../src/digest.ts';
import { Failure } from '../src/protocol.ts';
import { Api } from '../src/api.ts';
import { route } from '../src/routes.ts';
const identity = { Version: '1', InstanceId: 'holder', SessionId: 's', JobId: 'j', LaunchDigest: 'a'.repeat(64) };
const base = {
  Identity: identity,
  State: 'Running',
  Size: { Rows: 24, Columns: 80 },
  FirstCursor: '0',
  NextCursor: '0',
  Data: '',
  Gap: false,
  AppliedSequence: '0',
  CancelRequested: false,
};
function observation(text, after = 0, extra = {}) {
  const data = Buffer.from(text);
  return {
    Value: {
      ...base,
      FirstCursor: String(after),
      NextCursor: String(after + data.length),
      Data: data.toString('base64'),
      ...extra,
    },
    Text: '',
    Truncated: false,
  };
}
const mutation = { identity, request: request(base, input('星月', true)) };
function acknowledgement(m = mutation) {
  const plan = { JobId: 'j', BindingDigest: 'b'.repeat(64), Request: m.request };
  return {
    Preview: { Kind: 'JobInteraction', Digest: digest(plan), JobInteraction: plan },
    Value: { ...base, AppliedSequence: m.request.Sequence },
  };
}
class Memory {
  values = new Map();
  getItem(key) {
    return this.values.get(key) ?? null;
  }
  setItem(key, value) {
    this.values.set(key, value);
  }
  removeItem(key) {
    this.values.delete(key);
  }
}
const exclusive = async (_key, operation) => operation();
test('terminal transport bounds streamed JSON before parsing it', async () => {
  const prior = globalThis.fetch;
  let cancelled = false;
  try {
    globalThis.fetch = async () =>
      new Response(
        new ReadableStream({
          pull(controller) {
            controller.enqueue(new Uint8Array(1024));
          },
          cancel() {
            cancelled = true;
          },
        }),
      );
    const api = new Api();
    await assert.rejects(
      api.request(route('ObserveJob', { SessionId: 's', JobId: 'j' }), undefined, {}, { bytes: 128 }),
      (error) => error.code === 'Protocol.Invalid',
    );
    assert.equal(cancelled, true);
  } finally {
    globalThis.fetch = prior;
  }
});
test('shared terminal controls and split Unicode never leak external control strings', () => {
  const fixtures = JSON.parse(readFileSync(new URL('../../fixtures/terminalJob.json', import.meta.url), 'utf8'));
  for (const fixture of fixtures) {
    const filter = new Filter();
    assert.equal(
      fixture.chunks
        .map((data, index) => filter.push(Buffer.from(data, 'base64'), index === fixture.chunks.length - 1))
        .join(''),
      fixture.filtered,
      fixture.Name,
    );
  }
  const filter = new Filter();
  assert.equal(filter.push(Buffer.from('\x1b]52;c;')), '');
  for (let n = 0; n < 200; n++) assert.equal(filter.push(Buffer.alloc(65536, 65)), '');
  assert.equal(filter.push(Buffer.from('\x07safe')), 'safe');
});
test('observations reject malformed bytes, owners, cursors and regressing sequences before screen changes', () => {
  const screen = new Screen();
  screen.accept(observation('abc'), 's', 'j');
  for (const extra of [
    { FirstCursor: '2' },
    { Gap: true },
    { Identity: { ...identity, InstanceId: 'other' } },
    { Data: 'YQ==' },
    { Data: 'YQ' },
    { Size: { Rows: 501, Columns: 80 } },
    { extra: true },
  ]) {
    assert.throws(() => screen.accept(observation('', 3, extra), 's', 'j'));
    assert.equal(screen.cursor, '3');
  }
  assert.throws(() => screen.accept(observation('', 3), 'other', 'j'));
  screen.accept(observation('', 3, { AppliedSequence: '2' }), 's', 'j');
  assert.throws(() => screen.accept(observation('', 3, { AppliedSequence: '1' }), 's', 'j'));
  assert.throws(() =>
    view({
      ...base,
      Data: Buffer.alloc(ProtocolLimits.PtyOutputBytes + 1).toString('base64'),
      NextCursor: String(ProtocolLimits.PtyOutputBytes + 1),
    }),
  );
});
test('gaps and the cumulative parser budget reset and mark incomplete output', () => {
  const screen = new Screen();
  assert.equal(screen.accept(observation('tail', 100, { Gap: true }), 's', 'j').reset, true);
  assert.equal(screen.incomplete, true);
  const bounded = new Screen();
  for (let n = 0; n < 16; n++) bounded.accept(observation('x'.repeat(65536), n * 65536), 's', 'j');
  assert.equal(bounded.incomplete, false);
  assert.equal(bounded.accept(observation('z', 1048576), 's', 'j').reset, true);
  assert.equal(bounded.incomplete, true);
});
test('composed input uses byte limits and requires named control actions', () => {
  assert.throws(() => input('x\x1b[2J'));
  assert.throws(() => input('中'.repeat(1366)));
  assert.equal(Buffer.from(input('中文', true).Data, 'base64').toString(), '中文\n');
  assert.throws(() => request({ ...base, State: 'Exited' }, input('x')));
  assert.throws(() => request({ ...base, AppliedSequence: '4096' }, input('x')));
});
test('terminal receipt binds exact request, holder, sequence, preview digest and resize dimensions', () => {
  receipt(mutation, acknowledgement(), 's');
  for (const change of [
    (ack) => (ack.Value.Identity = { ...identity, JobId: 'other' }),
    (ack) => (ack.Value.AppliedSequence = '2'),
    (ack) => (ack.Preview.Digest = 'c'.repeat(64)),
    (ack) => (ack.Preview.JobInteraction.Request.Operation = input('other')),
  ]) {
    const ack = acknowledgement();
    change(ack);
    assert.throws(() => receipt(mutation, ack, 's'));
  }
  const resized = { identity, request: request(base, { Kind: 'Resize', Size: { Rows: 20, Columns: 60 } }) };
  assert.throws(() => receipt(resized, acknowledgement(resized), 's'));
});
test('lost, rejected and malformed replies retain exactly one original terminal intent across reopening', async () => {
  const storage = new Memory(),
    calls = [];
  let round = 0;
  const make = () =>
    new TerminalSubmissions(storage, 'host:actor', exclusive, 'j', async (p) => {
      assert.ok(storage.getItem(make().key('s')));
      calls.push(structuredClone(p.mutation));
      if (round++ === 0) throw new Failure('Connection.Failed', 'lost');
      if (round === 2) throw new Failure('Job.InteractionConflict', 'after effect', true);
      if (round === 3) return { ...acknowledgement(), Value: { ...base, AppliedSequence: '9' } };
      return acknowledgement();
    });
  await assert.rejects(make().send('s', mutation));
  await assert.rejects(make().send('s', { ...mutation, request: request(base, input('replacement')) }));
  for (let n = 0; n < 2; n++) {
    await assert.rejects(make().send('s'));
    assert.deepEqual(make().pending('s').mutation, mutation);
  }
  await make().send('s');
  assert.equal(make().pending('s'), null);
  assert.equal(calls.length, 4);
  for (const call of calls) assert.deepEqual(call, mutation);
});
test('even a first 4xx retains intent; corrupt storage and failed persistence never dispatch', async () => {
  const storage = new Memory();
  let calls = 0;
  const journal = new TerminalSubmissions(storage, 'host', exclusive, 'j', async () => {
    calls++;
    throw new Failure('Job.InteractionConflict', 'conflict', true);
  });
  await assert.rejects(journal.send('s', mutation));
  assert.ok(journal.pending('s'));
  storage.setItem(journal.key('s'), ' '.repeat(ProtocolLimits.RequestBytes + 1));
  await assert.rejects(journal.send('s'));
  assert.equal(calls, 1);
  storage.setItem(journal.key('s'), 'corrupt');
  await assert.rejects(journal.send('s'));
  assert.equal(calls, 1);
  const broken = new TerminalSubmissions(
    {
      getItem: () => null,
      setItem: () => {
        throw Error('full');
      },
      removeItem: () => {},
    },
    'host',
    exclusive,
    'j',
    async () => {
      calls++;
    },
  );
  await assert.rejects(broken.send('s', mutation));
  assert.equal(calls, 1);
  const other = new TerminalSubmissions(storage, 'another-actor', exclusive, 'j', async () => {});
  assert.equal(other.pending('s'), null);
});
