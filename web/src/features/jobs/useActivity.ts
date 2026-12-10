import { useEffect, useState } from 'react';
import type { RuleScope } from '../permissions/client.ts';
import type { WorkflowActivityPage, WorkflowActivity, ApprovalView } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { activityPage } from './activity.ts';
import { Failure, validate } from '../../protocol.ts';
export function useActivity(api: Api, session: string, job: string, path: string, report: (error: unknown) => void) {
  const [open, setOpen] = useState(false),
    [after, setAfter] = useState('0'),
    [refresh, setRefresh] = useState(0),
    [page, setPage] = useState<WorkflowActivityPage | null>(null),
    [busy, setBusy] = useState(false);
  const [drafts, setDrafts] = useState<Record<string, { note: string; result: string }>>({}),
    [mutating, setMutating] = useState(false);
  useEffect(() => {
    if (!open) return;
    let alive = true;
    setPage(null);
    setBusy(true);
    void api
      .request(route('workflowActivities', { sessionId: session, jobId: job }, { stepPath: path, after }))
      .then((value) => {
        if (alive) setPage(activityPage(value, path, after));
      })
      .catch((error) => {
        if (alive) report(error);
      })
      .finally(() => {
        if (alive) setBusy(false);
      });
    return () => {
      alive = false;
    };
  }, [api, session, job, path, after, refresh, open, report]);
  function draft(sequence: string) {
    return drafts[sequence] ?? { note: '', result: '' };
  }
  function edit(sequence: string, key: 'note' | 'result', value: string) {
    setDrafts((old) => ({ ...old, [sequence]: { ...draft(sequence), [key]: value } }));
  }
  async function reconcile(item: WorkflowActivity) {
    if (mutating || !supports(api, 'workflowEffects')) return;
    setMutating(true);
    try {
      const input = draft(item.sequence);
      let result: unknown;
      try {
        result = JSON.parse(input.result);
      } catch {
        throw new Failure('request.invalidJson', 'Tool result must be JSON');
      }
      const request = { result, note: input.note };
      validate('WorkflowReconcileRequest', request);
      const value = await api.request(
        route('reconcileWorkflowActivity', { sessionId: session, jobId: job, sequence: item.sequence }),
        request,
      );
      validate('WorkflowActivity', value);
      const activity = value as WorkflowActivity;
      if (activity.sequence !== item.sequence || activity.stepPath !== path)
        throw new Failure('protocol.identity', 'Reconciled activity identity differs');
      setRefresh((n) => n + 1);
      setDrafts((old) => {
        const next = { ...old };
        delete next[item.sequence];
        return next;
      });
    } catch (error) {
      report(error);
    } finally {
      setMutating(false);
    }
  }
  async function decide(approval: ApprovalView, decision: string, remember?: RuleScope) {
    if (mutating) return;
    setMutating(true);
    try {
      if (approval.sessionId !== session || approval.workflow?.jobId !== job || approval.workflow.stepPath !== path)
        throw new Failure('protocol.identity', 'Approval belongs to another workflow path');
      const value = await api.request(route('decideApproval', { approvalId: approval.id }), {
        decision,
        ...(approval.preview ? { previewDigest: approval.preview.digest } : {}),
        ...(remember ? { remember } : {}),
      });
      validate('ApprovalView', value);
      setRefresh((n) => n + 1);
    } catch (error) {
      report(error);
    } finally {
      setMutating(false);
    }
  }
  return {
    open,
    toggle: () => setOpen(!open),
    page,
    busy: busy || mutating,
    draft,
    edit,
    reconcile,
    decide,
    latest: () => {
      setAfter('0');
      setRefresh((n) => n + 1);
    },
    next: () => {
      if (page && !page.complete) setAfter(page.nextCursor);
    },
  };
}
