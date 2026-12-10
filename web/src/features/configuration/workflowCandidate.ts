import type {
  JobList,
  Message,
  WorkflowCandidate,
  WorkflowDefinition,
  WorkflowNodeManifest,
  WorkflowRunInput,
  WorkflowSubmissionPreview,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
import { equal, materialize, object, parse, type Draft, type Data } from './editor.ts';

/** A candidate belongs to its immutable assistant message in a Host-validated Session snapshot. */
export function messageCandidate(message: Message): WorkflowCandidate | undefined {
  if (message.role !== 'assistant') return;
  const text = message.blocks
    .filter((b) => b.kind === 'text')
    .map((b) => b.text ?? '')
    .join('')
    .trim();
  const fenced = /^\x60{3}(?:json)?\s*\n([\s\S]*)\n\x60{3}$/i.exec(text);
  try {
    const value = parse(fenced?.[1] ?? text);
    validate('WorkflowCandidate', value);
    return value as WorkflowCandidate;
  } catch {
    return;
  }
}

export function candidateBase(candidate: WorkflowCandidate, revisions: Data[]) {
  const { base, definition } = candidate;
  const expected = base?.revision ?? 0;
  if ((base && base.id !== definition.id) || definition.revision !== expected + 1)
    throw new Failure('config.input', 'Candidate and base identities disagree');
  const latest = revisions.reduce((n, item) => (item.id === definition.id ? Math.max(n, Number(item.revision)) : n), 0);
  if (latest !== expected) throw new Failure('config.revisionConflict', 'The published base changed');
  return String(expected);
}

export function trialDefinition(draft: Draft) {
  const definition = materialize(draft);
  validate('WorkflowDefinition', definition);
  return definition as unknown as WorkflowDefinition;
}

export function candidatePrompt(instructions: string, nodes: WorkflowNodeManifest[], draft?: Draft) {
  const baseline = draft && draft.expected !== '0' ? { id: draft.baseId, revision: Number(draft.expected) } : undefined;
  return JSON.stringify({
    task: instructions,
    response:
      'Return one JSON object of type WorkflowCandidate, with kind workflowCandidate and the complete WorkflowDefinition in definition. For a new workflow, omit base and use revision 1. When editing, keep the supplied base and target revision. Return the proposal for review.',
    definitionFields: [
      'id',
      'revision',
      'inputSchema',
      'outputSchema',
      'nodes',
      'output',
      'maxConcurrent',
      'timeoutSeconds',
    ],
    nodeFields: ['id', 'kind', 'config', 'input', 'dependsOn', 'timeoutSeconds', 'maxAttempts'],
    mappings: { input: { $input: '/pointer' }, output: { $step: 'nodeId', pointer: '' } },
    nodeKinds: nodes.map(({ kind, configSchema }) => ({ kind, configSchema })),
    base: baseline,
    ...(draft ? { currentDraft: materialize(draft) } : {}),
  });
}

export type PreviewTrial = (
  session: string,
  workspace: string,
  selector: WorkflowRunInput,
) => Promise<WorkflowSubmissionPreview>;

export function workflowTrialPreview(api: Api): PreviewTrial {
  return async (session, workspace, selector) => {
    const body = await api.request(route('previewWorkflowSubmission', { sessionId: session }), selector);
    validate('WorkflowSubmissionPreview', body);
    const preview = body as WorkflowSubmissionPreview;
    if (
      preview.workspaceId !== workspace ||
      !equal(preview.plan.job.input, { workflow: selector.workflow, input: selector.input })
    )
      throw new Failure('protocol.identity', 'Workflow preview differs from the requested workspace or input');
    return preview;
  };
}

/** Snapshot job summaries are bounded. Older trials are found by the same Session's descending Job pages. */
export async function trialJob(session: string, run: string, page: (before?: string) => Promise<unknown>) {
  let before: string | undefined;
  for (;;) {
    const value = await page(before);
    validate('JobList', value);
    const { items, nextCursor } = value as JobList;
    if (items.some((j) => j.sessionId !== session))
      throw new Failure('protocol.identity', 'Job belongs to another Session');
    const match = items.find((j) => j.runId === run && j.kind === 'escapement');
    if (match || !nextCursor) return match;
    if (!/^[1-9]\d*$/.test(nextCursor) || (before && BigInt(nextCursor) >= BigInt(before)))
      throw new Failure('protocol.invalid', 'Job page cursor did not advance');
    before = nextCursor;
  }
}

/** Show effects declared by the Host's registered nodes, including bound children referenced by the draft. */
export function trialEffects(
  root: WorkflowDefinition,
  bindings: Record<string, WorkflowDefinition>,
  catalog: WorkflowNodeManifest[],
) {
  const pending = [root],
    visited = new Set<WorkflowDefinition>(),
    effects: string[] = [];
  while (pending.length) {
    const flow = pending.pop()!;
    if (visited.has(flow)) continue;
    visited.add(flow);
    for (const node of flow.nodes) {
      const config = object(node.config) ? node.config : {};
      const effect = catalog.find((item) => item.kind === node.kind)?.sideEffect;
      if (effect && effect !== 'none') {
        const tools = Array.isArray(config.tools)
          ? config.tools.filter((t) => typeof t === 'string')
          : [config.tool].filter((t) => typeof t === 'string');
        effects.push([flow.id + '@' + flow.revision + '/' + node.id, node.kind, ...tools, effect].join(' · '));
      }
      if (
        ['subflow', 'foreach', 'loop'].includes(node.kind) &&
        typeof config.workflow === 'string' &&
        Object.hasOwn(bindings, config.workflow)
      )
        pending.push(bindings[config.workflow]!);
    }
  }
  return effects;
}
