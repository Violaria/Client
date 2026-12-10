import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium, expect } from '@playwright/test';
import { build, preview } from 'vite';
import { translator } from '../web/src/l10n.ts';
import { route } from '../web/src/routes.ts';
import { pick } from './sessionBrowser.mjs';

const fixtures = JSON.parse(await readFile('vendor/armillaryProtocolRust/fixtures.json', 'utf8'));
const valid = (type) => fixtures.find((fixture) => fixture.type === type && fixture.valid).value;
const definition = valid('WorkflowCandidate').definition;
const data = { definition, sessionView: valid('SessionView'), config: valid('SessionSnapshot') };
const outDir = await mkdtemp(join(tmpdir(), 'armillary-trial-'));
let server, browser;
try {
  const configFile = 'web/vite.config.ts';
  await build({
    configFile,
    build: { outDir, rollupOptions: { input: resolve('web/test/browser/workflow-trial.html') } },
    logLevel: 'error',
  });
  server = await preview({ configFile, build: { outDir }, preview: { host: '127.0.0.1', port: 0 }, logLevel: 'error' });
  const origin = 'http://127.0.0.1:' + server.httpServer.address().port;
  browser = await chromium.launch(
    process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {},
  );
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    const page = await browser.newPage({ viewport: { width: language === 'la' ? 390 : 1024, height: 820 } });
    const previews = [],
      runs = [],
      errors = [];
    let mismatch = false,
      reject = false,
      gate;
    page.on('pageerror', (e) => errors.push(e.message));
    await page.route('**/*', async (req) => {
      const url = new URL(req.request().url());
      assert.equal(url.origin, origin);
      if (url.pathname === '/fixture/workflow') return req.fulfill({ json: data });
      if (!url.pathname.startsWith('/api/')) return req.continue();
      const body = req.request().postDataJSON();
      for (const sessionId of ['s', 'other']) {
        if (url.pathname === route('previewWorkflowSubmission', { sessionId }).path) {
          previews.push(body);
          const digest = previews.length.toString(16).padStart(64, '0');
          if (gate) await gate;
          return req.fulfill({
            json: {
              workspaceId: mismatch ? 'wrong' : sessionId + '-ws',
              confirmationDigest: digest,
              plan: {
                kind: 'job',
                digest,
                job: {
                  kind: 'escapement',
                  executorDigest: 'fixture',
                  sideEffect: 'reconcile',
                  input: { workflow: body.workflow, input: body.input },
                  prepared: { definition },
                  timeoutSeconds: 30,
                  outputLimitBytes: 1024,
                },
              },
            },
          });
        }
        if (url.pathname === route('createRun', { sessionId }).path) {
          runs.push(body);
          return reject
            ? req.fulfill({
                status: 409,
                json: {
                  error: {
                    code: 'workflow.confirmationChanged',
                    class: 'conflict',
                    message: 'changed',
                    params: {},
                    requestId: 'fixture',
                    retryable: false,
                  },
                },
              })
            : req.fulfill({ json: { id: 'accepted' } });
        }
      }
      throw Error('Unexpected operation ' + url.pathname);
    });
    const url = origin + '/test/browser/workflow-trial.html?language=' + language;
    const button = (key) => page.getByRole('button', { name: t(key), exact: true });
    const prepare = button('workflowPreviewTrial'),
      confirm = button('workflowConfirmTrial');
    await page.goto(url);
    let release;
    gate = new Promise((resolve) => {
      release = resolve;
    });
    await prepare.click();
    await expect.poll(() => previews.length).toBe(1);
    await page.locator('.code-toggle').click();
    await page.locator('.code-editor textarea').fill('{"title":"edited","approved":true}');
    release();
    gate = undefined;
    await expect(prepare).toBeEnabled();
    await expect(confirm).toHaveCount(0);
    await prepare.click();
    await expect(page.getByRole('region', { name: t('jobPreview') })).toContainText('s-ws');
    await expect(page.locator('.trial-review dd pre')).toContainText('edited');
    await page.locator('.trial-review summary').click();
    await expect(page.locator('.trial-review .job-preview')).toContainText(definition.id);
    await page.getByRole('button', { name: 'Edit draft revision' }).click();
    await expect(confirm).toHaveCount(0);
    await prepare.click();
    await expect(confirm).toBeEnabled();
    await pick(page, page.getByRole('combobox'), 'other');
    await expect(confirm).toHaveCount(0);
    assert.equal(runs.length, 0);
    mismatch = true;
    await prepare.click();
    await expect(page.locator('output')).toHaveText('protocol.identity');
    await expect(confirm).toHaveCount(0);
    mismatch = false;
    await prepare.click();
    const reviewed = previews.at(-1);
    const confirmedDigest = previews.length.toString(16).padStart(64, '0');
    await confirm.dblclick();
    await expect.poll(() => runs.length).toBe(1);
    assert.deepEqual(runs[0].workflow, { ...reviewed, confirmationDigest: confirmedDigest });
    reject = true;
    await prepare.click();
    await confirm.click();
    await expect(page.locator('output')).toHaveText('workflow.confirmationChanged');
    await expect(confirm).toHaveCount(0);
    reject = false;
    const previewCount = previews.length;
    await page.goto(url + '&legacy=1');
    await button('workflowTrial').click();
    await expect.poll(() => runs.length).toBe(3);
    assert.equal(previews.length, previewCount);
    assert.equal(runs[2].workflow.confirmationDigest, undefined);
    assert.deepEqual(errors, []);
    await page.close();
    console.log(language + ' workflow trial review passed');
  }
} finally {
  await browser?.close();
  await server?.close();
  await rm(outDir, { recursive: true, force: true });
}
