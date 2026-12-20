import { useCallback, useEffect, useRef, useState } from 'react';
import type { SandboxAction, SandboxControl, SandboxView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { Icon, Menu } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';
import {
  approveSandbox,
  cancelSandbox,
  listSandboxControls,
  listSandboxes,
  openSandboxSession,
  reconcileSandbox,
  requestSandbox,
} from './client.ts';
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
  Reserved: ['sandboxReserved', 'wait'],
  Starting: ['sandboxStarting', 'run'],
  Ready: ['sandboxReady', 'good'],
  Stopped: ['sandboxStopped', ''],
  Destroyed: ['sandboxDestroyed', ''],
  Draining: ['sandboxDraining', 'run'],
  Reconciling: ['sandboxReconciling', 'run'],
} as const;
/** Actions that erase the guest's disk; they are confirmed and kept in the menu. */
const erasing = (action: SandboxAction) => action === 'Reset' || action === 'Destroy';
/** How often a sandbox on its way to another state is read again. */
const Follow = 4000;

/** Whether the Host offers sandboxes this key may see or manage. */
export function sandboxesShown(api: Api): boolean {
  return (
    (supports(api, 'SandboxInventory') && api.holds('Principals:Read')) ||
    (supports(api, 'SandboxControl') && api.holds('Sandboxes:Manage'))
  );
}

/** What a sandbox is doing now: its label and the tone of its dot. */
function status(item: SandboxControl, t: Translate): [string, string] {
  if (!item.Online) return [t('sandboxOffline'), ''];
  const pending = item.Pending;
  if (pending?.State === 'Approved' || pending?.State === 'Dispatched')
    return [t('sandboxActing', { Action: pending.Action }), 'run'];
  if (pending?.State === 'Unknown') return [t('sandboxUnsettled', { Action: pending.Action }), 'wait'];
  const [label, tone] = states[item.State];
  return [t(label), tone];
}

