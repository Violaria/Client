import { workflowDiff } from './workflowGraph.ts';
import { useState } from 'react';
import type { WorkflowCheckResult } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { draftKey, revisionIdentity, materialize, object } from './editor.ts';
import type { Data, Draft } from './editor.ts';
import { toast } from '../../app/Toast.tsx';

type Check = { draft: Draft } & (
  | { state: 'Pending' }
  | { state: 'Completed'; result: WorkflowCheckResult }
  | { state: 'Failed'; code: string; node?: string; path?: string }
);

export function WorkflowCheck({
  inspectDraft,
  draft,
  t,
  revisions,
  identity,
}: {
  inspectDraft: (draft: Draft) => Promise<WorkflowCheckResult>;
  draft: Draft;
  t: Translate;
  revisions: Data[];
  identity: string;
}) {
  const [review, setReview] = useState(false);
  const baseId =
    draft.baseId ?? revisions.find((item) => draftKey('Workflows', revisionIdentity(item)) === identity)?.Id;
  const base =
    draft.expected === '0'
      ? {}
      : revisions.find((item) => item.Id === baseId && String(item.Revision) === draft.expected);
  let diff: ReturnType<typeof workflowDiff> | undefined;
  if (review && base) {
    try {
      diff = workflowDiff(base, materialize(draft));
    } catch {
      /* An invalid editor buffer has no execution diff. */
    }
  }
  const [check, setCheck] = useState<Check>();
  const current = check?.draft.text === draft.text && check.draft.buffers === draft.buffers ? check : undefined;

  async function inspect() {
    setCheck({ draft, state: 'Pending' });
    try {
      const result = await inspectDraft(draft);
      setCheck({ draft, state: 'Completed', result });
      toast(t('workflowCheckPassed'));
    } catch (error) {
      const params = error instanceof Failure && object(error.params) ? error.params : {};
      setCheck({
        draft,
        state: 'Failed',
        code: error instanceof Failure ? error.code : 'Config.Input',
        node: typeof params.Node === 'string' ? params.Node : undefined,
        path: typeof params.Path === 'string' ? params.Path : undefined,
      });
      toast(t('workflowCheckFailed'), 'bad', {
        detail: (
          <code>
            {[
              typeof params.Node === 'string' ? params.Node : '',
              typeof params.Path === 'string' ? params.Path : '',
              error instanceof Failure ? error.code : 'Config.Input',
            ]
              .filter(Boolean)
              .join(' · ')}
          </code>
        ),
      });
    }
  }
  return (
    <section aria-label={t('workflowCheck')}>
      <details onToggle={(e) => setReview(e.currentTarget.open)}>
        <summary>{t('workflowChanges')}</summary>
        {review &&
          (!base ? (
            <p>{t('workflowBaseMissing')}</p>
          ) : !diff ? (
            <p>{t('configInput')}</p>
          ) : diff.length === 0 ? (
            <p>{t('workflowNoChanges')}</p>
          ) : (
            <ul className="workflow-diff">
              {diff.map((change, i) => (
                <li key={i}>
                  <strong>{[change.node, change.field].filter(Boolean).join(' · ')}</strong>
                  {change.before !== undefined && (
                    <div>
                      <span>{t('fileBefore')}</span>
                      <pre>{JSON.stringify(change.before, null, 2)}</pre>
                    </div>
                  )}
                  {change.after !== undefined && (
                    <div>
                      <span>{t('fileAfter')}</span>
                      <pre>{JSON.stringify(change.after, null, 2)}</pre>
                    </div>
                  )}
                </li>
              ))}
            </ul>
          ))}
      </details>
      <button type="button" disabled={check?.state === 'Pending'} onClick={() => void inspect()}>
        {t('workflowCheck')}
      </button>
      {current?.state === 'Failed' && (
        <p className="check-result bad">
          {t('workflowCheckFailed')}{' '}
          <code>{[current.node, current.path, current.code].filter(Boolean).join(' · ')}</code>
        </p>
      )}
      {current?.state === 'Completed' && (
        <>
          <p className="check-result good">{t('workflowCheckPassed')}</p>
          <details>
            <summary>{t('workflowPorts')}</summary>
            {Object.entries(current.result.Nodes).map(([id, node]) => (
              <div key={id}>
                <h4>
                  {id} · {node.Kind}
                </h4>
                <dl>
                  <dt>{t('fieldInputSchema')}</dt>
                  <dd>
                    <pre>{JSON.stringify(node.InputSchema, null, 2)}</pre>
                  </dd>
                  <dt>{t('fieldOutputSchema')}</dt>
                  <dd>
                    <pre>{JSON.stringify(node.OutputSchema, null, 2)}</pre>
                  </dd>
                </dl>
              </div>
            ))}
          </details>
        </>
      )}
    </section>
  );
}
