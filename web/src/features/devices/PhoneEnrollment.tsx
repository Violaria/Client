import { useEffect, useRef, useState } from 'react';
import type { PhoneCandidate, PhoneNode, PhoneScanResult, PhoneSelection } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { Failure } from '../../protocol.ts';
import { registerPhone, scanPhones } from './phoneDirectory.ts';

export function PhoneEnrollment({
  api,
  nodes,
  t,
  close,
  claim,
  reload,
  busy,
  setBusy,
}: {
  api: Api;
  nodes: PhoneNode[];
  t: Translate;
  close: () => void;
  claim: (candidate: PhoneCandidate) => Promise<void>;
  reload: () => Promise<unknown>;
  busy: boolean;
  setBusy: (value: boolean) => void;
}) {
  const [node, setNode] = useState('');
  const [scan, setScan] = useState<PhoneScanResult>();
  const [loading, setLoading] = useState(false);
  const [ticket, setTicket] = useState('');
  const [name, setName] = useState('');
  const [error, setError] = useState<'phoneScanError' | 'phoneChanged' | 'phoneDuplicate' | 'phoneCheck'>();
  const seq = useRef(0);
  const selected = nodes.find((n) => n.Device === node);
  function select(result: PhoneScanResult, token: string) {
    setTicket(token);
    setName(result.Items.find((x) => x.Ticket === token)?.Name ?? '');
  }
  async function search(device: string) {
    const id = ++seq.current;
    setNode(device);
    setScan(undefined);
    setTicket('');
    setName('');
    setError(undefined);
    setLoading(true);
    try {
      const result = await scanPhones(api, device);
      if (seq.current !== id) return;
      setScan(result);
      if (result.Items.length === 1) select(result, result.Items[0]!.Ticket);
    } catch {
      if (seq.current === id) setError('phoneScanError');
    } finally {
      if (seq.current === id) setLoading(false);
    }
  }
  useEffect(() => {
    if (nodes.length === 1) void search(nodes[0]!.Device);
    return () => {
      seq.current++;
    };
  }, [api, nodes.map((n) => n.Device).join('/')]);
  useEffect(() => {
    if (!scan || !scan.Items.length) return;
    const timer = window.setTimeout(
      () => {
        setTicket('');
        setScan(undefined);
        setError('phoneChanged');
      },
      Math.max(0, scan.ExpiresMs - Date.now()),
    );
    return () => clearTimeout(timer);
  }, [scan]);
  async function submit() {
    if (!selected || !scan || busy || !ticket || !name.trim()) return;
    setBusy(true);
    const request: PhoneSelection = { Device: node, Ticket: ticket, Name: name.trim() };
    try {
      const candidate = await registerPhone(api, request);
      close();
      await claim(candidate);
    } catch (e) {
      setTicket('');
      setScan(undefined);
      setError(
        e instanceof Failure && e.code === 'Phone.Duplicate'
          ? 'phoneDuplicate'
          : e instanceof Failure && e.code === 'Phone.Stale'
            ? 'phoneChanged'
            : 'phoneCheck',
      );
      await reload();
    } finally {
      setBusy(false);
    }
  }
  return (
    <form
      className="phone-enroll"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <div className="phone-enroll-head">
        <strong>{t('phoneSetup')}</strong>
        <button className="icon-button" type="button" aria-label={t('dismiss')} disabled={busy} onClick={close}>
          <Icon name="close" />
        </button>
      </div>
      {nodes.length === 0 ? (
        <div className="phone-scan-status">{t('phoneNoNodes')}</div>
      ) : (
        <>
          <div className="phone-pick">
            <Icon name="device" />
            <Select
              aria-label={t('phoneNode')}
              className="phone-node"
              disabled={busy}
              value={selected?.Device ?? ''}
              onChange={(e) => void search(e.target.value)}
            >
              <option value="" disabled>
                {t('phoneNode')}
              </option>
              {nodes.map((n) => (
                <option key={n.Device} value={n.Device}>
                  {n.Name}
                </option>
              ))}
            </Select>
            <button
              type="button"
              className="icon-button"
              title={t('phoneScan')}
              aria-label={t('phoneScan')}
              disabled={!selected || busy || loading}
              onClick={() => void search(node)}
            >
              <Icon name="refresh" />
            </button>
          </div>
          {loading ? (
            <div className="phone-scan-status" role="status">
              <Icon name="clock" />
              {t('phoneScanning')}
            </div>
          ) : error ? (
            <div className="phone-alert" role="alert">
              {t(error)}
            </div>
          ) : (
            selected &&
            scan &&
            (scan.Items.length === 0 ? (
              <div className="phone-scan-status" role="status">
                {t('phoneNoTargets')}
              </div>
            ) : (
              <div className="phone-targets">
                {scan.Items.map((entry) => (
                  <label key={entry.Ticket} className="phone-pick">
                    <input
                      type="radio"
                      name="target"
                      disabled={busy}
                      checked={ticket === entry.Ticket}
                      onChange={() => select(scan, entry.Ticket)}
                    />
                    <Icon name={entry.Kind === 'Usb' ? 'plug' : 'virtual'} />
                    <strong>{entry.Name}</strong>
                    <span>{entry.Kind === 'Usb' ? 'USB' : t('phoneEmulator')}</span>
                  </label>
                ))}
              </div>
            ))
          )}
          {selected && ticket && (
            <div className="phone-pick">
              <input
                aria-label={t('phoneName')}
                placeholder={t('phoneName')}
                required
                maxLength={80}
                disabled={busy}
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
              <button disabled={busy || !name.trim()} type="submit">
                {busy ? <Icon name="clock" /> : t('phoneClaim')}
              </button>
            </div>
          )}
        </>
      )}
    </form>
  );
}
