// Browser acceptance of the Stage page against a running Host: the whole cast is drawn and moves, the three skies,
// a switch and a limit saved and read back, a conflict with another writer, and the view of a key that reads only.
// STAGE_TEST_URL is the Host's origin, STAGE_TEST_TOKEN the file of an owner key, STAGE_TEST_EVIDENCE a directory.
import { chromium, expect } from '@playwright/test';
import { readFileSync, writeFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { translator } from '../web/src/l10n.ts';
import { ProtocolHeader, CurrentProtocolVersion } from '../vendor/armillaryProtocolTypescript/index.js';
import { route } from '../web/src/routes.ts';
import { cast } from '../web/src/features/stage/cast.ts';

const url = process.env.STAGE_TEST_URL;
const token = readFileSync(process.env.STAGE_TEST_TOKEN, 'utf8').trim();
const evidence = process.env.STAGE_TEST_EVIDENCE;
const browser = await chromium.launch({
  headless: true,
  args: ['--no-proxy-server'],
  ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
});
const reports = [];

/** Calls the Host with a key, outside any browser session. */
async function call(key, operation, parameters, body) {
  const target = route(operation, parameters);
  const response = await fetch(url + target.path, {
    method: target.method,
    headers: {
      Authorization: `Bearer ${key}`,
      [ProtocolHeader]: CurrentProtocolVersion,
      ...(body ? { 'content-type': 'application/json', 'Idempotency-Key': crypto.randomUUID() } : {}),
    },
    body: body ? JSON.stringify(body) : undefined,
  });
  return { status: response.status, value: await response.json() };
}

/** A page of a browser session opened with `key`, in `language`, on the Stage tab. */
async function open(key, language, width) {
  const t = translator(language);
  const context = await browser.newContext({ viewport: { width, height: 950 } });
  await context.addInitScript((chosen) => localStorage.setItem('armillary.language', chosen), language);
  const login = await context.request.post(url + route('browserLogin').path, {
    headers: { Authorization: `Bearer ${key}`, [ProtocolHeader]: CurrentProtocolVersion },
  });
  assert(login.ok(), `login ${login.status()}`);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(String(error)));
  await page.goto(url);
  await page.locator('nav.rail').waitFor();
  await page.getByRole('button', { name: t('stageTitle'), exact: true }).click();
  await expect(page.locator('.stage-figure')).toHaveCount(cast.figures.length);
  return { t, context, page, errors };
}

/** The data of a figure's canvas, to tell whether its picture changed. */
const drawn = (page, name) =>
  page.evaluate(
    (index) => document.querySelectorAll('.stage-figure canvas')[index].toDataURL(),
    cast.figures.findIndex((figure) => figure.name === name),
  );
const card = (page, name) =>
  page.locator('.stage-figure').nth(cast.figures.findIndex((figure) => figure.name === name));

