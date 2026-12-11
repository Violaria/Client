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
  if (message.Role !== 'Assistant') return;
  const text = message.Blocks.filter((b) => b.Kind === 'Text')
    .map((b) => b.Text ?? '')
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
  const { Base: base, Definition: definition } = candidate;
  const expected = base?.Revision ?? 0;
  if ((base && base.Id !== definition.Id) || definition.Revision !== expected + 1)
    throw new Failure('Config.Input', 'Candidate and base identities disagree');
  const latest = revisions.reduce((n, item) => (item.Id === definition.Id ? Math.max(n, Number(item.Revision)) : n), 0);
  if (latest !== expected) throw new Failure('Config.RevisionConflict', 'The published base changed');
  return String(expected);
}

export function trialDefinition(draft: Draft) {
  const definition = materialize(draft);
  validate('WorkflowDefinition', definition);
  return definition as unknown as WorkflowDefinition;
}

export function candidatePrompt(instructions: string, nodes: WorkflowNodeManifest[], draft?: Draft) {
  const baseline = draft && draft.expected !== '0' ? { Id: draft.baseId, Revision: Number(draft.expected) } : undefined;
  return JSON.stringify({
    task: instructions,
    response:
      'Return one JSON object of type WorkflowCandidate, with Kind WorkflowCandidate and the complete WorkflowDefinition in Definition. For a new workflow, omit Base and use Revision 1. When editing, keep the supplied Base and target Revision. Return the proposal for review.',
    definitionFields: [
      'Id',
      'Revision',
      'InputSchema',
      'OutputSchema',
      'Nodes',
      'Output',
      'MaxConcurrent',
      'TimeoutSeconds',
    ],
    nodeFields: ['Id', 'Kind', 'Config', 'Input', 'DependsOn', 'TimeoutSeconds', 'MaxAttempts'],
    mappings: { input: { $Input: '/pointer' }, output: { $Step: 'NodeId', Pointer: '' } },
    nodeKinds: nodes.map(({ Kind: kind, ConfigSchema: configSchema }) => ({ Kind: kind, ConfigSchema: configSchema })),
    Base: baseline,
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
    const body = await api.request(route('PreviewWorkflowSubmission', { SessionId: session }), selector);
    validate('WorkflowSubmissionPreview', body);
    const preview = body as WorkflowSubmissionPreview;
    if (
      preview.WorkspaceId !== workspace ||
      !equal(preview.Plan.Job.Input, { Workflow: selector.Workflow, Input: selector.Input })
    )
      throw new Failure('Protocol.Identity', 'Workflow preview differs from the requested workspace or input');
    return preview;
  };
}

/** Snapshot job summaries are bounded. Older trials are found by the same Session's descending Job pages. */
export async function trialJob(session: string, run: string, page: (before?: string) => Promise<unknown>) {
  let before: string | undefined;
  for (;;) {
    const value = await page(before);
    validate('JobList', value);
    const { Items: items, NextCursor: nextCursor } = value as JobList;
    if (items.some((j) => j.SessionId !== session))
      throw new Failure('Protocol.Identity', 'Job belongs to another Session');
    const match = items.find((j) => j.RunId === run && j.Kind === 'Escapement');
    if (match || !nextCursor) return match;
    if (!/^[1-9]\d*$/.test(nextCursor) || (before && BigInt(nextCursor) >= BigInt(before)))
      throw new Failure('Protocol.Invalid', 'Job page cursor did not advance');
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
    for (const node of flow.Nodes) {
      const config = object(node.Config) ? node.Config : {};
      const effect = catalog.find((item) => item.Kind === node.Kind)?.SideEffect;
      if (effect && effect !== 'None') {
        const tools = Array.isArray(config.Tools)
          ? config.Tools.filter((t) => typeof t === 'string')
          : [config.Tool].filter((t) => typeof t === 'string');
        effects.push([flow.Id + '@' + flow.Revision + '/' + node.Id, node.Kind, ...tools, effect].join(' · '));
      }
      if (
        ['Subflow', 'Foreach', 'Loop'].includes(node.Kind) &&
        typeof config.Workflow === 'string' &&
        Object.hasOwn(bindings, config.Workflow)
      )
        pending.push(bindings[config.Workflow]!);
    }
  }
  return effects;
}
