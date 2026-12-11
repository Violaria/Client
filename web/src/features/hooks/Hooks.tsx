import { useCallback, useEffect, useRef, useState } from 'react';
import type { HookNotice, HookView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { hooks } from './client.ts';

const events = {
  PreToolUse: 'hookPreToolUse',
  PostToolUse: 'hookPostToolUse',
  Stop: 'hookStop',
  SessionStart: 'hookSessionStart',
  SessionPause: 'hookSessionPause',
  SessionResume: 'hookSessionResume',
  SessionClose: 'hookSessionClose',
} as const;

/** The hook that asked for an approval and its message. */
export function HookRequest({ notice, t }: { notice: HookNotice | undefined; t: Translate }) {
  return notice ? <p>{t('hookNotice', { Hook: notice.Hook, Message: notice.Message })}</p> : null;
}

export function Hooks({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const [items, setItems] = useState<HookView[]>([]),
    [busy, setBusy] = useState(false);
  const current = useRef(api);
  const load = useCallback(async () => {
    setBusy(true);
    try {
      const value = await hooks(api);
      if (current.current === api) setItems(value.Items);
    } catch (error) {
      if (current.current === api) report(error);
    } finally {
      if (current.current === api) setBusy(false);
    }
  }, [api]);
  useEffect(() => {
    current.current = api;
    setItems([]);
    void load();
  }, [api, load]);
  return (
    <main className="mcp">
      <section className="config-editor">
        <header className="editor-head">
          <div className="editor-title">
            <h1>{t('hookTitle')}</h1>
          </div>
          <div className="editor-actions">
            <button type="button" disabled={busy} onClick={() => void load()}>
              {t('refresh')}
            </button>
          </div>
        </header>
        {!busy && !items.length && <p className="muted">{t('hookEmpty')}</p>}
        <div className="mcp-grid" aria-busy={busy}>
          {items.map((item) => (
            <article className="mcp-card" key={item.Hook}>
              <header>
                <span className="mcp-mark" aria-hidden="true">
                  {item.Plugin.charAt(0).toUpperCase()}
                </span>
                <h2>{item.Hook}</h2>
                {item.ReadsWorkspace && <span className="tag">{t('hookReads')}</span>}
                <span className="tag">{t(events[item.Event])}</span>
              </header>
              <dl className="mcp-facts">
                <div>
                  <dt>{t('columnVersion')}</dt>
                  <dd>{item.Version}</dd>
                </div>
                <div>
                  <dt>{t('commandTimeout')}</dt>
                  <dd>{item.TimeoutSeconds}</dd>
                </div>
                <div>
                  <dt>{t('workspace')}</dt>
                  <dd>{item.Workspaces.join(', ')}</dd>
                </div>
              </dl>
              {(item.Event === 'PreToolUse' || item.Event === 'PostToolUse') && (
                <div className="mcp-local-tools">
                  <h3>{t('hookTools')}</h3>
                  <ul className="chips">
                    {(item.Tools ?? [t('hookAllTools')]).map((tool) => (
                      <li key={tool} className="chip">
                        {item.Tools ? <code>{tool}</code> : tool}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </article>
          ))}
        </div>
      </section>
    </main>
  );
}