try {
  const reset = async () => {
    const current = (await call(token, 'stageSettings')).value;
    const stored = await call(token, 'publishStageSettings', undefined, {
      expectedVersion: current.version,
      without: [],
      maxObjects: cast.limits.maxObjects,
      emptyPercent: cast.limits.emptyPercent,
    });
    assert.equal(stored.status, 200);
    return stored.value;
  };
  for (const language of ['zh-Hans', 'en', 'la']) {
    const start = await reset();
    const { t, context, page, errors } = await open(token, language, language === 'la' ? 640 : 1280);
    await expect(page.locator('.stage-options')).toContainText(t('stageVersion', { version: String(start.version) }));
    // Every figure has a name of this language and a picture with more than the sky in it.
    for (const figure of cast.figures)
      await expect(card(page, figure.name).locator('.figure-caption')).toContainText(
        t('stageElementName', { element: figure.name }),
      );
    const plain = await page.evaluate(
      () =>
        [...document.querySelectorAll('.stage-figure canvas')].filter((canvas) => {
          const { data } = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height);
          for (let at = 4; at < data.length; at += 4)
            if (data[at] !== data[0] || data[at + 1] !== data[1] || data[at + 2] !== data[2]) return false;
          return true;
        }).length,
    );
    assert.equal(plain, 0, 'a figure has an empty picture');
    // The frames of the dragon take turns, and the tree stays as it is.
    const [dragon, tree] = [await drawn(page, 'dragon'), await drawn(page, 'tree')];
    await expect.poll(() => drawn(page, 'dragon'), { timeout: 5000 }).not.toBe(dragon);
    assert.equal(await drawn(page, 'tree'), tree);
    await page.screenshot({ path: `${evidence}/stage-night-${language}.png`, fullPage: true });
    // The three skies.
    for (const hours of ['day', 'twilight']) {
      await page.getByRole('button', { name: t('stageHours', { hours }), exact: true }).click();
      assert.notEqual(await drawn(page, 'tree'), tree);
      if (language === 'zh-Hans') await page.screenshot({ path: `${evidence}/stage-${hours}.png`, fullPage: true });
    }
    await page.getByRole('button', { name: t('stageHours', { hours: 'night' }), exact: true }).click();
    // The dragon is kept away: the whale takes a share of its chance, and the Host stores it.
    const chance = async (name) => {
      const trigger = card(page, name).locator('.figure-open');
      await trigger.focus();
      await page.keyboard.press('Enter');
      const dialog = page.getByRole('dialog', {name:t('stageElementName', {element:name}), exact:true});
      await expect(dialog).toBeVisible();
      const result = await dialog.locator('dd').last().textContent();
      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
      return result;
    };
    const whale = await chance('whale');
    await card(page, 'dragon').getByRole('checkbox').uncheck();
    assert.notEqual(await chance('whale'), whale);
    assert.equal(await chance('dragon'), t('stageChance', {day:'0',twilight:'0',night:'0'}));
    await expect(page.locator('.stage-settings')).toContainText(t('stageUnsaved'));
    await page.getByRole('button', {name:t('stageSettingsHeading'), exact:true}).click();
    await page.getByLabel(t('stageMaxObjects')).fill('1');
    await page.getByRole('button', { name: t('save'), exact: true }).click();
    await expect(page.locator('.stage-settings')).toContainText(
      t('stageSaved', { version: String(start.version + 1) }),
    );
    const stored = (await call(token, 'stageSettings')).value;
    assert.deepEqual(stored, { ...start, version: start.version + 1, without: ['dragon'], maxObjects: 1 });
    await page.reload();
    await page.locator('nav.rail').waitFor();
    await page.getByRole('button', { name: t('stageTitle'), exact: true }).click();
    await expect(card(page, 'dragon').getByRole('checkbox')).not.toBeChecked();
    await expect(page.getByLabel(t('stageMaxObjects'))).toHaveValue('1');
    // Another writer comes first: the page shows the settings of the Host and says so.
    const other = await call(token, 'publishStageSettings', undefined, {
      expectedVersion: stored.version,
      without: ['whale', 'phoenix'],
      maxObjects: 2,
      emptyPercent: 50,
    });
    assert.equal(other.status, 200);
    await card(page, 'tree').getByRole('checkbox').uncheck();
    await page.getByRole('button', { name: t('save'), exact: true }).click();
    await expect(page.locator('.stage-settings')).toContainText(
      t('stageConflict', { version: String(other.value.version) }),
    );
    await expect(card(page, 'tree').getByRole('checkbox')).toBeChecked();
    await expect(card(page, 'whale').getByRole('checkbox')).not.toBeChecked();
    await expect(page.locator('.stage-options')).toContainText(t('stageUnknownNames', { names: 'phoenix' }));
    assert.deepEqual((await call(token, 'stageSettings')).value, other.value);
    await page.screenshot({ path: `${evidence}/stage-conflict-${language}.png`, fullPage: true });
    assert.deepEqual(errors, []);
    assert(
      await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),
      'the page is wider than the window',
    );
    await context.close();
    reports.push({ language, figures: cast.figures.length, motion: true, skies: 3, saved: true, conflict: true });
  }
  // A key that reads the configuration sees the settings and cannot change them.
  const access = {
    scopes: ['configuration:read'],
    grants: {
      models: { kind: 'ids', ids: [] },
      recipes: { kind: 'ids', ids: [] },
      workspaces: { kind: 'ids', ids: [] },
    },
  };
  const id = `reader${Date.now()}`;
  assert.equal((await call(token, 'createPrincipal', undefined, { id, name: 'Reader', access })).status, 200);
  const issued = await call(token, 'createKey', { principalId: id }, { name: 'stage', access });
  assert.equal(issued.status, 200, JSON.stringify(issued.value));
  const { t, context, page, errors } = await open(issued.value.secret, 'zh-Hans', 1280);
  await expect(page.locator('.stage-settings')).toContainText(t('stageReadOnly'));
  await expect(page.getByRole('button', { name: t('save'), exact: true })).toHaveCount(0);
  await expect(card(page, 'whale').getByRole('checkbox')).toBeDisabled();
  await expect(page.getByLabel(t('stageMaxObjects'))).toBeDisabled();
  await page.screenshot({ path: `${evidence}/stage-read-only.png`, fullPage: true });
  assert.deepEqual(errors, []);
  await context.close();
  await call(token, 'disablePrincipal', { principalId: id });
  await reset();
  reports.push({ readOnly: true });
} finally {
  await browser.close();
}
writeFileSync(`${evidence}/stage-browser.json`, JSON.stringify(reports, null, 2) + '\n');
console.log(JSON.stringify(reports));
