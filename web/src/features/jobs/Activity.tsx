import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import type { ToolResult, ToolDefinition } from '@armillary/protocol';
import { stateText, type Translate } from '../../l10n.ts';
import { ToolPreviewView, ToolReceiptView } from '../conversation/ToolEffect.tsx';
import { grants } from '../permissions/client.ts';
import { Approval } from '../conversation/Views.tsx';
import { useActivity } from './useActivity.ts';
import { Waiting } from '../../app/Placeholder.tsx';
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
            <button disabled={c.busy || !c.page || c.page.Complete} onClick={c.next}>
              {t('jobMore')}
            </button>
          </div>
          {!c.page ? (
            <Waiting t={t} />
          ) : (
            <>
              <p>
                {t('jobOutputCursor')}: <code>{c.page.NextCursor}</code>
              </p>
              {c.page.Items.map((item) => {
                const result = item.Kind === 'Tool' ? (item.Result as ToolResult | undefined) : undefined;
                const input = c.draft(item.Sequence);
                return (
                  <details key={item.Sequence}>
                    <summary>
                      {item.Sequence} · {t(item.Kind === 'Model' ? 'activityModel' : 'activityTool')} ·{' '}
                      {stateText(t, item.State)}
                    </summary>
                    <p>
                      {t('workflowAttempt')}: {item.Attempt}
                    </p>
                    {item.ReservedTokens !== undefined && (
                      <p>
                        {t('activityReserved')}: {item.ReservedTokens} · {t('activityUsed')}: {item.OutputTokens ?? '—'}
                      </p>
                    )}
                    {item.Approval?.Status === 'Pending' ? (
                      <Approval
                        approval={item.Approval}
                        tools={tools}
                        t={t}
                        remember={grants(api)}
                        decide={(decision, scope) => c.decide(item.Approval!, decision, scope)}
                      />
                    ) : (
                      item.Preview && <ToolPreviewView preview={item.Preview} t={t} />
                    )}
                    <h5>{t('workflowInput')}</h5>
                    <pre>{JSON.stringify(item.Request, null, 2)}</pre>
                    <h5>{t('workflowOutput')}</h5>
                    {result?.Receipt ? (
                      <ToolReceiptView
                        receipt={result.Receipt}
                        content={result.Content}
                        t={t}
                        api={api}
                        session={session}
                        report={report}
                      />
                    ) : (
                      <pre>{JSON.stringify(item.Result ?? null, null, 2)}</pre>
                    )}
                    {item.ReconciliationNote && (
                      <p>
                        {t('jobReconcileNote')}: {item.ReconciliationNote}
                      </p>
                    )}
                    {item.ReconciliationRequired && <p>{t('workflowReconcileHint')}</p>}
                    {canReconcile && item.ReconciliationRequired && supports(api, 'WorkflowEffects') && (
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
                            onChange={(e) => c.edit(item.Sequence, 'note', e.target.value)}
                          />
                        </label>
                        <label>
                          {t('workflowReconcileResult')}
                          <textarea
                            required
                            value={input.result}
                            onChange={(e) => c.edit(item.Sequence, 'result', e.target.value)}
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
