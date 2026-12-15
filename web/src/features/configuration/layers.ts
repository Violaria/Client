import { object, type Data } from './editor.ts';
import { members, effective } from './family.ts';
import { newest, type Catalog } from './schema.ts';

const bindings = ['SkillBindings', 'CapabilityBindings'] as const;
type Field = (typeof bindings)[number];
type Entry = { field: Field | 'Instructions' | 'Permissions'; name: string; source: string };
const record = (data: unknown): Data => (object(data) ? data : {});
const key = (field: string, name: string) => JSON.stringify([field, name]);

/** The configuration-only preview. Files are known only when the Host freezes a Session. */
export function sources(global: Data, user: Data, recipe: Data, workspace: Data): Entry[] {
  const items = new Map<string, Entry>();
  for (const [source, layer] of [
    ['Global', global],
    ['User', user],
    ['Recipe', recipe],
    ['Workspace', workspace],
  ] as const) {
    for (const field of bindings) {
      const drops = record(layer.Without)[field === 'SkillBindings' ? 'Skills' : field];
      if (Array.isArray(drops))
        for (const [id, item] of items) {
          if (item.field === field && (drops.includes('*') || drops.includes(item.name))) items.delete(id);
        }
      for (const name of Object.keys(record(layer[field]))) items.set(key(field, name), { field, name, source });
    }
    const system = record(record(layer.Prompts).System);
    if (layer.Instructions || system.Mode === 'Reference')
      items.set(key('Instructions', source), {
        field: 'Instructions',
        name: String(record(system.Reference).Id ?? layer.Id ?? ''),
        source,
      });
    if (layer.Permissions && source === 'Global')
      items.set(key('Permissions', source), { field: 'Permissions', name: '', source });
  }
  return [...items.values()];
}

export function reach(configs: Catalog['configs'], draft: Data, owner: string, places: string[]) {
  const global = newest(configs.GlobalSettings)[0] ?? {};
  const user = newest(configs.UserSettings).find((item) => item.Id === owner) ?? {};
  const workspaces = newest(configs.WorkspaceSettings);
  const families = newest(configs.RecipeFamilies);
  const recipes = families.flatMap((family) =>
    members(family).map((member) => ({ id: member.label, body: effective(family, member.name) })),
  );
  for (const body of newest(configs.Recipes)) {
    const id = String(body.Id);
    if (!families.some((f) => f.Id === id || id.startsWith(f.Id + '@'))) recipes.push({ id, body });
  }
  // Retain deleted global entries in the preview until their removal is published.
  const result = new Map<string, { entry: Entry; targets: Map<string, string[]> }>();
  for (const layer of [global, draft]) {
    for (const entry of sources(layer, {}, {}, {}))
      result.set(key(entry.field, entry.name), { entry, targets: new Map() });
  }
  const combined = {
    ...global,
    ...draft,
    ...Object.fromEntries(bindings.map((field) => [field, { ...record(global[field]), ...record(draft[field]) }])),
  };
  for (const place of new Set([...places, ...workspaces.map((item) => String(item.Id))])) {
    const workspace = workspaces.find((item) => item.Id === place) ?? {};
    for (const { id, body } of recipes) {
      for (const entry of sources(combined, user, body, workspace)) {
        if (entry.source !== 'Global') continue;
        const targets = result.get(key(entry.field, entry.name))?.targets;
        if (!targets) continue;
        if (!targets.has(place)) targets.set(place, []);
        targets.get(place)!.push(id);
      }
    }
  }
  return [...result.values()];
}

/** Show a shared destination list once, even when all aliases reach the same recipes. */
export function destinations(rows: ReturnType<typeof reach>) {
  const grouped = new Map<string, { entries: Map<Entry['field'], string[]>; targets: Map<string[], string[]> }>();
  for (const { entry, targets } of rows) {
    const id = JSON.stringify([...targets]);
    let group = grouped.get(id);
    if (!group) {
      const places = new Map<string[], string[]>();
      for (const [place, recipes] of targets) {
        const list =
          [...places.keys()].find(
            (ids) => ids.length === recipes.length && ids.every((name, i) => name === recipes[i]),
          ) ?? recipes;
        places.set(list, [...(places.get(list) ?? []), place]);
      }
      group = { entries: new Map(), targets: places };
      grouped.set(id, group);
    }
    group.entries.set(entry.field, [...(group.entries.get(entry.field) ?? []), entry.name]);
  }
  return [...grouped.values()];
}

/** Toggle one inherited alias, or every alias including future ones. */
export function exclusions(names: string[], dropped: string[], alias?: string): string[] {
  if (alias === undefined) return dropped.length ? [] : ['*'];
  if (dropped.includes('*')) return names.filter((name) => name !== alias);
  return dropped.includes(alias) ? dropped.filter((name) => name !== alias) : [...dropped, alias];
}

/** The map and tab counters show the current account's inherited bindings.
 * The form still writes only the recipe's own references. */
export function boundRecipe(configs: Catalog['configs'], owner: string, recipe: Data): Data {
  const global = newest(configs.GlobalSettings ?? [])[0] ?? {};
  const user = newest(configs.UserSettings ?? []).find((item) => item.Id === owner) ?? {};
  const result = { ...recipe };
  const entries = sources(global, user, recipe, {});
  for (const field of bindings) {
    const all = entries.filter((entry) => entry.field === field);
    if (all.length)
      result[field] = Object.fromEntries(
        all.map(({ source, name }) => [
          name,
          record((source === 'Global' ? global : source === 'User' ? user : recipe)[field])[name],
        ]),
      );
  }
  return result;
}
