import { Icon } from '../../app/Menu.tsx';
import { useEffect, useRef, useState } from 'react';
import type { McpConnectionView, McpDiscovery } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { connections, discover } from './client.ts';
import { Vacant } from '../../app/Placeholder.tsx';
export function Mcp({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const [items, setItems] = useState<McpConnectionView[]>([]),
    [result, setResult] = useState<McpDiscovery | null>(null),
    [busy, setBusy] = useState(false);
  const mounted = useRef(true),
    working = useRef(false);
  async function load(id?: string) {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setResult(null);
    try {
      if (id) {
        const value = await discover(api, id);
        if (mounted.current) setResult(value);
      }
      const value = await connections(api);
      if (mounted.current) setItems(value.Items);
    } catch (error) {
      if (mounted.current) report(error);
    } finally {
      working.current = false;
      if (mounted.current) setBusy(false);
    }
  }
  useEffect(() => {
    mounted.current = true;
    void load();
    return () => {
      mounted.current = false;
    };
  }, [api]);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (result && !dialog.current?.open) dialog.current?.showModal();
  }, [result]);
  const tone = (state: string) => (state === 'Connected' ? 'good' : state === 'Unavailable' ? 'bad' : '');
  return (
    <main className="mcp">
      <section className="config-editor">
        <header className="editor-head">
          <div className="editor-title">
            <h1>{t('mcpTitle')}</h1>
          </div>
          <div className="editor-actions">
            <button
              type="button"
              className="icon-button"
              aria-label={t('refresh')}
              title={t('refresh')}
              aria-busy={busy}
              disabled={busy}
              onClick={() => void load()}
            >
              <Icon name="refresh" />
            </button>
          </div>
        </header>
        {!busy && !items.length && <Vacant icon="plug" label={t('mcpEmpty')} />}
        <div className="mcp-grid" aria-busy={busy}>
          {items.map((item) => (
            <article className="mcp-card" key={item.Id}>
              <header>
                <span className="mcp-mark" aria-hidden="true">
                  {item.Id.charAt(0).toUpperCase()}
                </span>
                <h2>{item.Id}</h2>
                <span className={`tag ${tone(item.State)}`}>
                  {t(
                    item.State === 'Connected'
                      ? 'mcpConnected'
                      : item.State === 'Unavailable'
                        ? 'mcpUnavailable'
                        : 'mcpIdle',
                  )}
                </span>
              </header>
              <dl className="mcp-facts">
                <div>
                  <dt>{t('mcpTransport')}</dt>
                  <dd>{item.Transport}</dd>
                </div>
                <div>
                  <dt>{t('mcpRevision')}</dt>
                  <dd>{item.ProtocolVersion}</dd>
                </div>
                <div>
                  <dt>{t('commandTimeout')}</dt>
                  <dd>{item.TimeoutSeconds}</dd>
                </div>
                <div>
                  <dt>{t('mcpCapacity')}</dt>
                  <dd>
                    {item.ActiveConnections} / {item.MaxConnections}
                  </dd>
                </div>
                <div>
                  <dt>{t('workspace')}</dt>
                  <dd>{item.Workspaces.join(', ')}</dd>
                </div>
              </dl>
              <div className="mcp-local-tools">
                <h3>{t('mcpTools')}</h3>
                {item.Tools.length ? (
                  <ul className="chips">
                    {item.Tools.map((tool) => (
                      <li key={tool} className="chip">
                        <code>{tool}</code>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="muted">—</p>
                )}
              </div>
              <footer>
                <button type="button" disabled={busy} onClick={() => void load(item.Id)}>
                  {t('mcpProbe')}
                </button>
              </footer>
            </article>
          ))}
        </div>
      </section>
      <dialog ref={dialog} className="mcp-dialog" onClose={() => setResult(null)}>
        {result && (
          <>
            <header>
              <div>
                <h2>{t('mcpDiscoveryTitle', { Server: result.ServerId })}</h2>
                <small>
                  {result.ServerInfo ? `${result.ServerInfo.Name} · ${result.ServerInfo.Version} · ` : ''}MCP{' '}
                  {result.ProtocolVersion}
                </small>
              </div>
              <button
                type="button"
                className="dialog-close"
                aria-label={t('dismiss')}
                title={t('dismiss')}
                onClick={() => dialog.current?.close()}
              >
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <path d="M4 4l8 8M12 4l-8 8" />
                </svg>
              </button>
            </header>
            <ul className="mcp-remote">
              {result.Tools.map((tool) => {
                const descriptor = tool.Descriptor as {
                  Description?: string;
                  InputSchema?: unknown;
                  OutputSchema?: unknown;
                };
                return (
                  <li key={tool.Name}>
                    <div className="mcp-remote-head">
                      <code>{tool.Name}</code>
                      {descriptor.Description && <p>{descriptor.Description}</p>}
                    </div>
                    <details>
                      <summary>{t('mcpDescriptor')}</summary>
                      <div className="schema-pair">
                        <div>
                          <span>{t('fieldInputSchema')}</span>
                          <pre>{JSON.stringify(descriptor.InputSchema ?? {}, null, 2)}</pre>
                        </div>
                        <div>
                          <span>{t('fieldOutputSchema')}</span>
                          <pre>{JSON.stringify(descriptor.OutputSchema ?? {}, null, 2)}</pre>
                        </div>
                      </div>
                      <small className="digest" title={tool.Digest}>
                        {tool.Digest}
                      </small>
                    </details>
                  </li>
                );
              })}
            </ul>
          </>
        )}
      </dialog>
    </main>
  );
}
