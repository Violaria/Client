// Exercise the shipped MCP executable with a real, operator-supplied Chromium runtime.
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import assert from 'node:assert/strict';

const binary = resolve(process.argv[2]);
const config = JSON.parse(readFileSync(process.argv[3]));
const cwd = mkdtempSync(join(tmpdir(), 'browser-'));
config.State = join(cwd, 'state');
mkdirSync(config.State, { mode: 0o700 });
delete config.StartUrl;
config.Html = `<!doctype html><input aria-label="Entry"><input type="password"><button onclick="document.querySelector('output').innerText=document.querySelector('input').value">Save</button><button disabled>Closed</button><button onclick="setTimeout(()=>this.textContent='Changed',500)">Change</button><output></output><div style="height:2400px"></div>`;
writeFileSync(join(cwd, 'browser.json'), JSON.stringify(config));
const children = [];
const local = (command, params) =>
  execFileSync(binary, [command], {
    cwd,
    timeout: 15000,
    input: JSON.stringify(params ?? {}) + '\n',
    encoding: 'utf8',
  });
const human = (name, args = {}) => parse(JSON.parse(local('human', { name, arguments: args })));
const parse = (r) => JSON.parse(r.content[0].text);
async function session() {
  const child = spawn(binary, ['serve'], { cwd, stdio: ['pipe', 'pipe', 'inherit'] });
  children.push(child);
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let id = 0;
  async function rpc(method, params) {
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }) + '\n');
    const response = JSON.parse((await lines.next()).value);
    assert.equal(response.id, id);
    return response.result;
  }
  await rpc('initialize', { protocolVersion: '2025-11-25' });
  assert.deepEqual((await rpc('tools/list', {})).tools, JSON.parse(local('describe')));
  return async (name, args = {}) => parse(await rpc('tools/call', { name, arguments: args }));
}
const target = (view, i) => ({ ObservationId: view.ObservationId, Reference: view.Elements[i].Reference });
try {
  const a = await session(),
    b = await session();
  assert.ok((await a('BrowserOpen')).Applied);
  assert.equal((await b('BrowserOpen')).Error, 'Browser.Busy');
  let view = await a('BrowserObserve');
  assert.deepEqual(
    view.Elements.map((x) => x.Role),
    ['Field', 'Button', 'Button'],
  );
  const previous = { ...target(view, 0), Text: 'Hello' };
  assert.ok((await a('BrowserFill', previous)).Applied);
  assert.equal((await a('BrowserFill', previous)).Error, 'Browser.Stale');
  view = await a('BrowserObserve');
  assert.ok((await a('BrowserClick', target(view, 1))).Applied);
  assert.match((await a('BrowserObserve')).Text, /Hello/);
  view = await a('BrowserObserve');
  await a('BrowserClick', target(view, 2));
  view = await a('BrowserObserve');
  await new Promise((r) => setTimeout(r, 600));
  assert.equal((await a('BrowserClick', target(view, 1))).Error, 'Browser.Stale');
  view = await a('BrowserObserve');
  local('pause');
  assert.equal((await a('BrowserObserve')).Error, 'Browser.Protected');
  local('takeover');
  assert.equal((await a('BrowserClick', target(view, 1))).Error, 'Browser.Protected');
  const read = human('BrowserObserve');
  assert.ok(human('BrowserFill', { ...target(read, 0), Text: 'Human edit' }).Applied);
  assert.ok(human('BrowserClick', target(human('BrowserObserve'), 1)).Applied);
  local('return');
  assert.equal((await a('BrowserClick', target(view, 1))).Error, 'Browser.Stale');
  view = await a('BrowserObserve');
  assert.match(view.Text, /Human edit/);
  assert.ok((await a('BrowserScroll', { ObservationId: view.ObservationId, Direction: 'Down' })).Applied);
  assert.equal((await a('BrowserObserve')).Elements.length, 0);
  assert.equal((await a('BrowserOpen', { url: 'https://invalid.invalid' })).Error, 'Browser.Denied');
  console.log('PASS browser state, isolation, stale DOM, approval references, takeover, return and scroll');
} finally {
  for (const child of children) child.stdin.end();
  await Promise.all(children.map((c) => (c.exitCode !== null ? null : new Promise((r) => c.once('exit', r)))));
  rmSync(cwd, { recursive: true, force: true });
}
