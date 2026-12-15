// The executable and policy are operator inputs. No model-provided selectors,
// script, addresses, storage state or Chromium arguments cross this boundary.
const { createInterface } = require('node:readline');
const { createHash, randomUUID } = require('node:crypto');
const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
let browser, page, allowed, start, view;
const digest = (x) => createHash('sha256').update(JSON.stringify(x)).digest('hex');
async function open(config) {
  const { chromium } = require(config.Playwright);
  const local = typeof config.Html === 'string';
  if (local === !!config.StartUrl || (!local && !config.Proxy)) throw Error();
  start = new URL(local ? 'https://app.invalid/' : config.StartUrl);
  if (start.protocol !== 'https:' || start.username || start.password) throw Error();
  allowed = (text) => {
    const u = new URL(text);
    return u.origin === start.origin && u.protocol === 'https:' && !u.username && !u.password;
  };
  browser = await chromium.launch({
    headless: true,
    executablePath: config.Chromium,
    chromiumSandbox: !(local && config.ContainerIsolated === true),
    proxy: local ? undefined : { server: config.Proxy, bypass: '<-loopback>' },
    args: [
      '--disable-background-networking',
      '--disable-extensions',
      '--disable-sync',
      '--disable-quic',
      '--force-webrtc-ip-handling-policy=disable_non_proxied_udp',
    ],
  });
  const context = await browser.newContext({ acceptDownloads: false, serviceWorkers: 'block', permissions: [] });
  page = await context.newPage();
  page.setDefaultTimeout(5000);
  context.on('page', (p) => {
    if (p !== page) void p.close();
  });
  page.on('dialog', (d) => void d.dismiss());
  await context.routeWebSocket('**/*', (ws) => ws.close());
  await context.route('**/*', async (route) => {
    const req = route.request();
    if (!allowed(req.url()) || req.frame() !== page.mainFrame()) return route.abort();
    if (local)
      return req.url() === start.href && req.resourceType() === 'document'
        ? route.fulfill({
            contentType: 'text/html',
            body: config.Html,
            headers: {
              'Content-Security-Policy':
                "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; frame-src 'none'",
            },
          })
        : route.abort();
    // Do not follow server-side redirects on the request's behalf.
    try {
      const response = await route.fetch({ maxRedirects: 0, timeout: 5000 });
      if (response.status() >= 300 && response.status() < 400) return route.abort();
      return route.fulfill({ response });
    } catch {
      return route.abort();
    }
  });
  await page.goto(start.href, { waitUntil: 'domcontentloaded' });
  return { status: 'done' };
}
// Read and consume the retained DOM nodes in the same event-loop turn as
// the second validation. Mutation, replacement and obstruction all invalidate.
function documentAction({ sample, op }) {
  const collect = () => {
    const nodes = [],
      elements = [];
    const controls = document.querySelectorAll('button,a[href],input,textarea,[role=button]');
    if (controls.length > 2048) return null;
    for (const element of controls) {
      if (nodes.length === 128) break;
      if (
        element.matches(':disabled,[readonly],[aria-disabled=true]') ||
        element.closest('[hidden],[inert],[aria-hidden=true]')
      )
        continue;
      if (element instanceof HTMLInputElement && !['text', 'search', 'button'].includes(element.type)) continue;
      if (element.matches('a[download],a[target]:not([target="_self"])')) continue;
      if (element instanceof HTMLAnchorElement && new URL(element.href).origin !== location.origin) continue;
      const rect = element.getBoundingClientRect();
      const x = rect.x + rect.width / 2,
        y = rect.y + rect.height / 2;
      if (
        !rect.width ||
        !rect.height ||
        !element.checkVisibility({ opacityProperty: true, visibilityProperty: true }) ||
        !element.contains(document.elementFromPoint(x, y))
      )
        continue;
      const role = element.matches('input:not([type=button]),textarea')
        ? 'Field'
        : element.matches('a')
          ? 'Link'
          : 'Button';
      if (
        role === 'Field' &&
        /password|credit.card|one.time|cc-|otp|token|secret/i.test(
          [element.autocomplete, element.name, element.id, element.placeholder].join(' '),
        )
      )
        continue;
      const label = (
        element.getAttribute('aria-label') ||
        element.labels?.[0]?.innerText ||
        element.placeholder ||
        element.innerText ||
        ''
      ).slice(0, 160);
      nodes.push(element);
      elements.push({ role, label });
    }
    return {
      nodes,
      elements,
      text: document.body.innerText.slice(0, 4000),
      href: location.href,
      x: scrollX,
      y: scrollY,
    };
  };
  const now = collect();
  if (!now) return null;
  const { nodes, ...info } = now;
  if (!sample) {
    const observation = { nodes, info, dirty: false };
    const watch = new MutationObserver(() => {
      observation.dirty = true;
      watch.disconnect();
    });
    watch.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
    observation.watch = watch;
    return observation;
  }
  sample.watch.disconnect();
  if (
    sample.dirty ||
    JSON.stringify(info) !== JSON.stringify(sample.info) ||
    nodes.some((x, i) => x !== sample.nodes[i])
  )
    return 'stale';
  if (op.action === 'scroll') {
    scrollBy({ top: innerHeight * 0.8 * (op.direction === 'Down' ? 1 : -1), behavior: 'instant' });
    return 'done';
  }
  const n = nodes[op.target],
    item = info.elements[op.target];
  if (!n) return 'stale';
  if (op.action === 'click' && item.role !== 'Field') {
    n.click();
    return 'done';
  }
  if (op.action === 'fill' && item.role === 'Field') {
    if (n.maxLength >= 0 && op.text.length > n.maxLength) return 'stale';
    const prototype = n instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(prototype, 'value').set.call(n, op.text);
    n.dispatchEvent(new Event('input', { bubbles: true }));
    if (n.value !== op.text) throw Error();
    return 'done';
  }
  return 'stale';
}
async function perform(op) {
  if (op.action === 'open') return open(op.config);
  if (!page || !allowed(page.url())) return { status: 'stale' };
  const previous = view;
  view = undefined;
  if (op.action === 'observe') {
    if (previous) await previous.handle.dispose();
    const handle = await page.evaluateHandle(documentAction, {});
    const info = await handle.evaluate((o) => o?.info);
    if (!info || !allowed(info.href)) {
      await handle.dispose();
      return { status: 'stale' };
    }
    const revision = digest([randomUUID(), info]);
    view = { revision, handle };
    return { status: 'view', revision, elements: info.elements, text: info.text };
  }
  if (!previous || previous.revision !== op.revision) return { status: 'stale' };
  try {
    if (
      !(await previous.handle
        .evaluate((o) => o.nodes[0]?.ownerDocument === document || o.nodes.length === 0)
        .catch(() => false))
    )
      return { status: 'stale' };
    const status = await page.evaluate(documentAction, { sample: previous.handle, op });
    return { status };
  } finally {
    await previous.handle.dispose();
  }
}
async function main() {
  for await (const line of lines) {
    const reply = await perform(JSON.parse(line));
    process.stdout.write(JSON.stringify(reply) + '\n');
  }
}
main()
  .catch(() => {
    process.exitCode = 1;
  })
  .finally(async () => {
    lines.close();
    await browser?.close();
    process.exit(process.exitCode || 0);
  });
