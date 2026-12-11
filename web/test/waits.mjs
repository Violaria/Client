import test from 'node:test';
import assert from 'node:assert/strict';
import { signalRequest, signalResponse } from '../src/features/jobs/useSignal.ts';
import { translator, stateText } from '../src/l10n.ts';
test('signals preserve null payload and validate identity before accepting a response', () => {
  const wait = { StepPath: 'batch/0/gate', Kind: 'Signal', State: 'Waiting', Signal: 'ready', DeadlineUnixMs: 1000 };
  const request = signalRequest(wait, 'delivery-1', 'null');
  assert.equal(request.Payload, null);
  const response = { ...wait, State: 'Ready', IdempotencyKey: 'delivery-1' };
  assert.deepEqual(signalResponse(response, request), response);
  assert.throws(() => signalResponse({ ...response, StepPath: 'batch/1/gate' }, request));
  assert.throws(() => signalResponse({ ...response, Signal: 'wrong' }, request));
  assert.throws(() => signalResponse({ ...response, IdempotencyKey: 'other' }, request));
  assert.throws(() => signalRequest(wait, '', '{}'));
  assert.throws(() => signalRequest(wait, 'one', 'invalid'));
});
test('waiting and signal labels are present in all three languages', () => {
  for (const language of ['zh-Hans', 'en', 'la']) {
    const t = translator(language);
    if (language !== 'en') assert.notEqual(stateText(t, 'Waiting'), 'Waiting');
    for (const key of ['workflowWaits', 'workflowSignal', 'workflowSignalPayload', 'workflowWaitHint'])
      assert.ok(t(key));
  }
});
