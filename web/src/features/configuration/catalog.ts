import { services } from './services.ts';
import { capabilities } from '../research/client.ts';
import { list, send, type Page } from '../gateway/client.ts';
import { directory as listPhones } from '../devices/phoneDirectory.ts';
import { screensManaged, targets as listScreens } from '../devices/screenDirectory.ts';
import { devices as listDevices } from '../folders/folders.ts';
import { ConfigurationKinds, type DriverCatalog, type WorkflowNodeList } from '@armillary/protocol';
import { supports, type Api, type Feature } from '../../api.ts';
import { route } from '../../routes.ts';
import { revisions } from './publishing.ts';
import { validate } from '../../protocol.ts';
import type { Kind, Data } from './editor.ts';
import type { Catalog } from './schema.ts';

export const kinds: readonly Kind[] = ConfigurationKinds.map(([kind]) => kind);
// A kind the Host serves only with a feature. Without it the kind lists as empty.
const kindFeatures: Partial<Record<Kind, Feature>> = {
  RecipeFamilies: 'NamedRecipeBranches',
  GlobalSettings: 'LayeredSettings',
  UserSettings: 'LayeredSettings',
  WorkspaceSettings: 'LayeredSettings',
  ResearchScopes: 'ResearchProviders',
  SearchInstances: 'ResearchProviders',
  SearchRecipes: 'ResearchProviders',
  MemoryArchives: 'SourceBackedMemory',
  Hooks: 'AgentHooks',
};

const instanceDependencies = new Set<Kind>(['Instances', 'Bindings', 'Capabilities', 'CapabilityBindings']);

// Routes are used by both the recipe editor and model replacement.
async function gatewayRoutes(api: Api, signal: AbortSignal) {
  const routes: Data[] = [];
  let after: string | undefined;
  do {
    signal.throwIfAborted();
    const page = await send<Page>(api, list('Routes', after), signal);
    routes.push(...page.Items.map((item) => item.Value as unknown as Data));
    after = page.NextId;
  } while (after);
  return routes;
}

export async function loadCatalog(api: Api, instances: boolean, signal: AbortSignal): Promise<Catalog> {
  const [directory, drivers, nodes, research, devices, phones, screens, routes, tools, ...lists] = await Promise.all([
    instances ? services(api) : undefined,
    api.request(route('ListDrivers'), undefined, {}, { signal }),
    !instances && supports(api, 'WorkflowComposition')
      ? api.request(route('ListWorkflowNodes'), undefined, {}, { signal })
      : { Items: [] },
    !instances && supports(api, 'ResearchProviders') ? capabilities(api) : null,
    instances ? [] : listDevices(api).catch(() => []),
    !instances && supports(api, 'PhoneResources') && api.holds('Phones:Read')
      ? listPhones(api)
          .then((d) => d.Items)
          .catch(() => undefined)
      : undefined,
    !instances && screensManaged(api) ? listScreens(api).catch(() => undefined) : undefined,
    gatewayRoutes(api, signal),
    instances ? [] : api.request(route('ToolDefinitions'), undefined, {}, { signal }),
    ...kinds.map((kind) => {
      if (instances && !instanceDependencies.has(kind)) return [];
      const feature = kindFeatures[kind];
      return feature && !supports(api, feature) ? [] : revisions(api, kind, signal);
    }),
  ]);
  if (!Array.isArray(tools)) throw new Error('ToolDefinitions');
  for (const tool of tools) validate('ToolDefinition', tool);
  validate('DriverCatalog', drivers);
  validate('WorkflowNodeList', nodes);
  const configs = Object.fromEntries(kinds.map((kind, i) => [kind, lists[i]])) as Catalog['configs'];
  return {
    promptLanguageVariants: supports(api, 'PromptLanguageVariants'),
    directory,
    drivers: (drivers as DriverCatalog).Items,
    nodes: (nodes as WorkflowNodeList).Items,
    configs,
    tools,
    research,
    routes,
    devices,
    phones,
    screens,
  };
}
