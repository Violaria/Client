import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { HOME, after, remaining, restored, shown } from '../src/features/workbench/tabs.ts';
import { decide, Notices } from '../src/features/workbench/notification.ts';

const json = (path) => JSON.parse(readFileSync(new URL(path, import.meta.url), 'utf8'));
test('a Session takes the tab left, or a tab of its own once several stand side by side', () => {
  assert.deepEqual(shown([HOME], HOME, 'a'), ['a']);
  assert.deepEqual(shown(['a'], 'a', 'b'), ['b']);
  assert.deepEqual(shown(['a'], 'a', HOME), [HOME]);
  assert.deepEqual(shown(['a', 'b'], 'a', 'c'), ['c', 'b']);
  assert.deepEqual(shown(['a', 'b'], 'a', 'b'), ['a', 'b']);
  assert.deepEqual(shown(['a', 'b'], 'a', HOME), ['a', 'b', HOME]);
  assert.deepEqual(shown(['a', HOME], HOME, 'a'), ['a']);
  assert.deepEqual(shown(['a'], 'gone', 'b'), ['a', 'b']);
});

test('a closed tab gives way to its neighbour', () => {
  assert.equal(after(['a', 'b', 'c'], 'b'), 'c');
  assert.equal(after(['a', 'b'], 'b'), 'a');
  assert.equal(after(['a'], 'a'), HOME);
});

test('a Session just made keeps its tab before the list names it', () => {
  assert.deepEqual(remaining(['new', 'gone', HOME], new Set(['a']), 'new'), ['new', HOME]);
});

test('several tabs come back, one alone does not', () => {
  assert.deepEqual(restored(['a'], HOME), [HOME]);
  assert.deepEqual(restored(['a', 'b'], HOME), ['a', 'b', HOME]);
  assert.deepEqual(restored(['a', 'b', 'b'], 'b'), ['a', 'b']);
  for (const saved of [null, {}, 'a', [1, 2]]) assert.deepEqual(restored(saved, 'a'), ['a']);
});

test('the Protocol notification cases hold for the page', () => {
  const notifications = json('../../vendor/armillaryProtocolTypescript/attentionNotifications.json').Cases;
  assert.ok(notifications.length > 0);
  for (const entry of notifications) {
    const decision = decide(entry.Event, entry.Viewing ?? null);
    assert.deepEqual({ Notify: decision.notify, MarkSeen: decision.markSeen }, entry.Expected, entry.Name);
  }
});

test('notices show one at a time and give way when their item goes', () => {
  const item = (id, kind) => ({
    Id: id,
    Sequence: '1',
    Kind: kind,
    Subject: { Kind: 'Run', SessionId: 's', RunId: 'r' },
    Reason: 'Run.Completed',
    CreatedAt: '2026-11-13T00:00:00Z',
  });
  const notices = new Notices();
  notices.push(item('a', 'Approval'), 0);
  notices.push(item('b', 'Completed'), 0);
  assert.equal(notices.visible().Id, 'a');
  notices.tick(7999);
  assert.equal(notices.visible().Id, 'a');
  notices.tick(8000);
  assert.equal(notices.visible().Id, 'b');
  notices.retire('b', 9000);
  assert.equal(notices.visible(), null);
  for (let index = 0; index < 12; index++) notices.push(item(`q${index}`, 'Completed'), 10000);
  assert.equal(notices.waiting(), 8);
});
