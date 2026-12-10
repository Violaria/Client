import test from 'node:test';
import assert from 'node:assert/strict';
import { admissionText, translator } from '../src/l10n.ts';

const summary = {
  id: 'job-b',
  sessionId: 's',
  runId: 'r',
  callId: 'c',
  kind: 'command',
  state: 'queued',
  createdAt: '2026-12-04T10:00:00Z',
  updatedAt: '2026-12-04T10:00:00Z',
  outputCursor: '0',
  outputTruncated: false,
  cancelRequested: false,
};
const since = '2026-12-04T10:05:30.120Z';

test('a summary without a waiting reason shows none', () => {
  assert.equal(admissionText(translator('en'), summary), null);
});

test('every waiting reason has its own text in all three languages', () => {
  const reasons = [
    { waitingFor: 'workspace', since, holder: 'job', holderJobId: 'job-a' },
    { waitingFor: 'workspace', since, holder: 'otherSession' },
    { waitingFor: 'workspace', since, holder: 'run' },
    { waitingFor: 'workspace', since, holder: 'external' },
    { waitingFor: 'workspace', since },
    { waitingFor: 'sessionQuota', since },
    { waitingFor: 'principalQuota', since },
    { waitingFor: 'hostCapacity', since },
  ];
  for (const language of ['zh-Hans', 'en', 'la']) {
    const t = translator(language);
    const texts = reasons.map((admission) => admissionText(t, { ...summary, admission }));
    assert.equal(new Set(texts).size, reasons.length, language);
    for (const text of texts) assert.ok(text.includes('2026-12-04 10:05 UTC'), text);
    // Only a Job of the same Session is named.
    assert.ok(texts[0].includes('job-a'));
    assert.ok(texts.slice(1).every((text) => !text.includes('job-a')));
  }
});
