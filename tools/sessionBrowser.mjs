/** Follow the same Session navigation controls as a keyboard or touch user. */
export async function leaveInspection(page) {
  const dialog = page.locator('.session-inspector[open]');
  if (await dialog.isVisible()) await dialog.locator('.inspector-head button').click();
}

export async function inspectSession(page, area) {
  await leaveInspection(page);
  await page.locator('.conversation .open-inspector').click();
  await page.locator(`.conversation [data-inspect="${area}"]`).click();
  await page.locator('.session-inspector[open]').waitFor();
}

export async function chooseSession(page, id) {
  await leaveInspection(page);
  await page.locator('.workspace').waitFor();
  const row = page.locator('.session-list .session').filter({ hasText: id.slice(0, 8) });
  await row.waitFor({ state: 'attached' });
  if (!(await row.isVisible())) await page.locator('.index-toggle').click();
  await row.click();
}

export async function openModule(page, name) {
  await leaveInspection(page);
  const nav = page.locator('nav.rail');
  await nav.waitFor();
  const target = nav.getByRole('button', { name, exact: true });
  await target.click();
}

/**
 * Opens a configuration from the index or, on narrow screens, the compact selector. A label `id · revision` naming an
 * older revision opens the configuration and loads that revision from its history into the editor.
 */
export async function chooseConfig(page, label) {
  const rows = page.locator('.config-list > button');
  const picker = page.locator('.version-picker');
  const named = label?.match(/^(.+?) ·(?: (\d+))?$/);
  const id = named ? named[1] : label;
  const row = id === undefined ? rows.first() : rows.filter({ hasText: new RegExp(`^${id.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`) }).first();
  await row.waitFor({ state: 'attached' }).catch(async (error) => {
    throw Error(
      `No configuration entry ${label}; listed: ${(await rows.allInnerTexts()).join(' | ')}; kind: ${await page.locator('.config-navigation .select-trigger').first().getAttribute('data-value')}`,
      { cause: error },
    );
  });
  if (await picker.isVisible()) await pick(page, picker, { label: (await row.textContent()).trim() });
  else await row.click();
  const revision = named?.[2];
  const toggle = page.locator('.config-editor .history-toggle');
  if (!revision || !(await toggle.count())) return;
  await toggle.click();
  const restore = page.locator(`.config-history li[data-revision="${revision}"] .history-restore`);
  if (await restore.count()) await restore.click();
  await toggle.click();
}

/** Chooses an option of a console-drawn select by its value or its visible label. */
export async function pick(page, trigger, choice) {
  await trigger.click();
  const options = page.locator('.select-list:popover-open li[role="option"]');
  const option =
    typeof choice === 'string'
      ? options.and(page.locator(`[data-value=${JSON.stringify(choice)}]`))
      : options.filter({ hasText: choice.label });
  await option.first().click();
}

/** Opens a read-only JSON panel for editing and replaces its text. */
export async function editCode(field, text) {
  const area = field.locator('textarea').first();
  if ((await area.getAttribute('readonly')) !== null) await field.locator('.code-toggle').first().click();
  await area.fill(text);
}

/** Adds an unset optional setting from its group's tray. */
export async function addOptional(page, path) {
  await page.locator(`.config-optional-tray [data-property=${JSON.stringify(path)}]`).click();
}

/** Removes a present optional setting. */
export async function removeOptional(page, path) {
  await page.locator(`.config-property[data-property=${JSON.stringify(path)}] > .property-remove`).click();
}

/** The notification that a save was accepted. */
export function saved(page) {
  return page.locator('.toast:not(.bad)').last();
}

/** The diagnosis code of the newest failure notification. */
export function failureCode(page) {
  return page.locator('.toast.bad').last().locator('code');
}

/** Closes every failure notification. */
export async function dismissFailures(page) {
  const close = page.locator('.toast.bad .toast-close');
  while (await close.count()) await close.first().click();
}
