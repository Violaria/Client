import { useEffect, useMemo, useRef, useState } from 'react';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { conflicted } from '../../protocol.ts';
import type { GatewayCredentialStatus } from '@armillary/protocol';
import { CredentialWriter, send } from '../gateway/client.ts';
import { toast } from '../../app/Toast.tsx';

/** Credentials the Host keeps encrypted are named `managed:<name>`; other names come from the server configuration. */
const MANAGED = 'managed:';
/** Longest credential the Host accepts (`GatewayCredentialWrite`). */
const SECRET_LENGTH = 16384;

function operationId() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (v) => v.toString(16).padStart(2, '0')).join('');
}

/**
 * The API key of a backend instance. A key entered here is stored by the Host under the instance's name, and the
 * instance then refers to it; the key is never shown again.
 */
export function ApiKey({
  api,
  t,
  report,
  instance,
  secretRef,
  use,
  tile = false,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  /** The ID of the instance being edited. */
  instance: string;
  /** The reference the draft holds, if any. */
  secretRef: string | undefined;
  /** Shown as an indicator tile in a row of the page. */
  tile?: boolean;
  /** Makes the draft refer to `reference`. */
  use: (reference: string) => void;
}) {
  // A credential name takes letters, digits, dots, underscores and hyphens; an instance ID has an @ as well.
  const reference = secretRef || (instance ? `${MANAGED}${instance.replace(/[^A-Za-z0-9._-]/g, '.')}` : '');
  const managed = reference.startsWith(MANAGED);
  const writer = useMemo(() => new CredentialWriter(), [api, reference]);
  const [status, setStatus] = useState<GatewayCredentialStatus | null>(null),
    [editing, setEditing] = useState(false),
    [secret, setSecret] = useState(''),
    [operation, setOperation] = useState(operationId),
    [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  async function load() {
    if (!reference) return;
    const state = await send<GatewayCredentialStatus>(api, {
      operation: 'Credentials/Status',
      input: { SecretRef: reference },
    });
    if (mounted.current) setStatus(state);
  }
  useEffect(() => {
    setStatus(null);
    void load().catch(() => mounted.current && setStatus(null));
  }, [api, reference]);
  async function save() {
    if (writer.busy || !secret) return;
    const value = secret;
    setSecret('');
    setBusy(true);
    try {
      const result = await writer.write(
        api,
        { secretRef: reference, operationId: operation, expectedRevision: status?.Revision ?? 0 },
        value,
      );
      if (!mounted.current) return;
      setStatus(result.Status);
      setOperation(operationId());
      setEditing(false);
      if (secretRef !== reference) use(reference);
      toast(t('apiKeySaved'));
    } catch (error) {
      report(error);
      if (conflicted(error)) await load().catch(report);
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  const writable = supports(api, 'ManagedModelCredentials') && managed && status?.Writable !== false;
  const state = (
    <>
      {!reference ? (
        <span className="muted">{t('apiKeyNeedsId')}</span>
      ) : !managed ? (
        <span className="muted">{t('apiKeyFile', { Name: reference })}</span>
      ) : (
        status &&
        (status.Ready || secretRef ? (
          <span className={`tag ${status.Ready ? 'good' : 'wait'}`}>
            {t(status.Ready ? 'apiKeySet' : 'apiKeyMissing')}
          </span>
        ) : (
          // An instance that refers to no key, such as a local service, uses none.
          <span className="muted">{t('apiKeyNone')}</span>
        ))
      )}
      {reference && writable && status && !editing && (
        <button type="button" onClick={() => setEditing(true)}>
          {t(status?.Ready ? 'apiKeyChange' : 'apiKeyEnter')}
        </button>
      )}
    </>
  );
  const entry = (
    <>
      {editing && (
        <form
          className="api-key-form"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <input
            type="password"
            autoComplete="off"
            spellCheck={false}
            aria-label={t('apiKeyPrompt')}
            placeholder={t('apiKeyPrompt')}
            value={secret}
            onChange={(event) => setSecret(event.target.value)}
            maxLength={SECRET_LENGTH}
            disabled={busy}
            autoFocus
          />
          <button className="primary" disabled={busy || !secret}>
            {t('save')}
          </button>
          <button
            type="button"
            className="quiet"
            disabled={busy}
            onClick={() => {
              setSecret('');
              setEditing(false);
            }}
          >
            {t('apiKeyCancel')}
          </button>
        </form>
      )}
    </>
  );
  if (tile)
    return (
      <div className={`api-key-tile${editing ? ' editing' : ''}`}>
        <dt>{t('apiKey')}</dt>
        <dd className="api-key-row">{state}</dd>
        {entry}
      </div>
    );
  return (
    <section className="api-key" aria-label={t('apiKey')}>
      <div className="api-key-row">
        <strong>{t('apiKey')}</strong>
        {state}
      </div>
      {entry}
    </section>
  );
}
