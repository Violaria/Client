import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { Api } from '../src/api.ts';
test('artifact download checks owner, bounded size and digest without leaking token', async () => {
  const original = globalThis.fetch,
    bytes = '{"vectors":[[1,2]]}',
    hash = createHash('sha256').update(bytes).digest('hex');
  const ref = {
    id: 'result',
    owner: { kind: 'session', id: 's' },
    sha256: hash,
    size: String(Buffer.byteLength(bytes)),
    mediaType: 'application/json',
    metadata: {},
  };
  let mode = 'ok',
    calls = 0;
  globalThis.fetch = async (path, options) => {
    calls++;
    assert.equal(path, '/api/v2/artifacts/result?sessionId=s');
    assert.equal(options.credentials, 'same-origin');
    assert.equal(options.headers['Armillary-Protocol'], '2.0');
    assert(!options.headers.Authorization);
    return new Response(mode === 'corrupt' ? bytes.replace('1', '3') : mode === 'large' ? bytes + 'x' : bytes, {
      headers: { 'X-Artifact-Session': mode === 'owner' ? 'other' : 's', 'X-Content-SHA256': hash },
    });
  };
  try {
    const api = new Api();
    assert.equal(await (await api.artifact('s', ref)).text(), bytes);
    await assert.rejects(api.artifact('other', ref), { code: 'artifact.identity' });
    assert.equal(calls, 1);
    mode = 'owner';
    await assert.rejects(api.artifact('s', ref), { code: 'artifact.identity' });
    mode = 'large';
    await assert.rejects(api.artifact('s', ref), { code: 'artifact.limit' });
    mode = 'corrupt';
    await assert.rejects(api.artifact('s', ref), { code: 'artifact.hash' });
  } finally {
    globalThis.fetch = original;
  }
});