/** Whether the sandbox is on its way to another state. */
function moving(item: SandboxControl) {
  const pending = item.Pending?.State;
  return (
    pending === 'Approved' ||
    pending === 'Dispatched' ||
    item.State === 'Starting' ||
    item.State === 'Draining' ||
    item.State === 'Reconciling'
  );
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
      {(guests === null || controls === null) && (
        <p role="status" className="late">
          {t('sandboxUnavailable')}
        </p>
      )}
      <Managed api={api} t={t} refresh={refresh} report={setControls} recipes={recipes} open={open} failed={failed} />
      <Observed api={api} t={t} refresh={refresh} report={setGuests} />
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
  const [items, setItems] = useState<{ api: Api; items: SandboxView[] }>();
  useEffect(() => {
    let active = true;
    let timer: number | undefined;
    async function read() {
      try {
        const value = await listSandboxes(api);
        if (!active) return;
        setItems({ api, items: value });
        report(value);
        if (!value.length) return;
      } catch {
        if (!active) return;
        report(null);
      }
      if (active) timer = window.setTimeout(read, 15000);
    }
    void read();
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [api, refresh, report]);
  if (items?.api !== api || !items.items.length) return null;
  return (
    <section className="sandbox-section" aria-label={t('sandboxInventory')}>
      <h2>{t('sandboxInventory')}</h2>
      <div className="device-gallery">
        {items.items.map((guest) => (
          <article key={guest.Id} className="device-card sandbox-card">
            <div className="device-top">
              <span className="device-mark">
                <Icon name="virtual" />
              </span>
              <div className="sandbox-title">
                <strong>{guest.Name}</strong>
                <small>{guest.PrincipalId}</small>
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

/** Sandboxes this operator manages: their state, and the actions they allow. */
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
  const [items, setItems] = useState<{ api: Api; items: SandboxControl[] }>();
  const [busy, setBusy] = useState(false);
  const generation = useRef(0);
  const allowed = supports(api, 'SandboxControl') && api.holds('Sandboxes:Manage');
  const approver = api.holds('Approvals:Write');
  const read = useCallback(async () => {
    const current = ++generation.current;
    if (!allowed) {
      report([]);
      return;
    }
    try {
      const value = await listSandboxControls(api);
      if (current !== generation.current) return;
      setItems({ api, items: value });
      report(value);
    } catch {
      if (current === generation.current) report(null);
    }
  }, [api, allowed, report]);
  useEffect(() => {
    void read();
    return () => {
      generation.current++;
    };
  }, [read, refresh]);
  const shown = items?.api === api ? items.items : undefined;
  const following = !!shown?.some(moving);
  useEffect(() => {
    if (!following) return;
    const timer = window.setInterval(() => void read(), Follow);
    return () => window.clearInterval(timer);
  }, [following, read]);
  if (!allowed || !shown?.length) return null;

  /** Runs one change, then reads the sandboxes again; a failure is told in a toast. */
  async function change(work: () => Promise<unknown>) {
    if (busy) return;
    setBusy(true);
    try {
      await work();
    } catch (error) {
      failed(error);
    } finally {
      await read();
      setBusy(false);
    }
  }
  /** Requests an action and, for an operator who may approve, approves it in the same step. */
  async function perform(item: SandboxControl, action: SandboxAction) {
    if (erasing(action)) {
      const question = [
        t(action === 'Reset' ? 'sandboxResetConfirm' : 'sandboxDestroyConfirm', { Name: item.Id }),
        item.Saved ? t('sandboxSaved', { Artifact: item.Saved.ArtifactId }) : '',
      ]
        .filter(Boolean)
        .join(' ');
      if (!(await confirmAction(question, t(actions[action])))) return;
    }
    await change(async () => {
      const operation = await requestSandbox(api, item, action);
      if (operation.State === 'Pending' && approver) await approveSandbox(api, operation);
    });
  }
  async function start(item: SandboxControl, recipe: string) {
    if (busy) return;
    setBusy(true);
    try {
      open(await openSandboxSession(api, item, recipe));
    } catch (error) {
      failed(error);
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="sandbox-section" aria-label={t('sandboxControls')}>
      <div className="device-gallery">
        {shown.map((item) => {
          const pending = item.Pending;
          const awaiting = pending?.State === 'Pending';
          const unsettled = pending?.State === 'Unknown';
          const [label, tone] = status(item, t);
          const usable =
            item.Online &&
            item.ProbeAllowed &&
            (item.State === 'Starting' || item.State === 'Ready') &&
            recipes.length > 0 &&
            api.holds('Sessions:Write');
          const direct = item.Actions.filter((action) => !erasing(action));
          const risky = item.Actions.filter(erasing);
          const mode = t(item.Mode === 'Resident' ? 'sandboxResident' : 'sandboxExclusive');
          return (
            <article className="device-card sandbox-card" key={item.Id}>
              <div className="device-top">
                <span className="device-mark" title={mode}>
                  <Icon name={item.Mode === 'Resident' ? 'virtual' : 'container'} />
                </span>
                <div className="sandbox-title">
                  <strong>{item.Id}</strong>
                  <small title={mode}>
                    {t(item.Mode === 'Resident' ? 'sandboxResidentShort' : 'sandboxExclusive')}
                  </small>
                </div>
                <span className="sandbox-connection">
                  <i className={`state-dot ${tone}`} aria-hidden="true" />
                  {label}
                </span>
              </div>
              {awaiting && (
                <div className="sandbox-pending" role="status">
                  <span>{t('sandboxAwaiting', { Action: pending.Action })}</span>
                  <div className="sandbox-actions">
                    {approver && (
                      <button
                        type="button"
                        className="primary"
                        disabled={busy}
                        onClick={() => void change(() => approveSandbox(api, pending))}
                      >
                        {t('sandboxApprove')}
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void change(() => cancelSandbox(api, item.Id, pending))}
                    >
                      {t('sandboxCancel')}
                    </button>
                  </div>
                </div>
              )}
              <div className="sandbox-actions">
                {usable && (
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
                {unsettled && (
                  <button type="button" disabled={busy} onClick={() => void change(() => reconcileSandbox(api, item))}>
                    <Icon name="refresh" />
                    {t('sandboxRequery')}
                  </button>
                )}
                {!awaiting &&
                  direct.map((action) => (
                    <button type="button" key={action} disabled={busy} onClick={() => void perform(item, action)}>
                      <Icon name={actionIcons[action]} />
                      {t(actions[action])}
                    </button>
                  ))}
                {!awaiting && risky.length > 0 && (
                  <Menu
                    label={t('moreActions')}
                    icon="more"
                    className="sandbox-more"
                    disabled={busy}
                    content={risky.map((action) => (
                      <button type="button" key={action} className="danger" onClick={() => void perform(item, action)}>
                        <Icon name={actionIcons[action]} />
                        {t(actions[action])}
                      </button>
                    ))}
                  />
                )}
              </div>
            </article>
          );
        })}
      </div>
    </section>
  );
}
