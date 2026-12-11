import { useState } from 'react';
import type { WorkflowDefinition, WorkflowRunInput, WorkflowSubmissionPreview } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { ToolPreviewView } from '../conversation/ToolEffect.tsx';
import { parse } from './editor.ts';
import type { PreviewTrial } from './workflowCandidate.ts';
import type { WorkflowSessionProps } from './WorkflowSession.tsx';

interface Review {
  selector: WorkflowRunInput;
  preview: WorkflowSubmissionPreview;
}

/** The parent keys this control to the exact draft, input, Session and caller being reviewed. */
export function WorkflowTrial({
  canPreview,
  previewTrial,
  t,
  session,
  workspace,
  alias,
  input,
  definition,
  disabled,
  perform,
  send,
}: {
  canPreview: boolean;
  previewTrial: PreviewTrial;
  t: Translate;
  session: string;
  workspace: string;
  alias: string;
  input: string;
  definition?: WorkflowDefinition;
  disabled: boolean;
  perform: (action: () => Promise<unknown>) => Promise<void>;
  send: WorkflowSessionProps['send'];
}) {
  const [review, setReview] = useState<Review>();
  async function prepare() {
    if (!definition) return;
    const selector = { Workflow: alias, Input: parse(input), Candidate: definition };
    if (!canPreview) {
      await send(session, { Input: alias, Workflow: selector });
      return;
    }
    const preview = await previewTrial(session, workspace, selector);
    setReview({ selector, preview });
  }

  if (!review)
    return (
      <button type="button" disabled={disabled || !definition} onClick={() => void perform(prepare)}>
        {t(canPreview ? 'workflowPreviewTrial' : 'workflowTrial')}
      </button>
    );

  const { preview, selector } = review;
  const effectLabels = {
    None: 'workflowEffectNone',
    Idempotent: 'workflowEffectIdempotent',
    Reconcile: 'workflowEffectReconcile',
  } as const;
  async function confirm() {
    setReview(undefined);
    await send(session, {
      Input: selector.Workflow,
      Workflow: { ...selector, ConfirmationDigest: preview.ConfirmationDigest },
    });
  }
  return (
    <section className="banner wait trial-review" aria-label={t('jobPreview')}>
      <strong>
        {t('jobPreview')} · {selector.Candidate?.Id} · {selector.Candidate?.Revision}
      </strong>
      <dl>
        <dt>{t('workspace')}</dt>
        <dd>{preview.WorkspaceId}</dd>
        <dt>{t('fieldTimeout')}</dt>
        <dd>{preview.Plan.Job.TimeoutSeconds}</dd>
        <dt>{t('fieldSideEffect')}</dt>
        <dd>{t(effectLabels[preview.Plan.Job.SideEffect])}</dd>
        <dt>{t('workflowTrialInput')}</dt>
        <dd>
          <pre>{JSON.stringify(selector.Input, null, 2)}</pre>
        </dd>
      </dl>
      <details>
        <summary>{t('workflowPreparedPlan')}</summary>
        <ToolPreviewView t={t} preview={preview.Plan} />
      </details>
      <div className="actions">
        <button type="button" className="primary" disabled={disabled} onClick={() => void perform(confirm)}>
          {t('workflowConfirmTrial')}
        </button>
        <button type="button" disabled={disabled} onClick={() => setReview(undefined)}>
          {t('dismiss')}
        </button>
      </div>
    </section>
  );
}
