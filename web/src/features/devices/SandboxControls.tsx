import { useEffect, useState, useRef } from 'react';
import type { SandboxAction, SandboxControl } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import type { Translate } from '../../l10n.ts';
import { listSandboxControls, changeSandbox, type Command } from './client.ts';

const actions = {
  Create: 'sandboxCreate',
  Start: 'sandboxStart',
  Stop: 'sandboxStop',
  Reset: 'sandboxReset',
  Destroy: 'sandboxDestroy',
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

function impact(value: SandboxControl, t: Translate) {
  const action = value.Pending?.Action;
  if (action === 'Stop') return t('sandboxRetain');
  if (action !== 'Destroy' && action !== 'Reset') return '';
  return [
    t('sandboxErase'),
    value.Saved ? t('sandboxSaved', { Artifact: value.Saved.ArtifactId }) : t('sandboxDiscard'),
  ].join(' ');
}

export function SandboxControls({ api, t, refresh }: { api: Api; t: Translate; refresh: number }) {
  const identity = api.identity;
  const [result, setResult] = useState<{ api: Api; identity: Api['identity']; items?: SandboxControl[] }>();
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const revision = useRef(0);
  const allowed = supports(api, 'SandboxControl') && api.holds('Sandboxes:Manage');
  useEffect(() => {
    const current = ++revision.current;
    if (!allowed) return;
    lock.current = false;
    setBusy(false);
    void listSandboxControls(api)
      .then((value) => {
        if (current === revision.current && identity === api.identity) setResult({ api, identity, items: value });
      })
      .catch(() => {
        if (current === revision.current && identity === api.identity) setResult({ api, identity });
      });
    return () => {
      revision.current++;
    };
  }, [api, identity, allowed, refresh]);
  if (!allowed || result?.api !== api || result.identity !== identity || result.items?.length === 0) return null;
  if (!result.items) return <p role="status">{t('sandboxUnavailable')}</p>;
  const items = result.items;
  async function perform(item: SandboxControl, command: Command, action?: SandboxAction) {
    if (lock.current || api.identity !== identity) return;
    const current = revision.current;
    lock.current = true;
    setBusy(true);
    const active = () => current === revision.current && api.identity === identity;
    try {
      if (command === 'ApproveSandboxOperation') {
        if (!item.Pending || !api.holds('Approvals:Write')) return;
        const summary = [
          t('sandboxConfirm', { Name: item.Id }),
          t('sandboxGeneration', { Number: String(item.Generation) }),
          t(actions[item.Pending.Action]),
          impact(item, t),
        ].join(' ');
        if (!(await confirmAction(summary, t('sandboxApprove'))) || !active()) return;
      }
      const updated = await changeSandbox(api, item, command, action);
      if (!active()) return;
      const next = updated ? items.map((row) => (row.Id === item.Id ? updated : row)) : await listSandboxControls(api);
      if (active()) setResult({ api, identity, items: next });
    } catch {
      if (active()) setResult({ api, identity });
    } finally {
      if (active()) {
        lock.current = false;
        setBusy(false);
      }
    }
  }
  return (
    <section className="sandbox-inventory" aria-label={t('sandboxControls')}>
      <h2>{t('sandboxControls')}</h2>
      {items.map((item) => (
        <div className="sandbox-control" key={item.Id}>
          <div>
            <strong>{item.Id}</strong> · {t('sandboxGeneration', { Number: String(item.Generation) })} ·{' '}
            {t(item.Mode === 'Resident' ? 'sandboxResident' : 'sandboxExclusive')}
          </div>
          <div>
            {t(states[item.State])} · {t(item.Online ? 'sandboxOnline' : 'sandboxOffline')} ·{' '}
            {t(item.ProbeAllowed ? 'sandboxProbe' : 'sandboxNoProbe')}
          </div>
          {item.State === 'Stopped' && item.Mode === 'Exclusive' && <div>{t('sandboxRetained')}</div>}
          {item.Pending && (
            <div role="status">
              {t(
                item.Pending.State === 'Pending'
                  ? 'sandboxPending'
                  : item.Pending.State === 'Approved'
                    ? 'sandboxApproved'
                    : 'sandboxUnknown',
              )}{' '}
              · {t(actions[item.Pending.Action])} · {item.Pending.Id} <strong>{impact(item, t)}</strong>
            </div>
          )}
          <div className="sandbox-actions">
            {item.Actions.map((action) => (
              <button
                type="button"
                key={action}
                disabled={busy}
                onClick={() => void perform(item, 'RequestSandboxOperation', action)}
              >
                {t(actions[action])}
              </button>
            ))}
            {(item.Pending?.State === 'Pending' || item.Pending?.State === 'Approved') && (
              <>
                {item.Pending.State === 'Pending' && api.holds('Approvals:Write') && (
                  <button type="button" disabled={busy} onClick={() => void perform(item, 'ApproveSandboxOperation')}>
                    {t('sandboxApprove')}
                  </button>
                )}
                <button type="button" disabled={busy} onClick={() => void perform(item, 'CancelSandboxOperation')}>
                  {t('sandboxCancel')}
                </button>
              </>
            )}
            {item.Pending && item.Pending.State !== 'Pending' && item.Pending.State !== 'Approved' && (
              <button type="button" disabled={busy} onClick={() => void perform(item, 'ReconcileSandbox')}>
                {t('sandboxReconcile')}
              </button>
            )}
          </div>
        </div>
      ))}
    </section>
  );
}
