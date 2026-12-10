/**
 * Which recipes may search which knowledge bases. A recipe searches a base it binds as a capability, with the
 * KnowledgeSearch tool among its tools; the functions here keep the two in step.
 */
import { memberEdits, members, effective } from '../configuration/family.ts';
import { object, put, type Data, type Path } from '../configuration/editor.ts';

export interface Ref {
  id: string;
  revision: number;
}
const TOOL = 'KnowledgeSearch';
const TOOLS: Path = ['permissions', 'allowedTools'];

const refOf = (value: unknown): Ref | undefined =>
  object(value) && typeof value.id === 'string' ? { id: value.id, revision: Number(value.revision) } : undefined;
function bindings(recipe: Data): [string, Ref][] {
  return Object.entries(object(recipe.capabilityBindings) ? recipe.capabilityBindings : {}).flatMap(([name, value]) => {
    const ref = refOf(value);
    return ref ? [[name, ref] as [string, Ref]] : [];
  });
}
function tools(recipe: Data): string[] {
  const listed = object(recipe.permissions) ? recipe.permissions.allowedTools : undefined;
  return Array.isArray(listed) ? listed.map(String) : [];
}
function without(value: unknown, path: Path): unknown {
  const [key, ...rest] = path;
  if (!object(value) || key === undefined || !Object.hasOwn(value, key)) return value;
  if (rest.length) return { ...value, [key]: without(value[key], rest) };
  return Object.fromEntries(Object.entries(value).filter(([name]) => name !== key));
}

/** The recipes of a family that may search a base, by the name of each. */
export function granted(family: Data, base: string): string[] {
  return members(family)
    .filter(({ name }) => {
      const recipe = effective(family, name);
      return tools(recipe).includes(TOOL) && bindings(recipe).some(([, ref]) => ref.id === base);
    })
    .map(({ label }) => label);
}

/**
 * The family whose recipes named in `wanted` may search `base` at its given revision, and whose others may not.
 * `bases` are the IDs of every knowledge base: a recipe left without one gives up the tool.
 */
export function withGrants(family: Data, base: Ref, wanted: ReadonlySet<string>, bases: ReadonlySet<string>): Data {
  let next = family;
  const edit = (member: string, change: (edits: ReturnType<typeof memberEdits>) => void) =>
    change(
      memberEdits(next, member, {
        set: (path, value) => {
          next = put(next, path, value) as Data;
        },
        remove: (path) => {
          next = without(next, path) as Data;
        },
      }),
    );
  // The root comes first, so a branch is compared with what it then inherits.
  for (const { name, label } of members(family)) {
    const recipe = effective(next, name);
    const bound = bindings(recipe);
    const own = bound.find(([, ref]) => ref.id === base.id);
    if (wanted.has(label)) {
      if (own?.[1].revision !== base.revision) {
        const taken = new Set(bound.map(([alias]) => alias));
        let alias = own?.[0] ?? base.id.charAt(0).toLowerCase() + base.id.slice(1);
        if (!own) while (taken.has(alias)) alias = `${alias}2`;
        edit(name, (edits) => edits.set(['capabilityBindings', alias], { ...base }));
      }
      if (!tools(recipe).includes(TOOL)) edit(name, (edits) => edits.append(TOOLS, TOOL));
    } else if (own) {
      edit(name, (edits) => edits.remove(['capabilityBindings', own[0]]));
      const index = tools(recipe).indexOf(TOOL);
      if (index >= 0 && !bound.some(([, ref]) => ref.id !== base.id && bases.has(ref.id)))
        edit(name, (edits) => edits.remove([...TOOLS, index]));
    }
  }
  return next;
}
