import type { ModelSelectionSummary, RunView } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { useCandidates } from './useCandidates.ts';
import type { CandidateControllerProps } from './useCandidates.ts';
import { Vacant, Waiting } from '../../app/Placeholder.tsx';

export function Candidates({
  runs,
  active,
  t,
  ...controller
}: CandidateControllerProps & { runs: RunView[]; active: boolean; t: Translate }) {
  const {
    page,
    setPage,
    after,
    setAfter,
    attempt,
    setAttempt,
    detail,
    setDetail,
    pending,
    busy,
    opened,
    setOpened,
    load,
    inspect,
    mutate,
  } = useCandidates(controller);
  const { report } = controller;
  const scope = (s: ModelSelectionSummary) =>
    s.Owner.Kind === 'Run'
      ? s.Owner.RunId
      : s.Owner.Kind === 'Agent'
        ? `${s.Owner.AgentId} / ${s.Owner.ExecutionId}`
        : s.Owner.Kind === 'Workflow'
          ? `${s.Owner.JobId} / ${s.Owner.StepId}`
          : '';
  const canRecover = (s: ModelSelectionSummary) =>
    active && s.Owner.Kind === 'Run' && runs.at(-1)?.Id === s.Owner.RunId && runs.at(-1)?.State === 'Interrupted';
  const canChoose = (s: ModelSelectionSummary) =>
    active &&
    !s.CandidateId &&
    s.Policy.Kind === 'Manual' &&
    (s.Owner.Kind !== 'Run' ||
      runs.some((r) => s.Owner.Kind === 'Run' && r.Id === s.Owner.RunId && r.State === 'Running'));
  const waiting = page?.Items.some((s) => !s.CandidateId) ?? false;
  if (!page?.Items.length && !pending && !after && !attempt) return null;
  return (
    <section className="model-candidates" aria-label={t('candidates')}>
      <details open={opened || waiting || !!pending} onToggle={(e) => setOpened(e.currentTarget.open)}>
        <summary>
          {t('candidates')}
          {page ? ` · ${page.Items.length}` : ''}
        </summary>
        {pending && (
          <aside className="approval" role="status">
            <p>{t('candidatePending')}</p>
            <code>{pending.mutation.kind === 'choose' ? pending.mutation.attempt : pending.mutation.run}</code>
            <button disabled={busy} onClick={() => void mutate()}>
              {t('retrySubmission')}
            </button>
          </aside>
        )}
        <div className="actions">
          <button disabled={busy} onClick={() => void Promise.all([load(), inspect()]).catch(report)}>
            {t('refresh')}
          </button>
          {after > 0 && (
            <button
              disabled={busy}
              onClick={() => {
                setPage(null);
                setAfter(0);
              }}
            >
              {t('candidateFirstPage')}
            </button>
          )}
          {page?.NextSequence !== undefined && (
            <button
              disabled={busy}
              onClick={() => {
                setAfter(page.NextSequence!);
                setPage(null);
              }}
            >
              {t('gatewayNext')}
            </button>
          )}
        </div>
        {!page ? (
          <Waiting t={t} />
        ) : !page.Items.length ? (
          <Vacant icon="branch" label={t('candidateEmpty')} />
        ) : (
          page.Items.map((s) => (
            <article key={s.AttemptId} data-candidate-attempt={s.AttemptId}>
              <code>{s.AttemptId}</code>
              <p>
                {t('candidateOwner')}: <code>{scope(s)}</code>
              </p>
              <p>
                {s.CandidateId ? t('candidateSelected', { Id: s.CandidateId }) : t('candidateUnselected')} ·{' '}
                {t(
                  s.Policy.Kind === 'Manual'
                    ? 'candidatePolicyManual'
                    : s.Policy.Kind === 'Index'
                      ? 'candidatePolicyIndex'
                      : 'candidatePolicyModel',
                )}
              </p>
              <button
                disabled={busy}
                onClick={() => {
                  if (attempt === s.AttemptId) void inspect().catch(report);
                  else {
                    setDetail(null);
                    setAttempt(s.AttemptId);
                  }
                }}
              >
                {t('candidateShow')}
              </button>
              {canRecover(s) && s.Owner.Kind === 'Run' && (
                <button
                  disabled={busy || !!pending}
                  onClick={() =>
                    void mutate({
                      kind: 'recover',
                      run: s.Owner.Kind === 'Run' ? s.Owner.RunId : '',
                      request: { AttemptId: s.AttemptId, ResultDigest: s.ResultDigest },
                    })
                  }
                >
                  {t('candidateRecover')}
                </button>
              )}
            </article>
          ))
        )}
        {attempt && !detail && <Waiting t={t} />}
        {detail && (
          <section aria-label={t('candidateShow')}>
            <h3>{t('candidateShow')}</h3>
            <code>{detail.Selection.AttemptId}</code>
            <details>
              <summary>{t('candidateDigest')}</summary>
              <code>{detail.Selection.ResultDigest}</code>
            </details>
            {detail.Candidates.map((c) => (
              <article key={c.Id} data-candidate-id={c.Id}>
                <h4>
                  {c.Id} · {c.Index}
                  {detail.Selection.CandidateId === c.Id ? ` · ${t('candidateSelected', { Id: c.Id })}` : ''}
                </h4>
                {c.Blocks.map((b, i) =>
                  b.Kind === 'Text' ? (
                    <pre key={i}>{b.Text}</pre>
                  ) : (
                    <details key={i}>
                      <summary>{t(b.Kind === 'Reasoning' ? 'reasoning' : 'toolArguments')}</summary>
                      <pre>{b.Kind === 'Reasoning' ? b.Text : JSON.stringify(b, null, 2)}</pre>
                    </details>
                  ),
                )}
                {canChoose(detail.Selection) && (
                  <button
                    disabled={busy || !!pending}
                    onClick={() =>
                      void mutate({
                        kind: 'choose',
                        attempt: detail.Selection.AttemptId,
                        request: { CandidateId: c.Id, ResultDigest: detail.Selection.ResultDigest },
                      })
                    }
                  >
                    {t('candidateChoose')}
                  </button>
                )}
              </article>
            ))}
          </section>
        )}
      </details>
    </section>
  );
}
