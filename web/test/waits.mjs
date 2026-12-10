import test from 'node:test';
import assert from 'node:assert/strict';
import { signalRequest, signalResponse } from '../src/features/jobs/useSignal.ts';
import { translator, stateText } from '../src/l10n.ts';
test('signals preserve null payload and validate identity before accepting a response', () => {
  const wait = { stepPath: 'batch/0/gate', kind: 'signal', state: 'waiting', signal: 'ready', deadlineUnixMs: 1000 };
  const request = signalRequest(wait, 'delivery-1', 'null');
  assert.equal(request.payload, null);
  const response = { ...wait, state: 'ready', idempotencyKey: 'delivery-1' };
  assert.deepEqual(signalResponse(response, request), response);
  assert.throws(() => signalResponse({ ...response, stepPath: 'batch/1/gate' }, request));
  assert.throws(() => signalResponse({ ...response, signal: 'wrong' }, request));
  assert.throws(() => signalResponse({ ...response, idempotencyKey: 'other' }, request));
  assert.throws(() => signalRequest(wait, '', '{}'));
  assert.throws(() => signalRequest(wait, 'one', 'invalid'));
});
test('waiting and signal labels are present in all three languages', () => {
  for (const language of ['zh-Hans', 'en', 'la']) {
    const t = translator(language);
    assert.notEqual(stateText(t, 'waiting'), 'waiting');
    for (const key of ['workflowWaits', 'workflowSignal', 'workflowSignalPayload', 'workflowWaitHint'])
      assert.ok(t(key));
  }
});
