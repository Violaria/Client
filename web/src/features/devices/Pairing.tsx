import { useEffect, useRef, useState } from 'react';
import type { DevicePairingIssued, DeviceView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { toast } from '../../app/Toast.tsx';
import { formatDate, type Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { issuePairing, revokePairing } from './client.ts';
import { Icon } from '../../app/Menu.tsx';
import { Copyable, DialogHead } from './DialogParts.tsx';
import { DeviceMark } from './DeviceMark.tsx';

/** No grant data is kept by the device list, a form submission or browser storage. */
export function Pairing({ api, items, t, close }: { api: Api; items: DeviceView[]; t: Translate; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [target, setTarget] = useState('');
  const [id, setId] = useState('');
  const [busy, setBusy] = useState(false);
  const [grant, setGrant] = useState<DevicePairingIssued>();
  const [visible, setVisible] = useState(false);
  const [error, setError] = useState('');
  const [revoking, setRevoking] = useState(false);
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
  const shut = () => dialog.current?.close();
  return (
    <dialog
      ref={dialog}
      className="device-dialog"
      aria-label={t('devicePair')}
      onCancel={(event) => {
        if (busy) event.preventDefault();
      }}
      onClose={close}
    >
      <DialogHead icon="device" title={t('devicePair')} t={t} close={shut} />
      {grant ? (
        <>
          <p className="pair-issued" role="status">
            <Icon name="clock" />
            {t('deviceGrantCreated', { Id: grant.PairingId, Expiry: formatDate(grant.ExpiresAt) })}
          </p>
          <dl className="device-facts">
            <div>
              <dt>{t('devicePairHost')}</dt>
              <dd>
                <Copyable text={grant.HostId} t={t} />
              </dd>
            </div>
          </dl>
          <p className="device-dialog-note">{t('devicePairUsage')}</p>
          {visible ? (
            <div className="pair-secret">
              <textarea
                readOnly
                aria-label={t('devicePairSecret')}
                autoComplete="off"
                spellCheck={false}
                value={JSON.stringify(grant)}
                onFocus={(event) => event.target.select()}
              />
              <Copyable block text={JSON.stringify(grant)} t={t} />
            </div>
          ) : (
            <button type="button" className="pair-reveal" onClick={() => setVisible(true)}>
              <Icon name="eye" />
              {t('devicePairReveal')}
            </button>
          )}
        </>
      ) : (
        <>
          <div className="pair-targets" role="radiogroup" aria-label={t('devicePairTarget')}>
            <button
              type="button"
              role="radio"
              aria-checked={target === ''}
              disabled={busy}
              onClick={() => setTarget('')}
            >
              <Icon name="plus" />
              <span>{t('devicePairNew')}</span>
            </button>
            {items.map((item) => (
              <button
                type="button"
                role="radio"
                key={item.Id}
                aria-checked={target === item.Id}
                disabled={busy}
                onClick={() => setTarget(item.Id)}
              >
                <DeviceMark id={item.Id} />
                <span>{item.Name}</span>
                <small>#{item.Number}</small>
              </button>
            ))}
          </div>
          {target && <p className="device-dialog-note">{t('devicePairReconnect')}</p>}
        </>
      )}
      {error && (
        <p className="device-dialog-error" role="alert">
          {error}
        </p>
      )}
      <div className="device-dialog-foot">
        {grant ? (
          <button type="button" className="quiet danger" disabled={busy} onClick={() => void act(true)}>
            <Icon name="trash" />
            {t('deviceRevokePairing')}
          </button>
        ) : revoking ? (
          <span className="pair-revoke">
            <input
              value={id}
              autoFocus
              placeholder={t('devicePairingId')}
              aria-label={t('devicePairingId')}
              autoComplete="off"
              spellCheck={false}
              disabled={busy}
              onChange={(event) => setId(event.target.value.trim())}
            />
            <button
              type="button"
              className="icon-button danger"
              title={t('deviceRevokePairing')}
              aria-label={t('deviceRevokePairing')}
              disabled={busy || !/^[a-f0-9]{16}$/.test(id)}
              onClick={() => void act(true)}
            >
              <Icon name="trash" />
            </button>
          </span>
        ) : (
          <button type="button" className="quiet" disabled={busy} onClick={() => setRevoking(true)}>
            {t('deviceRevokePairing')}
          </button>
        )}
        {!grant && (
          <button
            type="button"
            className="head-action"
            disabled={busy || (!!target && !items.some((item) => item.Id === target))}
            onClick={() => void act(false)}
          >
            <Icon name="plus" />
            {t('devicePairIssue')}
          </button>
        )}
      </div>
    </dialog>
  );
}
