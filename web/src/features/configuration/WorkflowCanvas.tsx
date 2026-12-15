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
import { Vacant } from '../../app/Placeholder.tsx';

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
    !Array.isArray(body.Nodes) ||
    !body.Nodes.every((n) => object(n) && typeof n.Id === 'string' && n.Id.length > 0) ||
    new Set(body.Nodes.map((n) => n.Id)).size !== body.Nodes.length ||
    body.Nodes.length > ProtocolLimits.WorkflowExpandedNodes
  ) {
    return <p role="alert">{t('workflowCanvasInput')}</p>;
  }
  const nodes = body.Nodes,
    ids = new Set(nodes.map((n) => n.Id));
  const selected = nodes.find((n) => n.Id === selection) ?? nodes[0],
    index = nodes.indexOf(selected);
  const activeKind = manifests.find((m) => m.Kind === kind) ?? manifests[0];
  function add() {
    if (!activeKind) return;
    let number = 1;
    while (ids.has('Node' + number)) number++;
    const id = 'Node' + number;
    const schema = activeKind.ConfigSchema as Schema;
    context.append(['Nodes'], {
      Id: id,
      Kind: activeKind.Kind,
      Config: initial(schema, schema) ?? {},
      Input: null,
      DependsOn: [],
      TimeoutSeconds: Math.min(ProtocolLimits.WorkflowLeafSeconds, Math.max(1, Number(body.TimeoutSeconds) || 1)),
      MaxAttempts: 1,
    });
    select(id);
  }
  const deps: string[] = Array.isArray(selected?.DependsOn) ? selected.DependsOn.map(String) : [];
  const implied = [...referencedSteps(selected?.When, referencedSteps(selected?.Input))].filter(
    (id) => !deps.includes(id),
  );
  function depend() {
    if (!selected || !ids.has(prior) || prior === selected.Id || deps.includes(prior)) return;
    context.set(['Nodes', index, 'DependsOn'], [...deps, prior]);
    setPrior('');
  }
  const scope: MappingScope = {
    t,
    sources: nodes.filter((n) => n !== selected),
    manifests,
    inputSchema: body.InputSchema,
  };
  const tags = (node: Data) => [
    ...(typeof node.TimeoutSeconds === 'number'
      ? [{ text: t('workflowNodeTimeout', { Seconds: String(node.TimeoutSeconds) }) }]
      : []),
    ...(typeof node.MaxAttempts === 'number' && node.MaxAttempts > 1
      ? [{ text: t('workflowNodeAttempts', { Count: node.MaxAttempts }) }]
      : []),
    ...(node.When !== undefined && node.When !== null
      ? [{ text: t('workflowNodeConditional'), tone: 'wait' as const }]
      : []),
  ];
  return (
    <section className="workflow-canvas" aria-label={t('workflowCanvas')}>
      <div className="workflow-stage">
        <div className="actions workflow-toolbar">
          <label>
            {t('workflowNodeKind')}{' '}
            <Select value={activeKind?.Kind ?? ''} onChange={(e) => setKind(e.target.value)}>
              {manifests.map((m) => (
                <option key={m.Kind}>{m.Kind}</option>
              ))}
            </Select>
          </label>
          <button
            type="button"
            disabled={!activeKind || nodes.length >= ProtocolLimits.WorkflowExpandedNodes}
            onClick={add}
          >
            {t('workflowAddNode')}
          </button>
        </div>
        <WorkflowBoard
          nodes={nodes}
          selected={String(selected?.Id ?? '')}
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
              <Vacant icon="tune" label={t('workflowInspectorEmpty')} />
            ) : (
              <>
                <header className="workflow-inspector-head">
                  <h3>{String(selected.Id)}</h3>
                  <small>{String(selected.Kind ?? '')}</small>
                  <button type="button" className="danger" onClick={() => context.remove(['Nodes', index])}>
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
                            aria-label={t('workflowDependencyRemove', { Node: dep })}
                            title={t('workflowDependencyRemove', { Node: dep })}
                            onClick={() =>
                              context.set(
                                ['Nodes', index, 'DependsOn'],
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
                          .filter((n) => n !== selected && !deps.includes(String(n.Id)))
                          .map((n) => (
                            <option key={n.Id} value={n.Id}>
                              {n.Id}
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
                  key={`input-${String(selected.Id)}`}
                  label={t('workflowInput')}
                  value={selected.Input}
                  scope={scope}
                  onChange={(value) => context.set(['Nodes', index, 'Input'], value ?? null)}
                />
                <MappingEditor
                  key={`when-${String(selected.Id)}`}
                  label={t('fieldCondition')}
                  value={selected.When}
                  optional
                  scope={scope}
                  onChange={(value) =>
                    value === undefined || value === null
                      ? context.remove(['Nodes', index, 'When'])
                      : context.set(['Nodes', index, 'When'], value)
                  }
                />
                <Fields
                  path={['Nodes', index]}
                  schema={configDefinitions.WorkflowNode as Schema}
                  root={{ $defs: configDefinitions }}
                  context={context}
                  omit={['DependsOn', 'Input', 'When']}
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
