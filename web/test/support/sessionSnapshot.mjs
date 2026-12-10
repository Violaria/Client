/** The smallest configuration a Session pins that the Protocol accepts as a SessionSnapshot. */
export const sessionSnapshot = {
  recipe: {
    id: 'recipe',
    revision: 1,
    modelBinding: { id: 'binding', revision: 1 },
    prompts: {},
    permissions: { allowedTools: [], requireApproval: [] },
    budget: { maxTurns: 1, maxOutputTokens: 1, timeoutSeconds: 1 },
  },
  binding: {
    id: 'binding',
    revision: 1,
    instance: { id: 'instance', revision: 1 },
    providerModel: 'model',
    contextTokens: 1,
    maxOutputTokens: 1,
    capabilities: [],
    parameters: {},
  },
  instance: {
    id: 'instance',
    revision: 1,
    driver: 'driver',
    endpoint: 'http://127.0.0.1',
    resourceGroup: 'group',
    maxConcurrency: 1,
    parameters: {},
  },
  prompts: {},
  toolDefinitions: [],
};
