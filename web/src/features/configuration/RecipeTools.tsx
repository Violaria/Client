import { driverName } from './instanceName.ts';
import { useState } from 'react';
import { Icon, type IconName } from '../../app/Menu.tsx';
import { KIND_LABELS, providerTools } from '../conversation/nativeTools.ts';
import { TOOL_GROUPS, toolGroup, type ToolGroup } from './composition.ts';
import { at, object, type Data } from './editor.ts';
import type { Context } from './Fields.tsx';

const groupKeys = {
  Files: 'mapToolsFiles',
  Execution: 'mapToolsExecution',
  Capabilities: 'mapToolsCapabilities',
  Memory: 'mapToolsMemory',
  Agents: 'mapToolsAgents',
  Schedule: 'mapToolsSchedule',
  Web: 'mapToolsWeb',
  Other: 'mapToolsOther',
} as const satisfies Record<ToolGroup, string>;

const strings = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : [];

/** The tools any saved recipe allows: those a recipe can be given. */
function knownTools(context: Context): string[] {
  const { Recipes = [], RecipeFamilies = [] } = context.catalog.configs as Record<string, Data[] | undefined>;
  return [
    ...Recipes,
    ...RecipeFamilies.flatMap((family) => [
      family.Root,
      ...(object(family.Branches) ? Object.values(family.Branches) : []),
    ]),
  ].flatMap((recipe) => strings(at(recipe, ['Permissions', 'AllowedTools'])));
}

/** A mark on a tool that is switched on or off. */
function Mark({ icon, label, on, toggle }: { icon: IconName; label: string; on: boolean; toggle: () => void }) {
  return (
    <button type="button" className="tool-mark" aria-pressed={on} aria-label={label} title={label} onClick={toggle}>
      <Icon name={icon} />
    </button>
  );
}

/** The tools of a recipe as tiles: which it may use, which ask first, and which are read only when searched for. */
export function RecipeTools({ context }: { context: Context }) {
  const { t } = context;
  const [name, setName] = useState('');
  const value = at(context.body, ['Permissions']);
  const permissions = object(value) ? value : {};
  const allowed = strings(permissions.AllowedTools);
  const asking = strings(permissions.RequireApproval);
  const deferred = strings(permissions.DeferredTools);
  const grants = (Array.isArray(permissions.NativeTools) ? permissions.NativeTools : []).filter(object);
  const [added, setAdded] = useState<string[]>([]);
  const all = [...new Set([...allowed, ...knownTools(context), ...added])];
  // One write for the whole policy: a branch that sets two fields of it apart would lose the first.
  const write = (change: Data) => {
    const keys = Object.keys(change);
    if (keys.length === 1) context.set(['Permissions', keys[0]!], change[keys[0]!]);
    else context.set(['Permissions'], { ...permissions, ...change });
  };
  const without = (list: string[], tool: string) => list.filter((item) => item !== tool);
  const allow = (tool: string) => {
    if (!allowed.includes(tool)) return write({ AllowedTools: [...allowed, tool] });
    setAdded((was) => [...was, tool]);
    write({
      AllowedTools: without(allowed, tool),
      ...(asking.includes(tool) ? { RequireApproval: without(asking, tool) } : {}),
      ...(deferred.includes(tool) ? { DeferredTools: without(deferred, tool) } : {}),
    });
  };
  const mark = (key: 'RequireApproval' | 'DeferredTools', list: string[], tool: string) =>
    write({ [key]: list.includes(tool) ? without(list, tool) : [...list, tool] });
  const granted = (driver: string, tool: string) =>
    grants.some((grant) => grant.Driver === driver && grant.Tool === tool);
  const grant = (driver: string, tool: string) =>
    write({
      NativeTools: granted(driver, tool)
        ? grants.filter((item) => item.Driver !== driver || item.Tool !== tool)
        : [...grants, { Driver: driver, Tool: tool }],
    });
  return (
    <div className="recipe-tools">
      {TOOL_GROUPS.map((group) => {
        const tools = all.filter((tool) => toolGroup(tool) === group);
        if (!tools.length) return null;
        return (
          <section key={group}>
            <h3>{t(groupKeys[group])}</h3>
            <div className="tool-tiles">
              {tools.map((tool) => {
                const on = allowed.includes(tool);
                return (
                  <div key={tool} className={on ? 'tool-tile on' : 'tool-tile'}>
                    <button type="button" className="tool-name" aria-pressed={on} onClick={() => allow(tool)}>
                      {tool}
                    </button>
                    {on && (
                      <>
                        <Mark
                          icon="shield"
                          label={t('fieldRequireApproval')}
                          on={asking.includes(tool)}
                          toggle={() => mark('RequireApproval', asking, tool)}
                        />
                        <Mark
                          icon="search"
                          label={t('recipeToolDeferred')}
                          on={deferred.includes(tool)}
                          toggle={() => mark('DeferredTools', deferred, tool)}
                        />
                      </>
                    )}
                  </div>
                );
              })}
              {group === 'Other' && (
                <input
                  className="tool-add"
                  value={name}
                  spellCheck={false}
                  placeholder={t('configAddItem')}
                  aria-label={t('configAddItem')}
                  onChange={(event) => setName(event.target.value.trim())}
                  onKeyDown={(event) => {
                    if (event.key !== 'Enter' || !name) return;
                    event.preventDefault();
                    if (!allowed.includes(name)) allow(name);
                    setName('');
                  }}
                />
              )}
            </div>
          </section>
        );
      })}
      {Object.entries(providerTools(context.catalog.drivers)).map(([driver, tools]) => (
        <section key={driver}>
          <h3>{driverName(driver)}</h3>
          <div className="tool-tiles">
            {tools.map((tool) => {
              const on = granted(driver, tool.Name);
              return (
                <div key={tool.Name} className={on ? 'tool-tile on' : 'tool-tile'}>
                  <button
                    type="button"
                    className="tool-name"
                    aria-pressed={on}
                    title={tool.Name}
                    onClick={() => grant(driver, tool.Name)}
                  >
                    {t(KIND_LABELS[tool.Kind])}
                  </button>
                </div>
              );
            })}
          </div>
        </section>
      ))}
    </div>
  );
}
