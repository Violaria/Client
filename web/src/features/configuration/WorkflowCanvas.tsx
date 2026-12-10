import { useState } from 'react';
import { ProtocolLimits } from '@armillary/protocol';
import { configDefinitions } from '../../configSchemas.ts';
import { Fields, type Context } from './Fields.tsx';
import { initial, type Schema } from './schema.ts';
import { object, type Data, type Layout, type Position } from './editor.ts';
import { WorkflowBoard } from './WorkflowBoard.tsx';
import { Select } from '../../app/Select.tsx';
import { SidePanel, type Panel } from '../../app/SidePanel.tsx';
import { MappingEditor, type MappingScope } from './MappingEditor.tsx';
import { referencedSteps } from './mapping.ts';

export function WorkflowCanvas({
  context,
  layout,
  move,
  panels = [],
}: {
  context: Context;
  layout: Layout;
  move: (id: string, at: Position) => void;
  /** Further side panel tabs, such as the draft check and trial runs. */
  panels?: Panel[];
}) {
  const { body, catalog, t } = context;
  const manifests = catalog.nodes ?? [];
  const [selection, select] = useState(''),
    [kind, setKind] = useState(''),
    [prior, setPrior] = useState('');
  if (
    !Array.isArray(body.nodes) ||
    !body.nodes.every((n) => object(n) && typeof n.id === 'string' && n.id.length > 0) ||
    new Set(body.nodes.map((n) => n.id)).size !== body.nodes.length ||
    body.nodes.length > ProtocolLimits.workflowExpandedNodes
  ) {
    return <p role="alert">{t('workflowCanvasInput')}</p>;
  }
  const nodes = body.nodes,
    ids = new Set(nodes.map((n) => n.id));
  const selected = nodes.find((n) => n.id === selection) ?? nodes[0],
    index = nodes.indexOf(selected);
  const activeKind = manifests.find((m) => m.kind === kind) ?? manifests[0];
  function add() {
    if (!activeKind) return;
    let number = 1;
    while (ids.has('Node' + number)) number++;
    const id = 'Node' + number;
    const schema = activeKind.configSchema as Schema;
    context.append(['nodes'], {
      id,
      kind: activeKind.kind,
      config: initial(schema, schema) ?? {},
      input: null,
      dependsOn: [],
      timeoutSeconds: Math.min(ProtocolLimits.workflowLeafSeconds, Math.max(1, Number(body.timeoutSeconds) || 1)),
      maxAttempts: 1,
    });
    select(id);
  }
  const deps: string[] = Array.isArray(selected?.dependsOn) ? selected.dependsOn.map(String) : [];
  const implied = [...referencedSteps(selected?.when, referencedSteps(selected?.input))].filter(
    (id) => !deps.includes(id),
  );
  function depend() {
    if (!selected || !ids.has(prior) || prior === selected.id || deps.includes(prior)) return;
    context.set(['nodes', index, 'dependsOn'], [...deps, prior]);
    setPrior('');
  }
  const scope: MappingScope = {
    t,
    sources: nodes.filter((n) => n !== selected),
    manifests,
    inputSchema: body.inputSchema,
  };
  const tags = (node: Data) => [
    ...(typeof node.timeoutSeconds === 'number'
      ? [{ text: t('workflowNodeTimeout', { seconds: String(node.timeoutSeconds) }) }]
      : []),
    ...(typeof node.maxAttempts === 'number' && node.maxAttempts > 1
      ? [{ text: t('workflowNodeAttempts', { count: node.maxAttempts }) }]
      : []),
    ...(node.when !== undefined && node.when !== null
      ? [{ text: t('workflowNodeConditional'), tone: 'wait' as const }]
      : []),
  ];
  return (
    <section className="workflow-canvas" aria-label={t('workflowCanvas')}>
      <div className="workflow-stage">
        <div className="actions workflow-toolbar">
          <label>
            {t('workflowNodeKind')}{' '}
            <Select value={activeKind?.kind ?? ''} onChange={(e) => setKind(e.target.value)}>
              {manifests.map((m) => (
                <option key={m.kind}>{m.kind}</option>
              ))}
            </Select>
          </label>
          <button
            type="button"
            disabled={!activeKind || nodes.length >= ProtocolLimits.workflowExpandedNodes}
            onClick={add}
          >
            {t('workflowAddNode')}
          </button>
        </div>
        <WorkflowBoard
          nodes={nodes}
          selected={String(selected?.id ?? '')}
          select={select}
          layout={layout}
          move={move}
          tags={tags}
        />
      </div>
      <SidePanel
        className="workflow-inspector"
        label={t('workflowInspector')}
        panels={[
          {
            key: 'node',
            label: t('workflowPanelNode'),
            content: !selected ? (
              <p className="muted">{t('workflowInspectorEmpty')}</p>
            ) : (
              <>
                <header className="workflow-inspector-head">
                  <h3>{String(selected.id)}</h3>
                  <small>{String(selected.kind ?? '')}</small>
                  <button type="button" className="danger" onClick={() => context.remove(['nodes', index])}>
                    {t('workflowRemoveNode')}
                  </button>
                </header>
                <section className="inspector-section" aria-label={t('fieldDependencies')}>
                  <h4>{t('fieldDependencies')}</h4>
                  {deps.length || implied.length ? (
                    <ul className="chips">
                      {implied.map((dep) => (
                        <li key={`implied-${dep}`} className="chip implied" title={t('workflowImpliedDependency')}>
                          <span>{dep}</span>
                          <small>{t('workflowImpliedDependency')}</small>
                        </li>
                      ))}
                      {deps.map((dep) => (
                        <li key={dep} className="chip">
                          <span>{dep}</span>
                          <button
                            type="button"
                            aria-label={t('workflowDependencyRemove', { node: dep })}
                            title={t('workflowDependencyRemove', { node: dep })}
                            onClick={() =>
                              context.set(
                                ['nodes', index, 'dependsOn'],
                                deps.filter((d) => d !== dep),
                              )
                            }
                          >
                            <svg viewBox="0 0 16 16" aria-hidden="true">
                              <path d="M4 4l8 8M12 4l-8 8" />
                            </svg>
                          </button>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p className="muted">{t('workflowNoDependencies')}</p>
                  )}
                  {nodes.length > 1 && (
                    <div className="inline-add">
                      <Select
                        aria-label={t('workflowFromNode')}
                        value={prior}
                        onChange={(e) => setPrior(e.target.value)}
                      >
                        <option value="">{t('workflowFromNode')}</option>
                        {nodes
                          .filter((n) => n !== selected && !deps.includes(String(n.id)))
                          .map((n) => (
                            <option key={n.id} value={n.id}>
                              {n.id}
                            </option>
                          ))}
                      </Select>
                      <button type="button" disabled={!prior} onClick={depend}>
                        {t('workflowConnect')}
                      </button>
                    </div>
                  )}
                </section>
                <MappingEditor
                  key={`input-${String(selected.id)}`}
                  label={t('workflowInput')}
                  value={selected.input}
                  scope={scope}
                  onChange={(value) => context.set(['nodes', index, 'input'], value ?? null)}
                />
                <MappingEditor
                  key={`when-${String(selected.id)}`}
                  label={t('fieldCondition')}
                  value={selected.when}
                  optional
                  scope={scope}
                  onChange={(value) =>
                    value === undefined || value === null
                      ? context.remove(['nodes', index, 'when'])
                      : context.set(['nodes', index, 'when'], value)
                  }
                />
                <Fields
                  path={['nodes', index]}
                  schema={configDefinitions.WorkflowNode as Schema}
                  root={{ $defs: configDefinitions }}
                  context={context}
                  omit={['dependsOn', 'input', 'when']}
                />
              </>
            ),
          },
          ...panels,
        ]}
      />
    </section>
  );
}
