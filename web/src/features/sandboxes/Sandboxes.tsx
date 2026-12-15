import { useEffect, useRef, useState } from 'react';
import type { SandboxAction, SandboxControl, SandboxView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { Icon, Menu } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';
import { changeSandbox, listSandboxControls, listSandboxes, openSandboxSession, type Command } from './client.ts';
import { Vacant } from '../../app/Placeholder.tsx';

const actions = {
  Create: 'sandboxCreate',
  Start: 'sandboxStart',
  Stop: 'sandboxStop',
  Reset: 'sandboxReset',
  Destroy: 'sandboxDestroy',
} as const;
const actionIcons = {
  Create: 'plus',
  Start: 'run',
  Stop: 'stop',
  Reset: 'undo',
  Destroy: 'trash',
} as const;
const states = {
  Reserved: 'sandboxReserved',
  Starting: 'sandboxStarting',
  Ready: 'sandboxReady',
  Stopped: 'sandboxStopped',
  Destroyed: 'sandboxDestroyed',
  Draining: 'sandboxDraining',
  Reconciling: 'sandboxReconciling',
} as const;

/** Whether the Host offers sandboxes this key may see or manage. */
export function sandboxesShown(api: Api): boolean {
  return (
    (supports(api, 'SandboxInventory') && api.holds('Principals:Read')) ||
    (supports(api, 'SandboxControl') && api.holds('Sandboxes:Manage'))
  );
}

/** What a pending operation keeps and loses. */
function impact(value: SandboxControl, t: Translate) {
  const action = value.Pending?.Action;
  if (action === 'Stop') return t('sandboxRetain');
  if (action !== 'Destroy' && action !== 'Reset') return '';
  return [
    t('sandboxErase'),
    value.Saved ? t('sandboxSaved', { Artifact: value.Saved.ArtifactId }) : t('sandboxDiscard'),
  ].join(' ');
}

/** The sandboxes page: guests observed under other principals, and the sandboxes this operator manages. */
export function Sandboxes({
  api,
  t,
  recipes,
  open,
  failed,
}: {
  api: Api;
  t: Translate;
  /** The Recipes a new Session may use. */
  recipes: string[];
  /** Shows a Session. */
  open: (session: string) => void;
  /** Tells of a request that failed. */
  failed: (error: unknown) => void;
}) {
  const [refresh, setRefresh] = useState(0);
  const [guests, setGuests] = useState<SandboxView[] | null>();
  const [controls, setControls] = useState<SandboxControl[] | null>();
  return (
    <main className="devices sandboxes">
      <header className="devices-head">
        <h1>{t('sandboxTitle')}</h1>
        <button
          type="button"
          className="icon-button"
          title={t('refresh')}
          aria-label={t('refresh')}
          onClick={() => setRefresh((count) => count + 1)}
        >
          <Icon name="refresh" />
        </button>
      </header>
      {(guests === null || controls === null) && <p role="status">{t('sandboxUnavailable')}</p>}
      <Observed api={api} t={t} refresh={refresh} report={setGuests} />
      <Managed api={api} t={t} refresh={refresh} report={setControls} recipes={recipes} open={open} failed={failed} />
      {guests?.length === 0 && controls?.length === 0 && <Vacant icon="virtual" label={t('sandboxEmpty')} />}
    </main>
  );
}

/** Guests the operator may observe, read again every 15 seconds while there are any. */
function Observed({
  api,
  t,
  refresh,
  report,
}: {
  api: Api;
  t: Translate;
  refresh: number;
  report: (items: SandboxView[] | null) => void;
}) {
  const identity = api.identity;
  const [result, setResult] = useState<{ api: Api; identity: Api['identity']; items?: SandboxView[] }>();
  useEffect(() => {
    let active = true;
    let timer: number | undefined;
    async function read() {
      try {
        const items = await listSandboxes(api);
        if (!active || api.identity !== identity) return;
        setResult({ api, identity, items });
        report(items);
        if (!items.length) return;
      } catch {
        if (!active || api.identity !== identity) return;
        setResult({ api, identity });
        report(null);
      }
      if (active && api.identity === identity) timer = window.setTimeout(read, 15000);
    }
    void read();
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [api, identity, refresh, report]);
  if (result?.api !== api || result.identity !== identity || !result.items?.length) return null;
  return (
    <section className="sandbox-section" aria-label={t('sandboxInventory')}>
      <h2>{t('sandboxInventory')}</h2>
      <div className="device-gallery">
        {result.items.map((guest) => (
          <article key={guest.Id} className="device-card sandbox-card">
            <div className="device-top">
              <span className="device-mark">
                <Icon name="virtual" />
              </span>
              <div className="sandbox-title">
                <strong>{guest.Name}</strong>
                <small>{t('sandboxPrincipal', { Name: guest.PrincipalId })}</small>
              </div>
              <span className="sandbox-connection">
                <i
                  className={`state-dot ${guest.Connection === 'Online' ? 'good' : guest.Connection === 'Inactive' ? 'bad' : ''}`}
                  aria-hidden="true"
                />
                {t(
                  guest.Connection === 'Online'
                    ? 'sandboxOnline'
                    : guest.Connection === 'Offline'
                      ? 'sandboxOffline'
                      : 'sandboxInactive',
                )}
              </span>
            </div>
          </article>
        ))}
      </div>
    </section>
  );
}

/** Sandboxes this operator manages, with their pending operation and the actions they allow. */
function Managed({
  api,
  t,
  refresh,
  report,
  recipes,
  open,
  failed,
}: {
  api: Api;
  t: Translate;
  refresh: number;
  report: (items: SandboxControl[] | null) => void;
  recipes: string[];
  open: (session: string) => void;
  failed: (error: unknown) => void;
}) {
  const identity = api.identity;
  const [result, setResult] = useState<{ api: Api; identity: Api['identity']; items?: SandboxControl[] }>();
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const revision = useRef(0);
  const allowed = supports(api, 'SandboxControl') && api.holds('Sandboxes:Manage');
  useEffect(() => {
    const current = ++revision.current;
    if (!allowed) {
      report([]);
      return;
    }
    lock.current = false;
    setBusy(false);
    void listSandboxControls(api)
      .then((value) => {
        if (current !== revision.current || identity !== api.identity) return;
        setResult({ api, identity, items: value });
        report(value);
      })
      .catch(() => {
        if (current !== revision.current || identity !== api.identity) return;
        setResult({ api, identity });
        report(null);
      });
    return () => {
      revision.current++;
    };
  }, [api, identity, allowed, refresh, report]);
  if (!allowed || result?.api !== api || result.identity !== identity || !result.items?.length) return null;
  const items = result.items;
  // A Session can begin where the guest is up and its folder answers.
  const usable = (item: SandboxControl) =>
    item.Online &&
    item.ProbeAllowed &&
    (item.State === 'Starting' || item.State === 'Ready') &&
    recipes.length > 0 &&
    api.holds('Sessions:Write');
  async function start(item: SandboxControl, recipe: string) {
    if (lock.current || api.identity !== identity) return;
    lock.current = true;
    setBusy(true);
    try {
      open(await openSandboxSession(api, item, recipe));
    } catch (error) {
      if (api.identity === identity) failed(error);
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  async function perform(item: SandboxControl, command: Command, action?: SandboxAction) {
    if (lock.current || api.identity !== identity) return;
    const current = revision.current;
    lock.current = true;
    setBusy(true);
    const active = () => current === revision.current && api.identity === identity;
    try {
      if (command === 'ApproveSandboxOperation') {
        if (!item.Pending || !api.holds('Approvals:Write')) return;
        const summary = [t('sandboxConfirm', { Name: item.Id }), t(actions[item.Pending.Action]), impact(item, t)].join(
          ' ',
        );
        if (!(await confirmAction(summary, t('sandboxApprove'))) || !active()) return;
      }
      const updated = await changeSandbox(api, item, command, action);
      if (!active()) return;
      const next = updated ? items.map((row) => (row.Id === item.Id ? updated : row)) : await listSandboxControls(api);
      if (active()) {
        setResult({ api, identity, items: next });
        report(next);
      }
    } catch {
      if (active()) {
        setResult({ api, identity });
        report(null);
      }
    } finally {
      if (active()) {
        lock.current = false;
        setBusy(false);
      }
    }
  }
  return (
    <section className="sandbox-section" aria-label={t('sandboxControls')}>
      <h2>{t('sandboxControls')}</h2>
      <div className="device-gallery">
        {items.map((item) => {
          const pending = item.Pending;
          const open = pending?.State === 'Pending' || pending?.State === 'Approved';
          return (
            <article className="device-card sandbox-card" key={item.Id}>
              <div className="device-top">
                <span className="device-mark">
                  <Icon name={item.Mode === 'Resident' ? 'virtual' : 'container'} />
                </span>
                <div className="sandbox-title">
                  <strong>{item.Id}</strong>
                  <small>{t(item.Mode === 'Resident' ? 'sandboxResident' : 'sandboxExclusive')}</small>
                </div>
                <span className="sandbox-connection">
                  <i className={`state-dot ${item.Online ? 'good' : ''}`} aria-hidden="true" />
                  {t(item.Online ? 'sandboxOnline' : 'sandboxOffline')}
                </span>
              </div>
              <div className="sandbox-tags">
                <span>{t(states[item.State])}</span>
                <span>{t(item.ProbeAllowed ? 'sandboxProbe' : 'sandboxNoProbe')}</span>
                {item.State === 'Stopped' && item.Mode === 'Exclusive' && <span>{t('sandboxRetained')}</span>}
              </div>
              {pending && (
                <div className="sandbox-pending" role="status">
                  <strong>
                    {t(
                      pending.State === 'Pending'
                        ? 'sandboxPending'
                        : pending.State === 'Approved'
                          ? 'sandboxApproved'
                          : 'sandboxUnknown',
                    )}{' '}
                    · {t(actions[pending.Action])}
                  </strong>
                  {impact(item, t) && <span>{impact(item, t)}</span>}
                  <code>{pending.Id}</code>
                </div>
              )}
              {(item.Actions.length > 0 || pending || usable(item)) && (
                <div className="sandbox-actions">
                  {usable(item) && (
                    <Menu
                      label={t('sandboxNewSession')}
                      className="sandbox-new"
                      disabled={busy}
                      content={recipes.map((recipe) => (
                        <button type="button" key={recipe} onClick={() => void start(item, recipe)}>
                          {recipe}
                        </button>
                      ))}
                    >
                      <Icon name="session" />
                      {t('sandboxNewSession')}
                    </Menu>
                  )}
                  {item.Actions.map((action) => (
                    <button
                      type="button"
                      key={action}
                      className={action === 'Reset' || action === 'Destroy' ? 'danger' : undefined}
                      disabled={busy}
                      onClick={() => void perform(item, 'RequestSandboxOperation', action)}
                    >
                      <Icon name={actionIcons[action]} />
                      {t(actions[action])}
                    </button>
                  ))}
                  {pending?.State === 'Pending' && api.holds('Approvals:Write') && (
                    <button
                      type="button"
                      className="primary"
                      disabled={busy}
                      onClick={() => void perform(item, 'ApproveSandboxOperation')}
                    >
                      <Icon name="shield" />
                      {t('sandboxApprove')}
                    </button>
                  )}
                  {open && (
                    <button type="button" disabled={busy} onClick={() => void perform(item, 'CancelSandboxOperation')}>
                      <Icon name="close" />
                      {t('sandboxCancel')}
                    </button>
                  )}
                  {pending && !open && (
                    <button type="button" disabled={busy} onClick={() => void perform(item, 'ReconcileSandbox')}>
                      <Icon name="refresh" />
                      {t('sandboxReconcile')}
                    </button>
                  )}
                </div>
              )}
            </article>
          );
        })}
      </div>
    </section>
  );
}
