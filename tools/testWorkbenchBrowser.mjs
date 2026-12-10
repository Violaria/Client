import { chooseSession, pick } from './sessionBrowser.mjs';
// Drives the page workbench against the Host tools/testWorkbenchBrowser.py starts.
import { chromium } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import assert from 'node:assert/strict';
import { route as apiRoute } from '../web/src/routes.ts';

const url = process.env.WORKBENCH_URL;
const key = readFileSync(process.env.WORKBENCH_KEY, 'utf8').trim();
const [first, second] = JSON.parse(process.env.WORKBENCH_SESSIONS);
const control = process.env.WORKBENCH_CONTROL;
const evidence = process.env.WORKBENCH_EVIDENCE;
const headers = { Authorization: `Bearer ${key}`, 'Armillary-Protocol': '2.0', 'Content-Type': 'application/json' };
async function api(target, body, extra = {}) {
  const response = await fetch(url + target.path, {
    method: target.method.toUpperCase(),
    headers: { ...headers, ...extra },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const value = await response.json();
  assert(response.ok, JSON.stringify(value));
  return value;
}
async function until(check, what, timeout = 20000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw Error(`Timed out: ${what}`);
}
const pendingApproval = async (session) =>
  (await api(apiRoute('sessionSnapshot', { sessionId: session }))).approvals.find((a) => a.status === 'pending');

const browser = await chromium.launch({
  headless: true,
  args: ['--no-proxy-server'],
  ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
});
try {
  const context = await browser.newContext({ viewport: { width: 1500, height: 950 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(url);
  await page.locator('.login-switch').click();
  await page.getByLabel('Key', { exact: true }).fill(key);
  await page.locator('.login form .primary').click();
  const panes = page.locator('.workbench .pane');
  const focused = page.locator('.workbench .pane.focused');
  const tabs = page.locator('.workbench-bar .tabs button').filter({ hasText: 'Tab' });

  const rail = page.locator('nav.rail');
  const destinations = rail.getByRole('button');
  await destinations.first().waitFor();
  const order = await destinations.allTextContents();
  const last = destinations.last();
  await last.focus();
  await page.keyboard.press('Enter');
  assert.equal(await last.getAttribute('aria-current'), 'page');
  assert.deepEqual(await destinations.allTextContents(), order);
  await rail.getByRole('button', { name: 'Sessions', exact: true }).click();

  const home = page.locator('.session-home .polar-chart');
  await home.waitFor();
  const hosts = rail.getByRole('button', { name: 'Hosts', exact: true });
  await hosts.click();
  await page.reload();
  await page.locator('.hosts:visible').waitFor();
  const hostCard = page.getByRole('region', { name: 'Workbench Host', exact: true });
  await hostCard.getByText('No activity', { exact: true }).waitFor();
  await hostCard.locator('summary').click();
  await hostCard.getByRole('link', { name: new URL(url).origin, exact: true }).waitFor();
  assert.equal(await hosts.getAttribute('aria-current'), 'page');
  await page.goBack();
  await home.waitFor();

  // Two panes side by side, each showing its own Session.
  await chooseSession(page,first);
  await focused.locator('#message').waitFor();
  // Moving to a Session task and back must preserve the mounted conversation and its draft.
  const switcher = page.locator('.index-toggle');
  assert(await page.locator('.sidebar').isVisible());
  await focused.locator('#message').fill('unsubmitted navigation draft');
  await chooseSession(page,second);
  await focused.locator('#message').fill('draft in second session');
  await chooseSession(page,first);
  assert.equal(await focused.locator('#message').inputValue(),'unsubmitted navigation draft');
  assert(!await page.locator('.workbench-bar').isVisible());
  assert(!await focused.locator('.pane-head').isVisible());
  for (const width of [390, 1280]) {
    await page.setViewportSize({ width, height: 860 });
    for (const [area, content] of [['history','.history-search'], ['configuration','.configuration-snapshot'], ['work','.jobs-content']]) {
      const entry = focused.locator('.open-inspector');
      await entry.focus();
      await page.keyboard.press('Enter');
      const dialog = page.locator('.session-inspector[open]');
      await dialog.locator(`[data-inspect="${area}"]`).click();
      await dialog.locator(content).waitFor();
      assert.equal(await dialog.evaluate(node => node.matches(':modal')), width===390);
      if(width===1280){await focused.locator('#message').fill('unsubmitted navigation draft');await dialog.locator('.inspector-head button').focus();}
      if (area === 'history') await dialog.locator('input').first().fill('saved query');
      if (evidence && area === 'configuration') await page.screenshot({ path: `${evidence}/session-configuration-${width}.png` });
      await page.keyboard.press('Escape');
      await until(() => entry.evaluate(node => node === document.activeElement), 'inspection focus restored');
      assert.equal(await focused.locator('#message').inputValue(), 'unsubmitted navigation draft');
    }
    await focused.locator('.open-inspector').click();
    await focused.locator('[data-inspect="history"]').click();
    assert.equal(await page.locator('.session-inspector[open] .session-history input').first().inputValue(), 'saved query');
    await page.locator('.session-inspector[open] .inspector-head button').click();
    if(width===390){
    await switcher.click();
    await page.locator('.sidebar .session.chosen').waitFor();
    assert(await page.locator('.session.chosen').evaluate(node => node === document.activeElement));
    await page.keyboard.press('Escape');
    assert(!await page.locator('.sidebar').isVisible());
    assert(await switcher.evaluate(node => node === document.activeElement));
    }else assert(await page.locator('.session.chosen').isVisible());
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
  }
  await page.setViewportSize({ width: 1500, height: 950 });
  await focused.locator('#message').fill('');
  await page.locator('button.arrange').click();
  await focused.getByRole('button', { name: 'Split side by side' }).click();
  await until(async () => (await panes.count()) === 2, 'a second pane');
  await chooseSession(page,second);
  await until(async () => (await focused.locator('.pane-head').textContent()).includes(second.slice(0, 8)), 'B shown');
  await focused.locator('#message').fill('slow');
  await focused.locator('form.composer button.primary').click();
  await until(async () => (await (await fetch(`${control}/slow`)).text()) === 'waiting', 'the slow reply');
  // Focus moves to the left pane; the right one follows its own Session.
  await panes.nth(0).locator('.pane-head strong').click();
  await until(async () => (await focused.locator('.pane-head').textContent()).includes(first.slice(0, 8)), 'A focused');
  const other = page.locator('.workbench .pane:not(.focused)');
  await other.locator('.messages').waitFor();
  await fetch(`${control}/release`);
  await until(async () => (await other.textContent()).includes('finished'), 'B finishes in its pane');
  // The person views another Session, so the outcome notifies, and the Session list marks it.
  await until(async () => (await page.locator('.notice').count()) > 0, 'the notice');
  assert((await page.locator('.notice').textContent()).includes('Completed'));
  await page.locator('.session').filter({ hasText: second.slice(0, 8) }).getByRole('img', { name: 'Completed' }).waitFor();
  if (evidence) await page.screenshot({ path: `${evidence}/workbench-two-panes.png`, fullPage: true });

  // An approval in the sidebar jumps back to the pane showing its Session.
  await focused.locator('#message').fill('go');
  await focused.locator('form.composer button.primary').click();
  const approvalItem = page.locator('.attention-sidebar .activity-row').filter({ hasText: 'Approval' });
  await approvalItem.waitFor();
  await page.locator('.workbench-bar .tabs button', { hasText: '+' }).click();
  await until(async () => (await tabs.count()) === 2 && (await panes.count()) === 1, 'a second tab');
  await page.locator('.pane-body .activity-row').filter({ hasText: 'Approval' }).click();
  await until(async () => (await page.locator('.workbench-bar .tabs .chosen').textContent()).includes('Tab 1'), 'jump');
  assert((await focused.locator('.pane-head').textContent()).includes(first.slice(0, 8)));
  await focused.locator('.approval button').first().click();
  await until(async () => (await pendingApproval(first)) === undefined, 'the approval decided');
  await until(async () => (await api(apiRoute('sessionSnapshot',{sessionId:first}))).runs.at(-1)?.state === 'completed', 'approved run completed');

  // A settled tab comes back when its Session needs the person.
  await page.locator('.tab-actions summary').click();
  await page.getByRole('button', { name: 'Settle tab' }).click();
  await until(async () => (await tabs.count()) === 1, 'tab 1 settled');
  await api(apiRoute('createRun', { sessionId: first }), { input: 'go' }, { 'Idempotency-Key': randomUUID() });
  await until(async () => (await tabs.count()) === 2, 'tab 1 back for the approval');
  const pending = await pendingApproval(first);
  await api(apiRoute('decideApproval', { approvalId: pending.id }), {
    decision: 'approve',
    previewDigest: pending.preview?.digest,
  });

  // Reload lands on the chart. Choosing a Session reopens the saved layout.
  const saved = await page.evaluate(() =>
    Object.keys(localStorage)
      .filter((name) => name.startsWith('armillary.workbench/'))
      .map((name) => localStorage.getItem(name)),
  );
  assert.equal(saved.length, 1);
  await page.reload();
  await home.waitFor();
  assert.equal(await page.locator('.session.chosen').count(), 0);
  assert.equal(await panes.count(), 0);
  assert.equal(await page.evaluate(() => Object.entries(localStorage).find(([k]) => k.startsWith('armillary.workbench/'))?.[1]), saved[0]);
  await chooseSession(page,first);
  await until(async () => (await tabs.count()) === 2, 'tabs restored');
  await tabs.filter({ hasText: 'Tab 1' }).click();
  await until(async () => (await panes.count()) === 2, 'panes restored');
  const titles = await panes.locator('.pane-head strong').allTextContents();
  assert(titles.some((title) => title.includes(first.slice(0, 8))) && titles.some((title) => title.includes(second.slice(0, 8))));

  // The three languages name the workbench.
  for (const [language, text] of [
    ['zh-Hans', '会话'],
    ['la', 'Sessiones'],
    ['en', 'Sessions'],
  ]) {
    await pick(page,page.locator('header .language .select-trigger'),language);
    await until(async () => (await page.locator('.sidebar h2').textContent()).startsWith(text), language);
  }

  // An explicit link opens its own Session even when another pane was last focused.
  const link = new URL(url);
  link.searchParams.set('session', second);
  await page.goto(link.href);
  await page.locator('.session.chosen').filter({hasText:second.slice(0,8)}).waitFor();
  await focused.locator('#message').waitFor();
  await rail.getByRole('button', {name:'Sessions', exact:true}).click();
  await home.waitFor();
  assert.equal(new URL(page.url()).searchParams.get('session'), null);
  await page.setViewportSize({width:390,height:844});
  await home.waitFor();
  assert(!await page.locator('.sidebar').isVisible());
  await page.locator('.index-toggle').click();
  await rail.getByRole('button', {name:'Sessions', exact:true}).click();
  await home.waitFor();
  await chooseSession(page,first);
  await focused.locator('#message').waitFor();
  await hosts.click();
  await rail.getByRole('button', {name:'Sessions', exact:true}).click();
  await home.waitFor();
  assert.equal(await page.locator('.session.chosen').count(), 0);
  await page.setViewportSize({width:1280,height:900});

  // An unusable stored layout is reported and an empty workbench opens.
  await page.evaluate(() => {
    for (const name of Object.keys(localStorage))
      if (name.startsWith('armillary.workbench/')) localStorage.setItem(name, '{"version":1,"spaces":[');
  });
  await page.reload();
  await page.locator('[role="alert"]').filter({ hasText: 'unreadable' }).waitFor();
  await home.waitFor();
  await chooseSession(page, first);
  assert.equal(await tabs.count(), 1);
  assert.equal(await panes.count(), 1);
  assert.deepEqual(errors, []);
  console.log('Page workbench: live side-by-side panes, notice, sidebar jump, settled-tab recall, restored and unusable layouts.');
} finally {
  await browser.close();
}
