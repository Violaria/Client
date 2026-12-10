import { CodeEditor } from '../../app/CodeEditor.tsx';
import { stateText } from '../../l10n.ts';
import { transientDelivery } from './client.ts';
import { useFederation } from './useFederation.ts';
import type { FederationProps } from './useFederation.ts';
export function Federation(props: FederationProps) {
  const { t, report, disabled } = props;
  const {
    grants,
    identity,
    definition,
    setDefinition,
    packet,
    setPacket,
    outgoing,
    setOutgoing,
    accepted,
    setAccepted,
    input,
    setInput,
    refresh,
    create,
    receive,
    exportPacket,
    revoke,
    run,
  } = useFederation(props);
  return (
    <div className="memory-federation">
      <p className="muted">{t('sourceMemoryDurable')}</p>
      <p className="muted">{t('sourceMemoryTransient')}</p>
      <button disabled={disabled} onClick={() => void refresh().catch(report)}>
        {t('refresh')}
      </button>
      {identity && (
        <details>
          <summary>{t('sourceMemoryIdentity')}</summary>
          <pre>{JSON.stringify(identity, null, 2)}</pre>
        </details>
      )}
      <label>
        {t('sourceMemoryGrantCreate')}
        <CodeEditor value={definition} onChange={setDefinition} disabled={disabled} rows={8} t={t} />
      </label>
      <button disabled={disabled} onClick={() => void create()}>
        {t('sourceMemoryGrantCreate')}
      </button>
      {grants?.items.map((g) => (
        <details key={g.id}>
          <summary>
            {g.id} · {stateText(t, g.state)} · {g.definition.mode}
          </summary>
          <p>
            {g.definition.peer.authority} / {g.definition.peer.keyId}
          </p>
          <p>
            {t('sourceMemoryLease')}:{' '}
            {new Date(g.latestReceipt?.expiresAtUnixMs ?? g.definition.expiresAtUnixMs).toISOString()}
          </p>
          <pre>{JSON.stringify(g, null, 2)}</pre>
          {g.definition.kind === 'receive' &&
            g.definition.mode === 'transient' &&
            g.state === 'ready' &&
            g.definition.sessionId &&
            g.definition.submissionKey && (
              <button disabled={disabled} onClick={() => setAccepted(transientDelivery(g.definition))}>
                {t('sourceMemorySubmit')}
              </button>
            )}
          {g.definition.kind === 'export' && (
            <button disabled={disabled} onClick={() => void exportPacket(g.id)}>
              {t('sourceMemoryExport')}
            </button>
          )}
          {g.state !== 'revoked' && (
            <button disabled={disabled} onClick={() => void revoke(g.id, g.revision)}>
              {t('sourceMemoryGrantRevoke')}
            </button>
          )}
        </details>
      ))}
      {outgoing && (
        <label>
          {t('sourceMemoryPacket')}
          <textarea value={outgoing} readOnly spellCheck={false} />
          <button onClick={() => setOutgoing('')}>{t('dismiss')}</button>
        </label>
      )}
      <label>
        {t('sourceMemoryPacket')}
        <CodeEditor value={packet} onChange={setPacket} disabled={disabled} rows={6} t={t} />
      </label>
      <button disabled={disabled || !packet.trim()} onClick={() => void receive()}>
        {t('sourceMemoryReceive')}
      </button>
      {accepted && (
        <section>
          <code>
            {accepted.session} / {accepted.key}
          </code>
          <label>
            {t('message')}
            <textarea value={input} onChange={(e) => setInput(e.target.value)} disabled={disabled} />
          </label>
          <button disabled={disabled || !input.trim()} onClick={() => void run()}>
            {t('sourceMemorySubmit')}
          </button>
        </section>
      )}
    </div>
  );
}
