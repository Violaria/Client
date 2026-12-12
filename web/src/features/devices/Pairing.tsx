import { useEffect, useRef, useState } from 'react';
import type { DevicePairingIssued, DeviceView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { toast } from '../../app/Toast.tsx';
import { formatDate, type Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { issuePairing, revokePairing } from './client.ts';

/** No grant data is kept by the device list, a form submission or browser storage. */
export function Pairing({ api, items, t, close }: { api: Api; items: DeviceView[]; t: Translate; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [target, setTarget] = useState('');
  const [id, setId] = useState('');
  const [busy, setBusy] = useState(false);
  const [grant, setGrant] = useState<DevicePairingIssued>();
  const [visible, setVisible] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => {
    if (!grant) return;
    const clear = () => {
      setVisible(false);
      setGrant(undefined);
    };
    const timer = setTimeout(clear, Math.max(0, Date.parse(grant.ExpiresAt) - Date.now()));
    window.addEventListener('pagehide', clear);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('pagehide', clear);
    };
  }, [grant]);
  async function act(revoke: boolean) {
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      if (revoke) {
        const publicId = grant?.PairingId ?? id;
        await revokePairing(api, publicId);
        toast(t('deviceGrantRevoked', { Id: publicId }));
        close();
      } else {
        const issued = await issuePairing(api, target || undefined);
        if (!dialog.current?.open) {
          await revokePairing(api, issued.PairingId);
          return;
        }
        setGrant(issued);
        setId('');
      }
    } catch (problem) {
      setError(
        t(
          problem instanceof Failure && problem.code === 'Device.InvalidEndpoint'
            ? 'devicePairDisabled'
            : 'devicePairUnavailable',
        ),
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <dialog
      ref={dialog}
      className="branch-dialog access-dialog device-pair"
      aria-label={t('devicePair')}
      onCancel={(event) => {
        if (busy) event.preventDefault();
      }}
      onClose={close}
    >
      <h3>{t('devicePair')}</h3>
      {grant ? (
        <>
          <p role="status">{t('deviceGrantCreated', { Id: grant.PairingId, Expiry: formatDate(grant.ExpiresAt) })}</p>
          <p>
            {t('devicePairHost')} <code>{grant.HostId}</code>
          </p>
          <p>{t('devicePairUsage')}</p>
          {visible ? (
            <label>
              {t('devicePairSecret')}
              <textarea
                readOnly
                autoComplete="off"
                spellCheck={false}
                value={JSON.stringify(grant)}
                onFocus={(event) => event.target.select()}
              />
            </label>
          ) : (
            <button type="button" onClick={() => setVisible(true)}>
              {t('devicePairReveal')}
            </button>
          )}
        </>
      ) : (
        <>
          <label>
            {t('devicePairTarget')}
            <select value={target} disabled={busy} onChange={(event) => setTarget(event.target.value)}>
              <option value="">{t('devicePairNew')}</option>
              {items.map((item) => (
                <option key={item.Id} value={item.Id}>
                  #{item.Number} · {item.Name}
                </option>
              ))}
            </select>
          </label>
          {target && (
            <p>
              {t('devicePairReconnect')} <code>{target}</code>
            </p>
          )}
          <button
            type="button"
            className="primary"
            disabled={busy || (!!target && !items.some((item) => item.Id === target))}
            onClick={() => void act(false)}
          >
            {t('devicePairIssue')}
          </button>
          <label>
            {t('devicePairingId')}
            <input
              value={id}
              autoComplete="off"
              spellCheck={false}
              disabled={busy}
              onChange={(event) => setId(event.target.value.trim())}
            />
          </label>
        </>
      )}
      {error && <p role="alert">{error}</p>}
      <div className="actions">
        <button type="button" disabled={busy || (!grant && !/^[a-f0-9]{16}$/.test(id))} onClick={() => void act(true)}>
          {t('deviceRevokePairing')}
        </button>
        <button type="button" className="quiet" disabled={busy} onClick={close}>
          {t('dismiss')}
        </button>
      </div>
    </dialog>
  );
}
