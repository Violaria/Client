import { Icon } from '../../app/Menu.tsx';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { SessionHistoryPage } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { branchHistory, history } from './client.ts';
import { randomId } from '../../id.ts';

export function History({
  api,
  session,
  t,
  report,
  open,
}: {
  api: Api;
  session: string;
  t: Translate;
  report: (error: unknown) => void;
  open: (session: string) => void;
}) {
  const [text, setText] = useState('');
  const [query, setQuery] = useState('');
  const [page, setPage] = useState<SessionHistoryPage>();
  const [busy, setBusy] = useState(false);
  const branches = useRef(new Map<string, string>());
  const request = useRef<AbortController | undefined>(undefined);
  const load = useCallback(
    async (search: string, before?: string) => {
      request.current?.abort();
      const controller = new AbortController();
      request.current = controller;
      setBusy(true);
      try {
        const result = await history(api, session, search, before, controller.signal);
        if (controller.signal.aborted) return;
        setQuery(search);
        setPage(result);
      } catch (error) {
        if (!controller.signal.aborted) report(error);
      } finally {
        if (!controller.signal.aborted) setBusy(false);
      }
    },
    [api, session, report],
  );
  useEffect(() => {
    void load('');
    return () => request.current?.abort();
  }, [load]);
  async function fork(message: string) {
    if (busy) return;
    const key = branches.current.get(message) ?? randomId();
    branches.current.set(message, key);
    setBusy(true);
    try {
      open(await branchHistory(api, session, message, key));
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  function role(value: string) {
    if (value === 'User') return t('roleUser');
    if (value === 'Assistant') return t('roleAssistant');
    if (value === 'Tool') return t('roleTool');
    return value;
  }
  return (
    <section className="session-history">
      <form
        className="history-search"
        onSubmit={(event) => {
          event.preventDefault();
          void load(text.trim());
        }}
      >
        <Icon name="search" />
        <input
          type="search"
          value={text}
          maxLength={256}
          placeholder={t('historyFind')}
          aria-label={t('historyText')}
          onChange={(event) => {
            setText(event.target.value);
            // Clearing the field shows every message again.
            if (!event.target.value && query) void load('');
          }}
        />
      </form>
      {busy && !page && (
        <p className="late" role="status">
          {t('loading')}
        </p>
      )}
      {page && (
        <>
          {page.Items.length === 0 && <p className="inspector-empty">{t('historyEmpty')}</p>}
          <ol>
            {page.Items.map((item) => (
              <li key={item.MessageId} data-role={item.Role}>
                <div className="part-head">
                  <small>{role(item.Role)}</small>
                  {supports(api, 'SessionBranch') && api.holds('Sessions:Write') && (
                    <button
                      type="button"
                      className="icon-button"
                      disabled={busy}
                      aria-label={t('historyBranch')}
                      title={t('historyBranch')}
                      onClick={() => void fork(item.MessageId)}
                    >
                      <Icon name="branch" />
                    </button>
                  )}
                </div>
                {item.Preview && (
                  <p>
                    {item.Preview}
                    {item.Truncated && ' …'}
                  </p>
                )}
              </li>
            ))}
          </ol>
          {page.Before && (
            <div className="info-more">
              <button disabled={busy} onClick={() => void load(query, page.Before)}>
                {t('historyOlder')}
              </button>
            </div>
          )}
        </>
      )}
    </section>
  );
}
