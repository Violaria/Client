/**
 * A recipe family edited one member at a time. The root is a full recipe; each branch is a JSON Merge Patch over the
 * root, so a branch shows the root's values until it overrides them. Lists are replaced whole, as the Host merges them.
 */
import { at, object, type Data, type Path, type Buffer } from './editor.ts';

/** The root member of a family. */
export const ROOT = 'Root';
/** How the root member is shown; its stored name stays `Root`. */
export const memberName = (name: string) => (name === ROOT ? 'ROOT' : name);
/** Names a branch may take: the `RecipeFamily` property names of the Protocol. */
export const BRANCH_NAME = /^[^@/\s\x00-\x1f\x7f]{1,128}$/u;

export interface Member {
  /** `root`, or the name of a branch. */
  name: string;
  /** The name a session chooses: `DeepSeek@root`, `DeepSeek@Coding`. */
  label: string;
}

export function members(family: Data): Member[] {
  const id = String(family.Id ?? '');
  const branches = object(family.Branches) ? Object.keys(family.Branches).sort((a, b) => a.localeCompare(b)) : [];
  return [ROOT, ...branches].map((name) => ({ name, label: `${id}@${name === ROOT ? 'root' : name}` }));
}

/** RFC 7386: the result of applying `patch` to `target`. */
export function mergePatch(target: unknown, patch: unknown): unknown {
  if (!object(patch)) return patch;
  const result: Data = object(target) ? { ...target } : {};
  for (const [key, value] of Object.entries(patch)) {
    if (value === null) delete result[key];
    else result[key] = mergePatch(result[key], value);
  }
  return result;
}

/** The recipe a member resolves to. */
export function effective(family: Data, member: string): Data {
  const root = object(family.Root) ? family.Root : {};
  if (member === ROOT) return root;
  const patch = object(family.Branches) ? family.Branches[member] : undefined;
  const base = { ...root };
  if (object(root.Prompts) && object(patch) && object(patch.Prompts)) {
    const prompts = { ...root.Prompts };
    for (const [name, slot] of Object.entries(patch.Prompts)) {
      if (object(slot) && (slot.Mode === 'None' || (object(slot.Reference) && slot.Reference.Id !== undefined))) {
        const slot = prompts[name];
        if (object(slot)) {
          const { Reference: _reference, ...rest } = slot;
          prompts[name] = rest;
        }
      }
    }
    base.Prompts = prompts;
  }
  return mergePatch(base, patch ?? {}) as Data;
}

/** Where a member keeps its own values in the family document. */
export function memberBase(member: string): Path {
  return member === ROOT ? [ROOT] : ['Branches', member];
}

function nest(path: Path, value: unknown): unknown {
  return path.reduceRight<unknown>((inner, key) => ({ [key]: inner }), value);
}

/** The shortest prefix of `path` whose value in `value` is a list: a branch must replace that list whole. */
function listPrefix(value: unknown, path: Path): Path | undefined {
  for (let i = 1; i < path.length; i++) if (Array.isArray(at(value, path.slice(0, i)))) return path.slice(0, i);
  return undefined;
}

/** Writes to the family document a member's edit; `write` sets a value at a family path. */
export interface FamilyWriter {
  set: (path: Path, value: unknown) => void;
  remove: (path: Path) => void;
}

