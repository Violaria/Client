import { useId, useState } from 'react';
import type { WorkflowNodeManifest } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import { object, type Data } from './editor.ts';
import { modeOf, pointers, type Mode } from './mapping.ts';

export interface MappingScope {
  t: Translate;
  /** Nodes whose output this mapping may read, other than the node being edited. */
  sources: Data[];
  manifests: WorkflowNodeManifest[];
  inputSchema: unknown;
}

/** One mapping of a workflow node, as source pickers instead of JSON; a JSON view stays available. */
export function MappingEditor({
  label,
  value,
  onChange,
  optional,
  scope,
}: {
  label: string;
  value: unknown;
  /** Receives the new value; `undefined` removes an optional mapping. */
  onChange: (value: unknown) => void;
  optional?: boolean;
  scope: MappingScope;
}) {
  const { t } = scope;
  const [raw, setRaw] = useState(false);
  const id = useId();
  return (
    <section className="inspector-section mapping-editor" aria-labelledby={id}>
      <header className="mapping-title">
        <h4 id={id}>{label}</h4>
        <div className="config-mode mini" role="group" aria-label={label}>
          <button type="button" aria-pressed={!raw} onClick={() => setRaw(false)}>
            {t('mappingStructured')}
          </button>
          <button type="button" aria-pressed={raw} onClick={() => setRaw(true)}>
            JSON
          </button>
        </div>
      </header>
      {raw ? (
        <JsonValue value={value === undefined ? null : value} onChange={onChange} t={t} rows={6} />
      ) : (
        <Value value={value} onChange={onChange} optional={optional} scope={scope} depth={0} />
      )}
    </section>
  );
}

function Value({
  value,
  onChange,
  optional,
  scope,
  depth,
  name,
  remove,
}: {
  value: unknown;
  onChange: (value: unknown) => void;
  optional?: boolean;
  scope: MappingScope;
  depth: number;
  name?: string;
  remove?: () => void;
}) {
  const { t, sources, manifests, inputSchema } = scope;
  const mode = modeOf(value, !!optional);
  const listId = useId();
  function choose(next: Mode) {
    if (next === mode) return;
    const first = String(sources[0]?.Id ?? '');
    const fresh: Record<Mode, unknown> = {
      none: undefined,
      input: { $Input: '' },
      step: { $Step: first, Pointer: '' },
      text: '',
      number: 0,
      boolean: true,
      null: null,
      object: {},
      array: [],
      json: value ?? null,
    };
    onChange(fresh[next]);
  }
  const modes: Mode[] = [
    ...(optional ? (['none'] as const) : []),
    'input',
    ...(sources.length ? (['step'] as const) : []),
    'text',
    'number',
    'boolean',
    ...(optional ? [] : (['null'] as const)),
    'object',
    'array',
    ...(mode === 'json' ? (['json'] as const) : []),
  ];
  const data = object(value) ? value : {};
  const source = mode === 'step' ? sources.find((n) => n.Id === data.$Step) : undefined;
  const suggestions =
    mode === 'input'
      ? pointers(inputSchema)
      : mode === 'step'
        ? pointers(manifests.find((m) => m.Kind === source?.Kind)?.OutputSchema)
        : [];
  const pointer = (key: '$Input' | 'Pointer') => (
    <input
      className="mapping-pointer"
      value={String(data[key] ?? '')}
      list={suggestions.length ? listId : undefined}
      placeholder={t('mappingWhole')}
      aria-label={t('workflowOutputPointer')}
      aria-invalid={!/^(?:\/.*)?$/.test(String(data[key] ?? ''))}
      spellCheck={false}
      onChange={(e) => onChange({ ...data, [key]: e.target.value })}
    />
  );
  return (
    <div className="mapping-value" data-depth={Math.min(depth, 2)} data-mode={mode}>
      {name !== undefined && (
        <div className="mapping-label">
          <code className="field-key">{name}</code>
          {remove && (
            <button
              type="button"
              className="property-remove"
              aria-label={t('configRemoveField', { Name: name })}
              title={t('configRemoveField', { Name: name })}
              onClick={remove}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          )}
        </div>
      )}
      <div className="mapping-row">
        <Select aria-label={t('mappingSource')} value={mode} onChange={(e) => choose(e.target.value as Mode)}>
          {modes.map((m) => (
            <option key={m} value={m}>
              {t(modeLabels[m])}
            </option>
          ))}
        </Select>
        {mode === 'input' && pointer('$Input')}
        {mode === 'step' && (
          <>
            <Select
              aria-label={t('workflowFromNode')}
              value={String(data.$Step ?? '')}
              onChange={(e) => onChange({ $Step: e.target.value, Pointer: String(data.Pointer ?? '') })}
            >
              {!source && <option value={String(data.$Step ?? '')}>{String(data.$Step ?? '—')}</option>}
              {sources.map((n) => (
                <option key={String(n.Id)} value={String(n.Id)}>
                  {String(n.Id)}
                </option>
              ))}
            </Select>
            {pointer('Pointer')}
          </>
        )}
        {mode === 'text' && (
          <input
            className="mapping-literal"
            value={String(value)}
            aria-label={t('mappingText')}
            onChange={(e) => onChange(e.target.value)}
          />
        )}
        {mode === 'number' && (
          <input
            className="mapping-literal"
            type="number"
            value={String(value)}
            aria-label={t('mappingNumber')}
            onChange={(e) => e.target.value !== '' && onChange(Number(e.target.value))}
          />
        )}
        {mode === 'boolean' && (
          <label className="mapping-switch">
            <input type="checkbox" checked={value === true} onChange={(e) => onChange(e.target.checked)} />
            {t(value === true ? 'mappingTrue' : 'mappingFalse')}
          </label>
        )}
      </div>
      {suggestions.length > 0 && (
        <datalist id={listId}>
          {suggestions.map((s) => (
            <option key={s} value={s} />
          ))}
        </datalist>
      )}
      {mode === 'json' && <JsonValue value={value} onChange={onChange} t={t} rows={4} />}
      {mode === 'object' && <ObjectValue value={data} onChange={onChange} scope={scope} depth={depth} />}
      {mode === 'array' && Array.isArray(value) && (
        <div className="mapping-children">
          {value.map((item, i) => (
            <Value
              key={i}
              name={String(i + 1)}
              value={item}
              scope={scope}
              depth={depth + 1}
              onChange={(next) => onChange(value.map((v, j) => (j === i ? next : v)))}
              remove={() => onChange(value.filter((_, j) => j !== i))}
            />
          ))}
          <button type="button" className="add-chip" onClick={() => onChange([...value, { $Input: '' }])}>
            + {t('configAddItem')}
          </button>
        </div>
      )}
    </div>
  );
}

