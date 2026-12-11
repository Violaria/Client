import test from 'node:test';
import assert from 'node:assert/strict';
import { admissionText, translator } from '../src/l10n.ts';

const summary = {
  Id: 'job-b',
  SessionId: 's',
  RunId: 'r',
  CallId: 'c',
  Kind: 'Command',
  State: 'Queued',
  CreatedAt: '2026-12-04T10:00:00Z',
  UpdatedAt: '2026-12-04T10:00:00Z',
  OutputCursor: '0',
  OutputTruncated: false,
  CancelRequested: false,
};
const since = '2026-12-04T10:05:30.120Z';

test('a summary without a waiting reason shows none', () => {
  assert.equal(admissionText(translator('en'), summary), null);
});

test('every waiting reason has its own text in all three languages', () => {
  const reasons = [
    { WaitingFor: 'Workspace', Since: since, Holder: 'Job', HolderJobId: 'job-a' },
    { WaitingFor: 'Workspace', Since: since, Holder: 'OtherSession' },
    { WaitingFor: 'Workspace', Since: since, Holder: 'Run' },
    { WaitingFor: 'Workspace', Since: since, Holder: 'External' },
    { WaitingFor: 'Workspace', Since: since },
    { WaitingFor: 'SessionQuota', Since: since },
    { WaitingFor: 'PrincipalQuota', Since: since },
    { WaitingFor: 'HostCapacity', Since: since },
  ];
  for (const language of ['zh-Hans', 'en', 'la']) {
    const t = translator(language);
    const texts = reasons.map((admission) => admissionText(t, { ...summary, Admission: admission }));
    assert.equal(new Set(texts).size, reasons.length, language);
    for (const text of texts) assert.ok(text.includes('2026-12-04 10:05 UTC'), text);
    // Only a Job of the same Session is named.
    assert.ok(texts[0].includes('job-a'));
    assert.ok(texts.slice(1).every((text) => !text.includes('job-a')));
  }
});
