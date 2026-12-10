import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { translator, formatDate } from '../src/l10n.ts';
import { Projection, SseDecoder, Drafts, validate } from '../src/protocol.ts';
const locales = JSON.parse(readFileSync(new URL('../../fixtures/locales.json', import.meta.url)));
test('shared Rust and JavaScript Fluent and numeric format vectors', () => {
  for (const v of locales.messages) assert.equal(translator(v.language)(v.key, v.args), v.text);
  for (const v of locales.dates) assert.equal(formatDate(v.input), v.text);
});
test('missing translations and parameters cannot pass through fallback', () => {
  assert.throws(() => translator('la')('does-not-exist'));
  assert.throws(() => translator('zh-Hans')('runEnded', {}));
});
const fixtures = JSON.parse(readFileSync(new URL('../../fixtures/events.json', import.meta.url)));
for (const fixture of fixtures)
  test(fixture.name, () => {
    const projection = new Projection('s', fixture.cursor);
    const event = {
      protocolVersion: '2.0',
      sessionId: 's',
      sequence: fixture.sequence,
      eventId: `s:${fixture.sequence}`,
      type: fixture.type,
      payload: { runId: 'r', state: fixture.type === 'session.state' ? 'active' : 'running' },
      future: true,
    };
    if (fixture.result === 'error') assert.throws(() => projection.accept(event));
    else assert.equal(projection.accept(event), fixture.result === 'accepted');
  });
test('byte-split UTF-8 and SSE resume never mutate another session draft', () => {
  const drafts = new Drafts();
  drafts.set('a', '未发送');
  drafts.set('b', 'Latine');
  const value = {
    protocolVersion: '2.0',
    sessionId: 'a',
    sequence: '1',
    eventId: 'a:1',
    type: 'model.text',
    payload: { text: '你好 ☾' },
  };
  const bytes = new TextEncoder().encode(`id: a:1\nevent: armillary\ndata: ${JSON.stringify(value)}\n\n`);
  const decoder = new SseDecoder();
  let events = [];
  for (const byte of bytes) events.push(...decoder.push(new Uint8Array([byte])));
  assert.deepEqual(events, [value]);
  const truncated = new SseDecoder();
  assert.deepEqual(truncated.push(bytes.slice(0, -2)), []);
  const projection = new Projection('a', '0');
  assert(projection.accept(events[0]));
  assert(!projection.accept(events[0]));
  assert.equal(drafts.get('a'), '未发送');
  assert.equal(drafts.get('b'), 'Latine');
  assert.throws(() => new Projection('b', '0').accept(value));
  assert.throws(() => new SseDecoder().push(new Uint8Array([255, 10])));
});
test('shared Protocol schema has identical positive and negative behavior', () => {
  const vectors = JSON.parse(
    readFileSync(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url)),
  );
  for (const fixture of vectors) {
    if (fixture.valid) assert.doesNotThrow(() => validate(fixture.type, fixture.value));
    else assert.throws(() => validate(fixture.type, fixture.value));
  }
});
