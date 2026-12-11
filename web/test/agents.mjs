import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { AgentState, AgentSubmissions, requestDigest, sha256 } from '../src/features/agents/state.ts';
import { Failure } from '../src/protocol.ts';
class Memory {
  values = new Map();
  getItem(k) {
    return this.values.get(k) ?? null;
  }
  setItem(k, v) {
    this.values.set(k, v);
  }
  removeItem(k) {
    this.values.delete(k);
  }
}
const exclusive = async (_, fn) => fn();
const body = {
  operation: 'start',
  request: {
    Agent: 'research',
    Input: '原文 ē 星',
    Origin: { Kind: 'Host' },
    ContextMode: 'Empty',
    Mode: 'Background',
    Budget: { MaxTurns: 8, MaxOutputTokens: 2048, MaxTokensPerTurn: 256, TimeoutSeconds: 30 },
  },
};
const accepted = (p) => ({ AgentId: 'a', ExecutionId: 'e', RequestDigest: requestDigest(p.request) });
test('offline receipt hashing matches SHA-256 for UTF-8, multi-block input and sorted requests', () => {
  for (const text of ['', 'abc', '原文 ē 星', 'x'.repeat(55), 'a'.repeat(64), 'a'.repeat(10000)])
    assert.equal(sha256(text), createHash('sha256').update(text).digest('hex'));
  const reversed = { request: Object.fromEntries(Object.entries(body.request).reverse()), operation: 'start' };
  assert.equal(requestDigest(body), requestDigest(reversed));
});
test('reload retries the original Agent mutation and keeps edited draft', async () => {
  const storage = new Memory();
  let state = new AgentState(storage, 'host', 'tab');
  state.saveDraft('s', { Input: 'edited' });
  const seen = [];
  let submissions = new AgentSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    throw new Failure('Connection.Lost', 'Accepted response lost');
  });
  await assert.rejects(submissions.send('s', body));
  state = new AgentState(storage, 'host', 'tab');
  submissions = new AgentSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    return accepted(p);
  });
  await assert.rejects(submissions.send('s', { ...body, request: { ...body.request, Input: 'different' } }), {
    code: 'Submission.Pending',
  });
  assert.equal((await submissions.send('s')).AgentId, 'a');
  assert.deepEqual(seen[0].request, seen[1].request);
  assert.equal(seen[0].key, seen[1].key);
  assert.equal(state.pending('s'), null);
  assert.equal(state.draft('s').Input, 'edited');
  assert.equal(new AgentState(storage, 'other', 'tab').pending('s'), null);
  assert.equal(new AgentState(storage, 'host', 'other').draft('s'), null);
});
test('changed acceptance or rejected retry cannot clear an earlier uncertain operation', async () => {
  const state = new AgentState(new Memory(), 'host', 'tab');
  let submissions = new AgentSubmissions(state, exclusive, async (s, p) => ({
    ...accepted(p),
    RequestDigest: '0'.repeat(64),
  }));
  await assert.rejects(submissions.send('s', body), { code: 'Protocol.Identity' });
  submissions = new AgentSubmissions(state, exclusive, async () => {
    throw new Failure('Auth.Required', 'No token', true);
  });
  await assert.rejects(submissions.send('s'));
  assert.equal(state.pending('s').attempts, 2);
});
test('storage failure prevents dispatch and wrong continuation target keeps intent', async () => {
  const memory = new Memory(),
    state = new AgentState(memory, 'host', 'tab');
  let calls = 0;
  memory.setItem = () => {
    throw Error('quota');
  };
  let submissions = new AgentSubmissions(state, exclusive, async () => {
    calls++;
  });
  await assert.rejects(submissions.send('s', body), { code: 'Submission.Storage' });
  assert.equal(calls, 0);
  const good = new AgentState(new Memory(), 'host', 'tab');
  const { Agent: agent, ContextMode: contextMode, ...request } = body.request;
  submissions = new AgentSubmissions(good, exclusive, async (s, p) => accepted(p));
  await assert.rejects(submissions.send('s', { operation: 'continue', agent: 'wrong', request }), {
    code: 'Protocol.Identity',
  });
  assert.ok(good.pending('s'));
});
