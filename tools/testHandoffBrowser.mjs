// A click made while the page reads the phone in the background is carried out
// once that request has finished. It is neither dropped nor sent beside it.
import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium } from '@playwright/test';
import { build, preview } from 'vite';

const directory = await mkdtemp(join(tmpdir(), 'armillary-handoff-browser-'));
const PhoneId = 'a'.repeat(64);
const Version = 'b'.repeat(64);
const Screen = 'https://screen.example/view';
let browser, server;
try {
  await build({
    configFile: 'web/vite.config.ts',
    build: { outDir: directory, rollupOptions: { input: resolve('web/test/browser/handoff.html') } },
    logLevel: 'error',
  });
  server = await preview({
    configFile: 'web/vite.config.ts',
    build: { outDir: directory },
    preview: { host: '127.0.0.1', port: 0 },
    logLevel: 'error',
  });
  const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
  browser = await chromium.launch({
    ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
    headless: true,
    args: ['--no-proxy-server'],
  });
  const page = await (await browser.newContext()).newPage();
  const errors = [];
  const calls = [];
  let held;
  let active = 0;
  page.on('pageerror', (error) => errors.push(error.message));
  await page.route('**/*', async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.href === Screen)
      return route.fulfill({ contentType: 'text/html', body: '<p>Phone</p>' });
    if (!url.pathname.startsWith('/Api/')) return route.continue();
    const { Operation, ...body } = request.postDataJSON();
    calls.push(Operation);
    active++;
    assert.equal(active, 1, 'requests must not overlap');
    // The second request is the first background inspection.
    if (calls.length === 2) await new Promise((release) => (held = release));
    active--;
    if (Operation === 'Return') assert.equal(body.Version, Version);
    const State = Operation === 'Return' ? 'Returned' : calls.includes('Return') ? 'Ready' : 'Human';
    return route.fulfill({
      contentType: 'application/json',
      body: JSON.stringify({
        PhoneId,
        State,
        Version,
        ...(State === 'Human' ? { ScreenUrl: Screen } : {}),
      }),
    });
  });
  await page.goto(`${origin}/test/browser/handoff.html`);
  await page.locator('.phone-control').click();
  const back = page.locator('.device-dialog-foot button.quiet');
  await back.waitFor();
  while (!held) await new Promise((resume) => setTimeout(resume, 50));
  assert.deepEqual(calls, ['Inspect', 'Inspect']);
  assert.equal(await back.isDisabled(), false);
  await back.click();
  assert.equal(await back.isDisabled(), true, 'the click is acknowledged at once');
  await new Promise((resume) => setTimeout(resume, 300));
  assert.equal(calls.length, 2, 'the click waits for the background request');
  held();
  await page.waitForFunction(() => !document.querySelector('.mobile-connecting, iframe'));
  while (calls.length < 4) await new Promise((resume) => setTimeout(resume, 50));
  assert.deepEqual(calls, ['Inspect', 'Inspect', 'Return', 'Inspect']);
  assert.deepEqual(errors, []);
  console.log('A return clicked during a background inspection was sent once, after it.');
} finally {
  await browser?.close();
  if (server) await new Promise((done) => server.httpServer.close(done));
  await rm(directory, { recursive: true, force: true });
}
