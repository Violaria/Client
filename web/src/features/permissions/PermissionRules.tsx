import { useCallback, useEffect, useRef, useState } from 'react';
import type { PermissionRuleView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import { permissionRules, removePermissionRule, ruleLabel } from './client.ts';

/** The rules by which the Host approves requests on its own, by Workspace. */
export function PermissionRules({ api, t, report }: { api: Api; t: Translate; report: (error: unknown) => void }) {
  const [items, setItems] = useState<PermissionRuleView[]>([]),
    [busy, setBusy] = useState(false);
  const current = useRef(api);
  const load = useCallback(
    async (change?: () => Promise<void>) => {
      setBusy(true);
      try {
        await change?.();
        const value = await permissionRules(api);
        if (current.current === api) setItems(value.items);
      } catch (error) {
        if (current.current === api) report(error);
      } finally {
        if (current.current === api) setBusy(false);
      }
    },
    [api],
  );
  useEffect(() => {
    current.current = api;
    setItems([]);
    void load();
  }, [api, load]);
  const workspaces = [...new Set(items.map((item) => item.workspaceId))];
  return (
    <main className="mcp">
      <section className="config-editor">
        <header className="editor-head">
          <div className="editor-title">
            <h1>{t('permissionRuleTitle')}</h1>
          </div>
          <div className="editor-actions">
            <button type="button" disabled={busy} onClick={() => void load()}>
              {t('refresh')}
            </button>
          </div>
        </header>
        {!busy && !items.length && <p className="muted">{t('permissionRuleEmpty')}</p>}
        <div className="rule-groups" aria-busy={busy}>
          {workspaces.map((workspace) => (
            <section key={workspace}>
              <h2>{workspace}</h2>
              <ul className="rule-list">
                {items
                  .filter((item) => item.workspaceId === workspace)
                  .map((item) => (
                    <li key={item.id}>
                      <div>
                        <code>{ruleLabel(item.rule, t)}</code>
                        <small>
                          {item.sessionId && (
                            <span className="tag">
                              {t('permissionRuleSession', { session: item.sessionId.slice(0, 8) })}
                            </span>
                          )}
                          {t('permissionRuleGrantedBy', {
                            who: item.createdBy,
                            time: formatDate(item.createdAtUnixMs),
                          })}
                        </small>
                      </div>
                      {api.holds('approvals:write') && (
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void load(() => removePermissionRule(api, item.id))}
                        >
                          {t('permissionRuleDelete')}
                        </button>
                      )}
                    </li>
                  ))}
              </ul>
            </section>
          ))}
        </div>
      </section>
    </main>
  );
}
