import { useState, type ReactNode } from 'react';
import { Icon, type IconName } from '../../app/Menu.tsx';
import type { Translate } from '../../l10n.ts';
import { tokens } from '../models/Gallery.tsx';
import { at, object, type Data, type Path } from './editor.ts';
import { Fields, type Context } from './Fields.tsx';
import { RecipePhones } from './RecipePhones.tsx';
import { RecipeDevices } from './RecipeDevices.tsx';
import { RecipePeers } from './RecipePeers.tsx';
import { RecipeSources } from './LayerDetails.tsx';
import { RecipeTools } from './RecipeTools.tsx';
import { PromptSlots } from './PromptSlots.tsx';
import { resolve, type Schema, type Schemas } from './schema.ts';

/** The parts of a recipe, each of which fills the editor by itself. */
const SECTIONS = [
  { key: 'map', icon: 'parts', label: 'recipeTabMap', full: 'mapTitle', fields: [] },
  {
    key: 'model',
    icon: 'spark',
    label: 'mapModel',
    full: 'mapModel',
    fields: ['ModelRoute', 'ModelSelection', 'PinnedControls'],
  },
  {
    key: 'prompts',
    icon: 'text',
    label: 'recipeFieldPrompts',
    full: 'recipeFieldPrompts',
    fields: ['Prompts'],
  },
  { key: 'tools', icon: 'task', label: 'mapTools', full: 'mapTools', fields: ['Permissions'] },
  {
    key: 'capabilities',
    icon: 'eye',
    label: 'mapCapability',
    full: 'recipeCapabilities',
    fields: ['CapabilityBindings', 'PhoneLocator'],
  },
  {
    key: 'skills',
    icon: 'list',
    label: 'mapSkill',
    full: 'recipeSkills',
    fields: ['SkillBindings', 'WorkflowBindings'],
  },
  { key: 'devices', icon: 'device', label: 'recipeTabDevices', full: 'recipeDevices', fields: ['Devices'] },
  { key: 'phones', icon: 'tablet', label: 'phoneNoun', full: 'recipePhones', fields: ['Phones'] },
  { key: 'peers', icon: 'session', label: 'recipeTabPeers', full: 'recipePeers', fields: ['Peers'] },
  { key: 'agents', icon: 'agent', label: 'agents', full: 'agents', fields: ['Agents'] },
  {
    key: 'memory',
    icon: 'memory',
    label: 'mapToolsMemory',
    full: 'mapToolsMemory',
    fields: ['SourceMemory'],
  },
  { key: 'research', icon: 'search', label: 'recipeTabResearch', full: 'researchTitle', fields: ['Research'] },
  { key: 'time', icon: 'clock', label: 'gatewayFieldTimeZone', full: 'gatewayFieldTimeZone', fields: ['TimeZone'] },
  { key: 'limits', icon: 'gauge', label: 'recipeTabLimits', full: 'recipeLimits', fields: ['Budget', 'Compaction'] },
] as const satisfies readonly { key: string; icon: IconName; label: string; full: string; fields: readonly string[] }[];
type Section = (typeof SECTIONS)[number];
/** The parts whose summary is a number, shown on the tab. */
const COUNTED = new Set<Section['key']>(['tools', 'capabilities', 'skills', 'devices', 'phones', 'peers']);

/** The configurations an object of references names, in order. */
const named = (value: unknown, ...inner: string[]): string[] =>
  object(value)
    ? Object.values(value).flatMap((item) => {
        const id = at(item, [...inner, 'Id']);
        return typeof id === 'string' ? [id] : [];
      })
    : [];

const span = (seconds: number) =>
  seconds % 3600 === 0 ? `${seconds / 3600}h` : seconds % 60 === 0 ? `${seconds / 60}m` : `${seconds}s`;

/** What a part of a recipe holds, in a line. */
function summary(section: Section['key'], recipe: Data): string {
  const list = (path: Path) => {
    const value = at(recipe, path);
    return Array.isArray(value) ? value : [];
  };
  const id = (path: Path) => {
    const value = at(recipe, path);
    return typeof value === 'string' ? [value] : [];
  };
  const number = (path: Path, show: (value: number) => string) => {
    const value = at(recipe, path);
    return typeof value === 'number' ? [show(value)] : [];
  };
  const parts: Record<Section['key'], string[]> = {
    map: [],
    model: id(['ModelRoute', 'Id']),
    prompts: [
      ...id(['Prompts', 'System', 'Reference', 'Id']),
      ...list(['Prompts', 'System', 'Parts']).flatMap((part) => [
        ...[at(part, ['Prompt', 'Id']), at(part, ['Document', 'Path'])].filter((name) => typeof name === 'string'),
      ]),
    ],
    tools: [String(list(['Permissions', 'AllowedTools']).length)],
    capabilities: [String(named(recipe.CapabilityBindings).length || '')],
    skills: [String(named(recipe.SkillBindings).length || '')],
    phones: Array.isArray(recipe.Phones) ? [String(recipe.Phones.length)] : [],
    devices: Array.isArray(recipe.Devices) ? [String(recipe.Devices.length)] : [],
    peers: Array.isArray(recipe.Peers) ? [String(recipe.Peers.length)] : [],
    agents: named(at(recipe, ['Agents', 'Bindings'])),
    memory: [...named(at(recipe, ['SourceMemory', 'Bindings']), 'Archive')],
    research: named(at(recipe, ['Research', 'Search'])),
    time: id(['TimeZone']),
    limits: [
      ...number(['Budget', 'MaxTurns'], (value) => `${value}×`),
      ...number(['Budget', 'MaxOutputTokens'], tokens),
      ...number(['Budget', 'TimeoutSeconds'], span),
    ],
  };
  return parts[section].filter(Boolean).join(' · ');
}

