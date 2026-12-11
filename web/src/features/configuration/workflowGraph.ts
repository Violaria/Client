import { ProtocolLimits } from '@armillary/protocol';
import { equal, object } from './editor.ts';
import type { Data, Path, Layout, Position } from './editor.ts';

export type Edge = { from: string; to: string; field: 'Input' | 'When' | 'DependsOn'; path: Path };
export const card = { width: 184, height: 96 };
export const inset = 18;

export function workflowEdges(nodes: Data[]): Edge[] {
  const edges: Edge[] = [];
  for (const node of nodes) {
    const to = String(node.Id);
    if (Array.isArray(node.DependsOn)) {
      node.DependsOn.forEach((from, index) => {
        if (typeof from === 'string') edges.push({ from, to, field: 'DependsOn', path: [index] });
      });
    }
    for (const field of ['Input', 'When'] as const) {
      function visit(value: unknown, path: Path) {
        if (!value || typeof value !== 'object' || path.length > ProtocolLimits.WorkflowMappingDepth) return;
        if (object(value)) {
          if (Object.hasOwn(value, '$Literal') || Object.hasOwn(value, '$Input')) return;
          if (typeof value.$Step === 'string') {
            edges.push({ from: value.$Step, to, field, path });
            return;
          }
        }
        Object.entries(value).forEach(([key, child]) =>
          visit(child, [...path, Array.isArray(value) ? Number(key) : key]),
        );
      }
      visit(node[field], []);
    }
  }
  return edges;
}

export function placeNodes(nodes: Data[], edges: Edge[], layout: Layout): Map<string, Position> {
  const positions = new Map<string, Position>(),
    ids = nodes.map((n) => String(n.Id));
  let column = 0;
  while (positions.size < ids.length) {
    let ready = ids.filter((id) => !positions.has(id) && edges.every((e) => e.to !== id || positions.has(e.from)));
    if (!ready.length) ready = ids.filter((id) => !positions.has(id));
    ready.forEach((id, row) =>
      positions.set(id, Object.hasOwn(layout, id) ? layout[id]! : { x: inset + column * 240, y: inset + row * 124 }),
    );
    column++;
  }
  return positions;
}

export interface WorkflowChange {
  node?: string;
  field: string;
  before?: unknown;
  after?: unknown;
}
export function workflowDiff(base: Data, draft: Data): WorkflowChange[] {
  const changes: WorkflowChange[] = [];
  function compareFields(old: Data, next: Data, node?: string) {
    for (const field of new Set([...Object.keys(old), ...Object.keys(next)])) {
      if (node === undefined && (field === 'Revision' || field === 'Nodes')) continue;
      if (!equal(old[field], next[field])) changes.push({ node, field, before: old[field], after: next[field] });
    }
  }
  compareFields(base, draft);
  const oldNodes = base.Nodes ?? [],
    nextNodes = draft.Nodes;
  function indexed(nodes: unknown): Map<string, Data> | undefined {
    if (!Array.isArray(nodes)) return;
    const result = new Map<string, Data>();
    for (const node of nodes) {
      if (!object(node) || typeof node.Id !== 'string' || result.has(node.Id)) return;
      result.set(node.Id, node);
    }
    return result;
  }
  const old = indexed(oldNodes),
    next = indexed(nextNodes);
  if (!old || !next) {
    if (!equal(oldNodes, nextNodes)) changes.push({ field: 'Nodes', before: oldNodes, after: nextNodes });
    return changes;
  }
  for (const id of new Set([...old.keys(), ...next.keys()])) {
    const before = old.get(id),
      after = next.get(id);
    if (before && after) compareFields(before, after, id);
    else changes.push({ node: id, field: 'Nodes', before, after });
  }
  const oldOrder = [...old.keys()].filter((id) => next.has(id)),
    newOrder = [...next.keys()].filter((id) => old.has(id));
  if (!equal(oldOrder, newOrder)) changes.push({ field: 'Nodes', before: [...old.keys()], after: [...next.keys()] });
  return changes;
}
