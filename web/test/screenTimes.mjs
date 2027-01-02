import test from 'node:test';
import assert from 'node:assert/strict';
import { allowance, allowanceLeft, allowanceOf, minutes } from '../src/features/devices/screenTimes.ts';
import { screenUse } from '../src/features/conversation/screenTiming.ts';

const t = (key, values) => `${key} ${JSON.stringify(values)}`;

test('spent time reads as minutes', () => {
  assert.equal(minutes(0), '0');
  assert.equal(minutes(90_000), '1.5');
  assert.equal(minutes(59 * 60_000 + 30_000), '59');
});

test('an empty allowance field sets no allowance', () => {
  assert.deepEqual(allowance('WeekMinutes', ''), {});
  assert.deepEqual(allowance('WeekMinutes', '0'), {});
  assert.deepEqual(allowance('SessionMinutes', '45'), { SessionMinutes: 45 });
});

test('an allowance is mentioned from its half on', () => {
  const use = (UsedMs) => ({ Scope: 'Week', UsedMs, LimitMs: 600_000 });
  assert.equal(allowanceLeft(undefined, t), undefined);
  assert.equal(allowanceLeft(use(299_999), t), undefined);
  assert.equal(allowanceLeft(use(300_000), t), 'screenTimeLeft {"Scope":"Week","Minutes":"5"}');
  assert.equal(allowanceLeft(use(700_000), t), 'screenTimeUsedUp {"Scope":"Week"}');
});

test('a screen step shows its words and the allowance left', () => {
  const Allowance = { Scope: 'Session', UsedMs: 300_000, LimitMs: 600_000 };
  assert.equal(allowanceOf({ Allowance: { ...Allowance, UsedMs: 'x' } }, t), undefined);
  const call = { Name: 'ScreenOperate', Arguments: { Action: { Kind: 'Say', Text: 'Ready' } } };
  const { label } = screenUse(call, { Content: { Allowance }, IsError: false }, t);
  assert.ok(label.includes('Ready') && label.includes('screenTimeLeft'));
});
