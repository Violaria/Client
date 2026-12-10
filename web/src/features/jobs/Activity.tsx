import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import type { ToolResult, ToolDefinition } from '@armillary/protocol';
import { stateText, type Translate } from '../../l10n.ts';
import { ToolPreviewView, ToolReceiptView } from '../conversation/ToolEffect.tsx';
import { grants } from '../permissions/client.ts';
import { Approval } from '../conversation/Views.tsx';
import { useActivity } from './useActivity.ts';
export function Activity({
  api,
  session,
  job,
  path,
  canReconcile,
  tools,
  t,
  report,
}: {
  api: Api;
  session: string;
  job: string;
  path: string;
  canReconcile: boolean;
  tools: readonly ToolDefinition[];
  t: Translate;
  report: (error: unknown) => void;
}) {
  const c = useActivity(api, session, job, path, report);
  return (
    <section className="workflow-activity" aria-label={`${t('workflowActivity')} ${path}`}>
      <button aria-expanded={c.open} onClick={c.toggle}>
        {t('workflowActivity')}
      </button>
      {c.open && (
        <>
          <div className="actions">
            <button disabled={c.busy} onClick={c.latest}>
              {t('refresh')}
            </button>
            <button disabled={c.busy || !c.page || c.page.complete} onClick={c.next}>
              {t('jobMore')}
            </button>
          </div>
          {!c.page ? (
            <p>{t('loading')}</p>
          ) : (
            <>
              <p>
                {t('jobOutputCursor')}: <code>{c.page.nextCursor}</code>
              </p>
              {c.page.items.map((item) => {
                const result = item.kind === 'tool' ? (item.result as ToolResult | undefined) : undefined;
                const input = c.draft(item.sequence);
                return (
                  <details key={item.sequence}>
                    <summary>
                      {item.sequence} · {t(item.kind === 'model' ? 'activityModel' : 'activityTool')} ·{' '}
                      {stateText(t, item.state)}
                    </summary>
                    <p>
                      {t('workflowAttempt')}: {item.attempt}
                    </p>
                    {item.reservedTokens !== undefined && (
                      <p>
                        {t('activityReserved')}: {item.reservedTokens} · {t('activityUsed')}: {item.outputTokens ?? '—'}
                      </p>
                    )}
                    {item.approval?.status === 'pending' ? (
                      <Approval
                        approval={item.approval}
                        tools={tools}
                        t={t}
                        remember={grants(api)}
                        decide={(decision, scope) => c.decide(item.approval!, decision, scope)}
                      />
                    ) : (
                      item.preview && <ToolPreviewView preview={item.preview} t={t} />
                    )}
                    <h5>{t('workflowInput')}</h5>
                    <pre>{JSON.stringify(item.request, null, 2)}</pre>
                    <h5>{t('workflowOutput')}</h5>
                    {result?.receipt ? (
                      <ToolReceiptView
                        receipt={result.receipt}
                        content={result.content}
                        t={t}
                        api={api}
                        session={session}
                        report={report}
                      />
                    ) : (
                      <pre>{JSON.stringify(item.result ?? null, null, 2)}</pre>
                    )}
                    {item.reconciliationNote && (
                      <p>
                        {t('jobReconcileNote')}: {item.reconciliationNote}
                      </p>
                    )}
                    {item.reconciliationRequired && <p>{t('workflowReconcileHint')}</p>}
                    {canReconcile && item.reconciliationRequired && supports(api, 'workflowEffects') && (
                      <form
                        onSubmit={(e) => {
                          e.preventDefault();
                          void c.reconcile(item);
                        }}
                      >
                        <label>
                          {t('jobReconcileNote')}
                          <textarea
                            required
                            maxLength={4096}
                            value={input.note}
                            onChange={(e) => c.edit(item.sequence, 'note', e.target.value)}
                          />
                        </label>
                        <label>
                          {t('workflowReconcileResult')}
                          <textarea
                            required
                            value={input.result}
                            onChange={(e) => c.edit(item.sequence, 'result', e.target.value)}
                          />
                        </label>
                        <button disabled={c.busy || !input.note.trim() || !input.result.trim()}>
                          {t('workflowReconcile')}
                        </button>
                      </form>
                    )}
                  </details>
                );
              })}
            </>
          )}
        </>
      )}
    </section>
  );
}