/** The edits of one member, translated to edits of the family document. */
export function memberEdits(family: Data, member: string, write: FamilyWriter) {
  const base = memberBase(member);
  const shown = effective(family, member);
  // Set `value` at `path` of the branch patch, creating the objects on the way.
  function patch(path: Path, value: unknown) {
    let depth = 0;
    while (depth < path.length && object(at(family, [...base, ...path.slice(0, depth + 1)]))) depth++;
    if (depth === path.length) write.set([...base, ...path], value);
    else if (!object(at(family, [...base, ...path.slice(0, depth)])))
      write.set([...base, ...path.slice(0, depth)], nest(path.slice(depth), value));
    else write.set([...base, ...path.slice(0, depth + 1)], nest(path.slice(depth + 1), value));
  }
  function set(path: Path, value: unknown) {
    if (member === ROOT) return write.set([...base, ...path], value);
    const list = listPrefix(shown, path);
    if (list) {
      const whole = structuredClone(at(shown, list)) as unknown[];
      return patch(list, replace(whole, path.slice(list.length), value));
    }
    patch(path, value);
  }
  function remove(path: Path) {
    if (member === ROOT) return write.remove([...base, ...path]);
    const list =
      listPrefix(shown, path) ?? (Array.isArray(at(shown, path.slice(0, -1))) ? path.slice(0, -1) : undefined);
    if (list) {
      const whole = structuredClone(at(shown, list)) as unknown[];
      return patch(list, drop(whole, path.slice(list.length)));
    }
    // A value the root sets is removed by the branch with null; one only the branch adds is simply dropped.
    if (at(effective(family, ROOT), path) !== undefined) patch(path, null);
    else write.remove([...base, ...path]);
  }
  function append(path: Path, value: unknown) {
    const list = at(shown, path);
    set(path, [...(Array.isArray(list) ? list : []), value]);
  }
  return { body: shown, set, remove, append };
}

function replace(value: unknown, path: Path, next: unknown): unknown {
  if (!path.length) return next;
  const [key, ...rest] = path;
  if (Array.isArray(value)) return value.map((item, i) => (i === key ? replace(item, rest, next) : item));
  const record = object(value) ? value : {};
  return { ...record, [String(key)]: replace(record[String(key)], rest, next) };
}
function drop(value: unknown, path: Path): unknown {
  const [key, ...rest] = path;
  if (rest.length === 0)
    return Array.isArray(value)
      ? value.filter((_, i) => i !== key)
      : Object.fromEntries(Object.entries(value as Data).filter(([k]) => k !== key));
  if (Array.isArray(value)) return value.map((item, i) => (i === key ? drop(item, rest) : item));
  return { ...(value as Data), [String(key)]: drop((value as Data)[String(key)], rest) };
}

/** The fields a branch sets itself, with the value it gives each. Removal shows as null. */
export function overrides(family: Data, member: string): { path: Path; value: unknown }[] {
  if (member === ROOT) return [];
  const patch = object(family.Branches) ? family.Branches[member] : undefined;
  const rows: { path: Path; value: unknown }[] = [];
  const walk = (value: unknown, path: Path) => {
    if (object(value) && Object.keys(value).length && object(at(effective(family, ROOT), path) ?? {}))
      for (const [key, inner] of Object.entries(value)) walk(inner, [...path, key]);
    else if (path.length) rows.push({ path, value });
  };
  walk(patch ?? {}, []);
  return rows;
}

/** Buffers and errors of the family, seen from one member. */
export function memberView(member: string, buffers: Record<string, Buffer>, errors: Path[]) {
  const base = memberBase(member);
  const inside = (path: Path) => base.every((key, i) => path[i] === key);
  return {
    buffers: Object.fromEntries(
      Object.values(buffers)
        .filter((buffer) => inside(buffer.path))
        .map((buffer) => {
          const path = buffer.path.slice(base.length);
          return [JSON.stringify(path), { ...buffer, path }];
        }),
    ),
    errors: errors.filter(inside).map((path) => path.slice(base.length)),
  };
}

/** Why a new branch name is refused, or undefined when it can be used. */
export function branchNameProblem(
  family: Data,
  name: string,
): 'recipeBranchNameInvalid' | 'recipeBranchNameTaken' | undefined {
  if (!BRANCH_NAME.test(name) || [...name].length > 128 || name.toLowerCase() === ROOT.toLowerCase())
    return 'recipeBranchNameInvalid';
  if (object(family.Branches) && Object.hasOwn(family.Branches, name)) return 'recipeBranchNameTaken';
  return undefined;
}
