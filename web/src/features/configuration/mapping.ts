import { object } from './editor.ts';

/**
 * How one value of a node mapping is produced. The Runtime reads `{$Input}` from the workflow input,
 * `{$Step, pointer}` from a committed node output and `{$Literal}` verbatim; other objects and arrays are walked.
 */
export type Mode = 'none' | 'input' | 'step' | 'text' | 'number' | 'boolean' | 'null' | 'object' | 'array' | 'json';

/** The mode an existing value is shown in; an optional mapping treats null as unset. */
export function modeOf(value: unknown, optional: boolean): Mode {
  if (value === undefined || (optional && value === null)) return 'none';
  if (value === null) return 'null';
  if (typeof value === 'string') return 'text';
  if (typeof value === 'number') return 'number';
  if (typeof value === 'boolean') return 'boolean';
  if (Array.isArray(value)) return 'array';
  if (!object(value)) return 'json';
  const keys = Object.keys(value);
  if ('$Input' in value) return keys.length === 1 && typeof value.$Input === 'string' ? 'input' : 'json';
  if ('$Step' in value)
    return keys.length === 2 && typeof value.$Step === 'string' && typeof value.Pointer === 'string' ? 'step' : 'json';
  if ('$Literal' in value) return 'json';
  return 'object';
}

/** JSON Pointers into a schema's declared properties, for suggestions beside the pointer input. */
export function pointers(schema: unknown, prefix = '', depth = 0, into: string[] = []): string[] {
  if (!object(schema) || depth > 3 || into.length > 60) return into;
  const properties = object(schema.properties) ? schema.properties : {};
  for (const [key, child] of Object.entries(properties)) {
    const path = `${prefix}/${key.replace(/~/g, '~0').replace(/\//g, '~1')}`;
    into.push(path);
    pointers(child, path, depth + 1, into);
  }
  return into;
}

/** Nodes a mapping reads through `{$Step}`, which the Runtime adds to the node's dependencies. */
export function referencedSteps(value: unknown, into = new Set<string>(), depth = 0): Set<string> {
  if (depth > 32) return into;
  if (Array.isArray(value)) value.forEach((item) => referencedSteps(item, into, depth + 1));
  else if (object(value)) {
    if ('$Literal' in value || '$Input' in value) return into;
    if (typeof value.$Step === 'string') into.add(value.$Step);
    else Object.values(value).forEach((item) => referencedSteps(item, into, depth + 1));
  }
  return into;
}
