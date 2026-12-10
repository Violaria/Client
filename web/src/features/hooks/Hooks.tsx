import { useCallback, useEffect, useRef, useState } from 'react';
import type { HookNotice, HookView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { hooks } from './client.ts';

const events = {
  preToolUse: 'hookPreToolUse',
  postToolUse: 'hookPostToolUse',
  stop: 'hookStop',
  sessionStart: 'hookSessionStart',
  sessionPause: 'hookSessionPause',
  sessionResume: 'hookSessionResume',
  sessionClose: 'hookSessionClose',
} as const;

/** The hook that asked for an approval and its message. */
export function HookRequest({ notice, t }: { notice: HookNotice | undefined; t: Translate }) {
  return notice ? <p>{t('hookNotice', { hook: notice.hook, message: notice.message })}</p> : null;
}

export function Hooks({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const [items, setItems] = useState<HookView[]>([]),
    [busy, setBusy] = useState(false);
  const current = useRef(api);
  const load = useCallback(async () => {
    setBusy(true);
    try {
      const value = await hooks(api);
      if (current.current === api) setItems(value.items);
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
            <article className="mcp-card" key={item.hook}>
              <header>
                <span className="mcp-mark" aria-hidden="true">
                  {item.plugin.charAt(0).toUpperCase()}
                </span>
                <h2>{item.hook}</h2>
                {item.readsWorkspace && <span className="tag">{t('hookReads')}</span>}
                <span className="tag">{t(events[item.event])}</span>
              </header>
              <dl className="mcp-facts">
                <div>
                  <dt>{t('columnVersion')}</dt>
                  <dd>{item.version}</dd>
                </div>
                <div>
                  <dt>{t('commandTimeout')}</dt>
                  <dd>{item.timeoutSeconds}</dd>
                </div>
                <div>
                  <dt>{t('workspace')}</dt>
                  <dd>{item.workspaces.join(', ')}</dd>
                </div>
              </dl>
              {(item.event === 'preToolUse' || item.event === 'postToolUse') && (
                <div className="mcp-local-tools">
                  <h3>{t('hookTools')}</h3>
                  <ul className="chips">
                    {(item.tools ?? [t('hookAllTools')]).map((tool) => (
                      <li key={tool} className="chip">
                        {item.tools ? <code>{tool}</code> : tool}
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
