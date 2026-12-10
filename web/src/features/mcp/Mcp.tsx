import { useEffect, useRef, useState } from 'react';
import type { McpConnectionView, McpDiscovery } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { connections, discover } from './client.ts';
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
      if (mounted.current) setItems(value.items);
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
  const tone = (state: string) => (state === 'connected' ? 'good' : state === 'unavailable' ? 'bad' : '');
  return (
    <main className="mcp">
      <section className="config-editor">
        <header className="editor-head">
          <div className="editor-title">
            <h1>{t('mcpTitle')}</h1>
          </div>
          <div className="editor-actions">
            <button type="button" disabled={busy} onClick={() => void load()}>
              {t('refresh')}
            </button>
          </div>
        </header>
        {!busy && !items.length && <p className="muted">{t('mcpEmpty')}</p>}
        <div className="mcp-grid" aria-busy={busy}>
          {items.map((item) => (
            <article className="mcp-card" key={item.id}>
              <header>
                <span className="mcp-mark" aria-hidden="true">
                  {item.id.charAt(0).toUpperCase()}
                </span>
                <h2>{item.id}</h2>
                <span className={`tag ${tone(item.state)}`}>
                  {t(
                    item.state === 'connected'
                      ? 'mcpConnected'
                      : item.state === 'unavailable'
                        ? 'mcpUnavailable'
                        : 'mcpIdle',
                  )}
                </span>
              </header>
              <dl className="mcp-facts">
                <div>
                  <dt>{t('mcpTransport')}</dt>
                  <dd>{item.transport}</dd>
                </div>
                <div>
                  <dt>{t('mcpRevision')}</dt>
                  <dd>{item.protocolVersion}</dd>
                </div>
                <div>
                  <dt>{t('commandTimeout')}</dt>
                  <dd>{item.timeoutSeconds}</dd>
                </div>
                <div>
                  <dt>{t('mcpCapacity')}</dt>
                  <dd>
                    {item.activeConnections} / {item.maxConnections}
                  </dd>
                </div>
                <div>
                  <dt>{t('workspace')}</dt>
                  <dd>{item.workspaces.join(', ')}</dd>
                </div>
              </dl>
              <div className="mcp-local-tools">
                <h3>{t('mcpTools')}</h3>
                {item.tools.length ? (
                  <ul className="chips">
                    {item.tools.map((tool) => (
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
                <button type="button" disabled={busy} onClick={() => void load(item.id)}>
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
                <h2>{t('mcpDiscoveryTitle', { server: result.serverId })}</h2>
                <small>
                  {result.serverInfo ? `${result.serverInfo.name} · ${result.serverInfo.version} · ` : ''}MCP{' '}
                  {result.protocolVersion}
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
              {result.tools.map((tool) => {
                const descriptor = tool.descriptor as {
                  description?: string;
                  inputSchema?: unknown;
                  outputSchema?: unknown;
                };
                return (
                  <li key={tool.name}>
                    <div className="mcp-remote-head">
                      <code>{tool.name}</code>
                      {descriptor.description && <p>{descriptor.description}</p>}
                    </div>
                    <details>
                      <summary>{t('mcpDescriptor')}</summary>
                      <div className="schema-pair">
                        <div>
                          <span>{t('fieldInputSchema')}</span>
                          <pre>{JSON.stringify(descriptor.inputSchema ?? {}, null, 2)}</pre>
                        </div>
                        <div>
                          <span>{t('fieldOutputSchema')}</span>
                          <pre>{JSON.stringify(descriptor.outputSchema ?? {}, null, 2)}</pre>
                        </div>
                      </div>
                      <small className="digest" title={tool.digest}>
                        {tool.digest}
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
