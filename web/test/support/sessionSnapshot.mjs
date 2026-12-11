/** The smallest configuration a Session pins that the Protocol accepts as a SessionSnapshot. */
export const sessionSnapshot = {
  Recipe: {
    Id: 'recipe',
    Revision: 1,
    ModelBinding: { Id: 'binding' },
    Prompts: {},
    Permissions: { AllowedTools: [], RequireApproval: [] },
    Budget: { MaxTurns: 1, MaxOutputTokens: 1, TimeoutSeconds: 1 },
  },
  Binding: {
    Id: 'binding',
    Revision: 1,
    Instance: { Id: 'instance' },
    ProviderModel: 'model',
    ContextTokens: 1,
    MaxOutputTokens: 1,
    Capabilities: [],
    Parameters: {},
  },
  Instance: {
    Id: 'instance',
    Revision: 1,
    Driver: 'driver',
    Endpoint: 'http://127.0.0.1',
    ResourceGroup: 'group',
    MaxConcurrency: 1,
    Parameters: {},
  },
  Prompts: {},
  ToolDefinitions: [],
};
