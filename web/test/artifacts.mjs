import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { Api } from '../src/api.ts';
test('artifact download checks owner, bounded size and digest without leaking token', async () => {
  const original = globalThis.fetch,
    bytes = '{"vectors":[[1,2]]}',
    hash = createHash('sha256').update(bytes).digest('hex');
  const ref = {
    Id: 'result',
    Owner: { Kind: 'Session', Id: 's' },
    Sha256: hash,
    Size: String(Buffer.byteLength(bytes)),
    MediaType: 'application/json',
    Metadata: {},
  };
  let mode = 'ok',
    calls = 0;
  globalThis.fetch = async (path, options) => {
    calls++;
    assert.equal(path, '/Api/V3/Artifacts/result?SessionId=s');
    assert.equal(options.credentials, 'same-origin');
    assert.equal(options.headers['Armillary-Protocol'], '3.0');
    assert(!options.headers.Authorization);
    return new Response(mode === 'corrupt' ? bytes.replace('1', '3') : mode === 'large' ? bytes + 'x' : bytes, {
      headers: { 'X-Artifact-Session': mode === 'owner' ? 'other' : 's', 'X-Content-SHA256': hash },
    });
  };
  try {
    const api = new Api();
    assert.equal(await (await api.artifact('s', ref)).text(), bytes);
    await assert.rejects(api.artifact('other', ref), { code: 'Artifact.Identity' });
    assert.equal(calls, 1);
    mode = 'owner';
    await assert.rejects(api.artifact('s', ref), { code: 'Artifact.Identity' });
    mode = 'large';
    await assert.rejects(api.artifact('s', ref), { code: 'Artifact.Limit' });
    mode = 'corrupt';
    await assert.rejects(api.artifact('s', ref), { code: 'Artifact.Hash' });
  } finally {
    globalThis.fetch = original;
  }
});