/** A recipe, one part at a time: the parts as tabs above the chosen part's fields. */
export function RecipeEditor({
  context,
  schema,
  map,
  focusPhone,
  resolved,
  owner,
  workspaces,
  t,
}: {
  context: Context;
  resolved: Data;
  owner: string;
  workspaces: string[];
  schema: Schemas;
  /** The recipe drawn as a map. */
  map: ReactNode;
  focusPhone?: string | undefined;
  t: Translate;
}) {
  const [chosen, setChosen] = useState<Section['key']>(focusPhone ? 'phones' : 'map');
  const section: Section = SECTIONS.find((item) => item.key === chosen) ?? SECTIONS[0];
  const recipe = resolve(schema.schema, schema.root);
  // Phone and device grants have their own editors. Their mutual-exclusion
  // condition does not change any field in the other tabs.
  const form = object(recipe)
    ? { type: 'object', properties: recipe.properties, required: recipe.required, additionalProperties: false }
    : recipe;
  const properties = object(recipe) && object(recipe.properties) ? recipe.properties : {};
  const keys = [...new Set([...Object.keys(properties), ...Object.keys(context.body)])];
  const placed = new Set<string>(SECTIONS.flatMap((item) => item.fields));
  // What this page does not know of stands with the limits.
  const unplaced = keys.filter((key) => !placed.has(key) && !HIDDEN.has(key));
  const fields = new Set<string>([...section.fields, ...(section.key === 'limits' ? unplaced : [])]);
  const present = (item: Section) => item.fields.some((key) => Object.hasOwn(resolved, key));
  return (
    <div className="recipe-editor">
      <nav className="recipe-parts" aria-label={t('configForm')}>
        {SECTIONS.map((item) => {
          const line = summary(item.key, resolved);
          const invalid = context.errors.some((path) => (item.fields as readonly unknown[]).includes(path[0]));
          const own = context.override && item.fields.some((key) => context.override!.at([key]));
          return (
            <button
              key={item.key}
              type="button"
              aria-current={item.key === section.key || undefined}
              className={item.key !== 'map' && !present(item) ? 'unset' : undefined}
              title={[t(item.full), line].filter(Boolean).join(' · ')}
              onClick={() => setChosen(item.key)}
            >
              <Icon name={item.icon} />
              {t(item.label)}
              {COUNTED.has(item.key) && line && <span className="count">{line}</span>}
              {invalid ? (
                <i className="state-dot bad" />
              ) : (
                own && (
                  <i
                    className="state-dot own"
                    role="img"
                    aria-label={t('recipeOverridden')}
                    title={t('recipeOverridden')}
                  />
                )
              )}
            </button>
          );
        })}
      </nav>
      <div className="recipe-part" data-part={section.key} key={section.key}>
        {(section.key === 'skills' || section.key === 'capabilities' || section.key === 'prompts') && (
          <RecipeSources
            context={context}
            owner={owner}
            workspaces={workspaces}
            field={
              section.key === 'skills'
                ? 'SkillBindings'
                : section.key === 'capabilities'
                  ? 'CapabilityBindings'
                  : 'Instructions'
            }
          />
        )}
        {section.key === 'map' ? (
          map
        ) : section.key === 'tools' ? (
          <RecipeTools context={context} />
        ) : section.key === 'phones' ? (
          <RecipePhones context={context} focusPhone={focusPhone} />
        ) : section.key === 'prompts' ? (
          <PromptSlots context={context} />
        ) : section.key === 'devices' ? (
          <RecipeDevices context={context} />
        ) : section.key === 'peers' ? (
          <RecipePeers context={context} />
        ) : (
          <Fields
            context={context}
            schema={form as Schema}
            root={plain(schema.root)}
            omit={keys.filter((key) => !fields.has(key))}
          />
        )}
      </div>
    </div>
  );
}
const HIDDEN = new Set(['Without', 'Display', 'Id', 'Revision', 'ModelBindings', 'ModelRoutes']);

/** The schema with a choice between optional fields left to the Host, so that the form shows them all. */
function plain(root: Schema): Schema {
  if (!object(root) || !object(root.$defs)) return root;
  const defs: Data = root.$defs;
  if (!object(defs.SourceMemoryPolicy)) return root;
  const { anyOf: _, ...policy } = defs.SourceMemoryPolicy;
  return { ...root, $defs: { ...defs, SourceMemoryPolicy: policy } } as Schema;
}
