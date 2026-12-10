import type { ModelSelectionSummary, RunView } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { useCandidates } from './useCandidates.ts';
import type { CandidateControllerProps } from './useCandidates.ts';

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
    s.owner.kind === 'run'
      ? s.owner.runId
      : s.owner.kind === 'agent'
        ? `${s.owner.agentId} / ${s.owner.executionId}`
        : s.owner.kind === 'workflow'
          ? `${s.owner.jobId} / ${s.owner.stepId}`
          : '';
  const canRecover = (s: ModelSelectionSummary) =>
    active && s.owner.kind === 'run' && runs.at(-1)?.id === s.owner.runId && runs.at(-1)?.state === 'interrupted';
  const canChoose = (s: ModelSelectionSummary) =>
    active &&
    !s.candidateId &&
    s.policy.kind === 'manual' &&
    (s.owner.kind !== 'run' ||
      runs.some((r) => s.owner.kind === 'run' && r.id === s.owner.runId && r.state === 'running'));
  const waiting = page?.items.some((s) => !s.candidateId) ?? false;
  if (page && !page.items.length && !pending && !after && !attempt) return null;
  return (
    <section className="model-candidates" aria-label={t('candidates')}>
      <details open={opened || waiting || !!pending} onToggle={(e) => setOpened(e.currentTarget.open)}>
        <summary>
          {t('candidates')}
          {page ? ` · ${page.items.length}` : ''}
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
          {page?.nextSequence !== undefined && (
            <button
              disabled={busy}
              onClick={() => {
                setAfter(page.nextSequence!);
                setPage(null);
              }}
            >
              {t('gatewayNext')}
            </button>
          )}
        </div>
        {!page ? (
          <p>{t('loading')}</p>
        ) : !page.items.length ? (
          <p>{t('candidateEmpty')}</p>
        ) : (
          page.items.map((s) => (
            <article key={s.attemptId} data-candidate-attempt={s.attemptId}>
              <code>{s.attemptId}</code>
              <p>
                {t('candidateOwner')}: <code>{scope(s)}</code>
              </p>
              <p>
                {s.candidateId ? t('candidateSelected', { id: s.candidateId }) : t('candidateUnselected')} ·{' '}
                {t(
                  s.policy.kind === 'manual'
                    ? 'candidatePolicyManual'
                    : s.policy.kind === 'index'
                      ? 'candidatePolicyIndex'
                      : 'candidatePolicyModel',
                )}
              </p>
              <button
                disabled={busy}
                onClick={() => {
                  if (attempt === s.attemptId) void inspect().catch(report);
                  else {
                    setDetail(null);
                    setAttempt(s.attemptId);
                  }
                }}
              >
                {t('candidateShow')}
              </button>
              {canRecover(s) && s.owner.kind === 'run' && (
                <button
                  disabled={busy || !!pending}
                  onClick={() =>
                    void mutate({
                      kind: 'recover',
                      run: s.owner.kind === 'run' ? s.owner.runId : '',
                      request: { attemptId: s.attemptId, resultDigest: s.resultDigest },
                    })
                  }
                >
                  {t('candidateRecover')}
                </button>
              )}
            </article>
          ))
        )}
        {attempt && !detail && <p>{t('loading')}</p>}
        {detail && (
          <section aria-label={t('candidateShow')}>
            <h3>{t('candidateShow')}</h3>
            <code>{detail.selection.attemptId}</code>
            <details>
              <summary>{t('candidateDigest')}</summary>
              <code>{detail.selection.resultDigest}</code>
            </details>
            {detail.candidates.map((c) => (
              <article key={c.id} data-candidate-id={c.id}>
                <h4>
                  {c.id} · {c.index}
                  {detail.selection.candidateId === c.id ? ` · ${t('candidateSelected', { id: c.id })}` : ''}
                </h4>
                {c.blocks.map((b, i) =>
                  b.kind === 'text' ? (
                    <pre key={i}>{b.text}</pre>
                  ) : (
                    <details key={i}>
                      <summary>{t(b.kind === 'reasoning' ? 'reasoning' : 'toolArguments')}</summary>
                      <pre>{b.kind === 'reasoning' ? b.text : JSON.stringify(b, null, 2)}</pre>
                    </details>
                  ),
                )}
                {canChoose(detail.selection) && (
                  <button
                    disabled={busy || !!pending}
                    onClick={() =>
                      void mutate({
                        kind: 'choose',
                        attempt: detail.selection.attemptId,
                        request: { candidateId: c.id, resultDigest: detail.selection.resultDigest },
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