function ObjectValue({
  value,
  onChange,
  scope,
  depth,
}: {
  value: Data;
  onChange: (value: unknown) => void;
  scope: MappingScope;
  depth: number;
}) {
  const { t } = scope;
  const [key, setKey] = useState('');
  const fresh = key.trim();
  const valid = fresh !== '' && !(fresh in value) && !fresh.startsWith('$');
  function add() {
    if (!valid) return;
    onChange({ ...value, [fresh]: { $Input: '' } });
    setKey('');
  }
  return (
    <div className="mapping-children">
      {Object.entries(value).map(([name, child]) => (
        <Value
          key={name}
          name={name}
          value={child}
          scope={scope}
          depth={depth + 1}
          onChange={(next) => onChange({ ...value, [name]: next })}
          remove={() => onChange(Object.fromEntries(Object.entries(value).filter(([k]) => k !== name)))}
        />
      ))}
      <div className="inline-add">
        <input
          value={key}
          placeholder={t('configKey')}
          aria-label={t('configKey')}
          spellCheck={false}
          onChange={(e) => setKey(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              add();
            }
          }}
        />
        <button type="button" disabled={!valid} onClick={add}>
          {t('configAdd')}
        </button>
      </div>
    </div>
  );
}

/** A JSON value edited as text; the last parseable text is what the draft keeps. */
function JsonValue({
  value,
  onChange,
  t,
  rows,
}: {
  value: unknown;
  onChange: (value: unknown) => void;
  t: Translate;
  rows: number;
}) {
  const shown = JSON.stringify(value, null, 2);
  const [text, setText] = useState(shown),
    [basis, setBasis] = useState(shown);
  let invalid = false;
  try {
    JSON.parse(text);
  } catch {
    invalid = true;
  }
  // A change made elsewhere, such as in the structured view, replaces the text being shown.
  if (shown !== basis) {
    setBasis(shown);
    setText(shown);
  }
  return (
    <CodeEditor
      value={text}
      rows={rows}
      t={t}
      invalid={invalid}
      onChange={(next) => {
        setText(next);
        try {
          const parsed = JSON.parse(next);
          setBasis(JSON.stringify(parsed, null, 2));
          onChange(parsed);
        } catch {
          // The draft keeps its last valid value until the text parses again.
        }
      }}
    />
  );
}

const modeLabels = {
  none: 'mappingAlways',
  input: 'mappingInput',
  step: 'mappingStep',
  text: 'mappingText',
  number: 'mappingNumber',
  boolean: 'mappingBoolean',
  null: 'mappingNull',
  object: 'mappingObject',
  array: 'mappingArray',
  json: 'mappingJson',
} as const;
