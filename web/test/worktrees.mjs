import test from 'node:test';
import assert from 'node:assert/strict';
import { translator, worktreeStateText } from '../src/l10n.ts';
import { listed } from '../src/features/worktrees/client.ts';
import { Failure } from '../src/protocol.ts';

test('every worktree state has its own label in all three languages', () => {
  const states = ['Creating', 'Ready', 'Removing', 'Removed', 'Failed'];
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    const labels = states.map((state) => worktreeStateText(t, state));
    assert.equal(new Set(labels).size, states.length, language);
    for (const label of labels)
      assert.ok(label && (language === 'en' || !states.includes(label)), `${language}: ${label}`);
  }
});

test('the confirmation names the worktree and what removal discards', () => {
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    const text = t('worktreeRemoveConfirm', { Name: 'feature', Files: '3', Commits: '2' });
    for (const part of ['feature', '3', '2']) assert.ok(text.includes(part), `${language}: ${text}`);
    assert.ok(t('worktreeRemoveUnknownConfirm', { Name: 'feature' }).includes('feature'));
  }
});

test('a Host that manages no worktrees has no listing and another failure of the listing stays a failure', async () => {
  const api = {
    request: async (target) => {
      assert.equal(target.path, '/Api/V3/Workspaces/project/Worktrees');
      throw new Failure('Worktree.Unavailable', 'This Host does not manage worktrees', true, 'Unsupported');
    },
  };
  assert.equal(await listed(api, 'project'), null);
  api.request = async () => {
    throw new Failure('Auth.ScopeMissing', 'Scope missing', true);
  };
  await assert.rejects(listed(api, 'project'), { code: 'Auth.ScopeMissing' });
  api.request = async () => ({ Items: [] });
  assert.deepEqual(await listed(api, 'project'), []);
  api.request = async () => ({ Items: 'none' });
  await assert.rejects(listed(api, 'project'), { code: 'Protocol.Invalid' });
});
