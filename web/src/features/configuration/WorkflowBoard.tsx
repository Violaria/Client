import { useId, useRef, useState } from 'react';
import { card, inset, placeNodes, workflowEdges } from './workflowGraph.ts';
import type { Data, Layout, Position } from './editor.ts';
/** A stable colour slot for a node kind family, so nodes of one kind share a marker. */
function hue(kind: string) {
  const family = kind.split('@')[0] ?? '';
  let sum = 0;
  for (const char of family) sum = (sum * 31 + char.charCodeAt(0)) % 997;
  return sum % 6;
}
export function WorkflowBoard({
  nodes,
  selected,
  select,
  layout,
  move,
  caption,
  tags,
}: {
  nodes: Data[];
  selected: string;
  select: (id: string) => void;
  layout: Layout;
  caption?: (id: string) => string;
  /** Short facts shown as tags on each node card. */
  tags?: (node: Data) => { text: string; tone?: 'good' | 'run' | 'wait' | 'bad' }[];
  move?: (id: string, at: Position) => void;
}) {
  const marker = useId(),
    edges = workflowEdges(nodes),
    positions = placeNodes(nodes, edges, layout);
  const drag = useRef<{ id: string; start: Position; origin: Position } | null>(null);
  const [moving, setMoving] = useState<{ id: string; at: Position } | null>(null);
  if (moving) positions.set(moving.id, moving.at);
  const width = Math.max(440, ...[...positions.values()].map((p) => p.x + card.width + inset));
  const height = Math.max(180, ...[...positions.values()].map((p) => p.y + card.height + inset));
  const clamp = (n: number) => Math.max(0, Math.min(8192, Math.round(n)));
  return (
    <div className="workflow-viewport">
      <div className="workflow-board" data-editable={!!move} style={{ width, height }}>
        <svg width={width} height={height} aria-hidden="true">
          <defs>
            <marker id={marker} markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto">
              <path d="M0,0 L8,4 L0,8 Z" fill="currentColor" />
            </marker>
          </defs>
          {edges.map((e, i) => {
            const a = positions.get(e.from),
              b = positions.get(e.to);
            if (!a || !b) return null;
            const x = a.x + card.width,
              y = a.y + card.height / 2,
              end = b.y + card.height / 2;
            return (
              <path
                key={i}
                className={e.from === selected || e.to === selected ? 'edge related' : 'edge'}
                d={`M ${x} ${y} C ${x + 30} ${y}, ${b.x - 30} ${end}, ${b.x} ${end}`}
                fill="none"
                stroke="currentColor"
                strokeDasharray={e.field === 'DependsOn' ? '3 3' : undefined}
                markerEnd={`url(#${marker})`}
              />
            );
          })}
        </svg>
        {nodes.map((node) => {
          const id = String(node.Id),
            p = positions.get(id)!;
          return (
            <button
              type="button"
              key={id}
              className="workflow-node"
              aria-pressed={id === selected}
              style={{ left: p.x, top: p.y, width: card.width, height: card.height }}
              onClick={() => select(id)}
              onPointerDown={(e) => {
                if (!move || e.button !== 0) return;
                select(id);
                drag.current = { id, start: { x: e.clientX, y: e.clientY }, origin: p };
                e.currentTarget.setPointerCapture(e.pointerId);
              }}
              onPointerMove={(e) => {
                const d = drag.current;
                if (d?.id === id)
                  setMoving({
                    id,
                    at: {
                      x: clamp(d.origin.x + e.clientX - d.start.x),
                      y: clamp(d.origin.y + e.clientY - d.start.y),
                    },
                  });
              }}
              onPointerUp={(e) => {
                const d = drag.current;
                if (d?.id === id && (e.clientX !== d.start.x || e.clientY !== d.start.y))
                  move?.(id, {
                    x: clamp(d.origin.x + e.clientX - d.start.x),
                    y: clamp(d.origin.y + e.clientY - d.start.y),
                  });
                drag.current = null;
                setMoving(null);
              }}
              onLostPointerCapture={() => {
                drag.current = null;
                setMoving(null);
              }}
              onKeyDown={(e) => {
                const delta: Record<string, Position> = {
                  ArrowLeft: { x: -16, y: 0 },
                  ArrowRight: { x: 16, y: 0 },
                  ArrowUp: { x: 0, y: -16 },
                  ArrowDown: { x: 0, y: 16 },
                };
                const step = delta[e.key];
                if (step && move) {
                  e.preventDefault();
                  select(id);
                  move?.(id, { x: clamp(p.x + step.x), y: clamp(p.y + step.y) });
                }
              }}
            >
              <span className="node-icon" data-hue={hue(String(node.Kind ?? ''))} aria-hidden="true">
                {String(node.Kind ?? '?')
                  .charAt(0)
                  .toUpperCase()}
              </span>
              <strong>{id}</strong>
              <small>{caption ? caption(id) : String(node.Kind ?? '')}</small>
              {tags && (
                <span className="node-tags">
                  {tags(node).map((tag, i) => (
                    <span key={i} className={tag.tone ? `tag ${tag.tone}` : 'tag'}>
                      {tag.text}
                    </span>
                  ))}
                </span>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}
