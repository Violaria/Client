import { PromptLanguageChoice, promptSelection } from './PromptLanguages.tsx';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import { KIND_LABELS, declaredToolName, providerTools } from '../conversation/nativeTools.ts';
import { Fragment, useEffect, useId, useState } from 'react';
import type { ReactNode } from 'react';
import type { Translate } from '../../l10n.ts';
import type { Kind, Data, Path, Buffer } from './editor.ts';
import { object, at, equal } from './editor.ts';
import { resolve, shape, specialized, reference, initial, newest, modelRouteChoices } from './schema.ts';
export { newest } from './schema.ts';
import type { Schemas, Schema, Catalog } from './schema.ts';
import { aliasRule, knownProfiles, modelDriver, profileName } from './model.ts';
import { primaryRoute } from '../gateway/recipe.ts';
import { Select } from '../../app/Select.tsx';
import { RETRIEVAL } from './knowledge.ts';
const labels = {
  allowedDomains: 'fieldAllowedDomains',
  blockedDomains: 'fieldBlockedDomains',
  allowedPorts: 'fieldAllowedPorts',
  maxRedirects: 'fieldMaxRedirects',
  maxResults: 'fieldMaxResults',
  timeoutMs: 'fieldTimeoutMs',
  provider: 'fieldProvider',
  providerModel: 'fieldProviderModel',
  delegates: 'fieldDelegates',
  skillAliases: 'fieldSkillAliases',
  controls: 'fieldControls',
  default: 'fieldDefault',
  minimum: 'fieldMinimum',
  maximum: 'fieldMaximum',
  values: 'fieldValues',
  native: 'fieldNative',
  path: 'fieldPath',
  whenTrue: 'fieldWhenTrue',
  whenFalse: 'fieldWhenFalse',
  expression: 'fieldExpression',
  pointer: 'fieldPointer',
  arguments: 'fieldArguments',
  keys: 'fieldKeys',
  key: 'fieldKey',
  index: 'fieldIndex',
  binding: 'fieldBinding',
  schema: 'fieldSchema',
  idleTimeoutSeconds: 'fieldIdleTimeout',
  maxIterations: 'fieldMaxIterations',
  stateSchema: 'fieldStateSchema',
  failurePolicy: 'fieldFailurePolicy',
  retryOn: 'fieldRetryOn',
  initialDelayMilliseconds: 'fieldInitialDelay',
  maxDelayMilliseconds: 'fieldMaxDelay',
  modelDefaults: 'modelDefaults',
  recipe: 'modelRecipeOptions',
  profile: 'modelProfile',
  aliases: 'modelAliases',
  catalogRevision: 'modelCatalogRevision',
  remove: 'modelRemove',
  requestOptions: 'modelRequestOptions',
  headers: 'modelHeaders',
  removeHeaders: 'modelRemoveHeaders',
  query: 'modelQuery',
  name: 'modelQueryName',
  value: 'modelRequestValue',
  prefix: 'modelSecretPrefix',
  runOverridePaths: 'modelRunOverrides',
  candidateSelection: 'modelSelection',
  research: 'researchTitle',
  fetchScope: 'researchScopes',
  nativeParameters: 'researchParameters',
  egressRef: 'researchEgress',
  maxRequests: 'researchRequestLimit',
  maxWireBytes: 'researchWireLimit',
  maxDecodedBytes: 'researchDecodedLimit',
  maxTextBytes: 'researchTextLimit',
  allowedOrigins: 'researchOrigins',
  publicWeb: 'researchPublicWeb',
  allowedOverrides: 'researchOverrides',
  sourceMemory: 'sourceMemoryTitle',
  sourceMemoryPrompt: 'sourceMemoryTitle',
  archive: 'sourceMemoryArchives',
  identity: 'sourceMemoryScope',
  authority: 'sourceMemoryScope',
  spaceId: 'sourceMemorySourceId',
  scope: 'sourceMemoryScope',
  maxVersions: 'memoryDocuments',
  contributions: 'sourceMemoryTransfer',
  recall: 'sourceMemorySearch',
  memory: 'memoryPolicy',
  bindings: 'memoryBindings',
  space: 'memorySpace',
  writable: 'memoryWritable',
  store: 'memoryStore',
  retriever: 'memoryRetriever',
  namespace: 'memoryNamespace',
  workspaceIds: 'memoryWorkspaces',
  maxDocumentBytes: 'memoryDocumentBytes',
  maxTotalBytes: 'memoryTotalBytes',
  maxDocuments: 'memoryDocuments',
  storeParameters: 'memoryStoreParameters',
  retrievalParameters: 'memoryRetrievalParameters',
  indexMaxLines: 'memoryIndexLines',
  indexMaxBytes: 'memoryIndexBytes',
  chunked: 'chunkedCompact',
  maxCalls: 'chunkedMaxCalls',
  maxTotalOutputTokens: 'chunkedMaxOutput',
  maxSourceBytes: 'chunkedMaxSource',
  automatic: 'automaticCompact',
  headroomTokens: 'automaticCompactHeadroom',
  maxAttemptsPerRun: 'automaticCompactAttempts',
  maxConsecutiveFailures: 'automaticCompactFailures',
  compaction: 'compact',
  keepRecentRounds: 'compactKeepRounds',
  maxSummaryTokens: 'compactMaxTokens',
  summaryRoute: 'compactSummaryRoute',
  contextMeter: 'fieldContextMeter',
  userInvocable: 'fieldUserInvocable',
  emptyArgumentsContent: 'fieldEmptyArgumentsContent',
  skillBindings: 'fieldSkillBindings',
  description: 'fieldDescription',
  argumentNames: 'fieldArgumentNames',
  argumentHint: 'fieldArgumentHint',
  disableModelInvocation: 'fieldDisableModelInvocation',
  seconds: 'fieldWaitSeconds',
  signal: 'workflowSignalName',
  modelBindings: 'fieldModelBindings',
  tools: 'fieldTools',
  tool: 'activityTool',
  prompt: 'prompt',
  maxTokensPerTurn: 'fieldMaxTokensPerTurn',
  workflow: 'fieldChildWorkflow',
  maxItems: 'fieldMaxItems',
  workflowBindings: 'fieldWorkflowBindings',
  nodes: 'fieldNodes',
  kind: 'kind',
  config: 'fieldNodeConfig',
  input: 'workflowInput',
  output: 'workflowOutput',
  dependsOn: 'fieldDependencies',
  when: 'fieldCondition',
  maxAttempts: 'fieldMaxAttempts',
  maxConcurrent: 'fieldMaxConcurrency',
  id: 'fieldId',
  revision: 'fieldRevision',
  driver: 'fieldDriver',
  endpoint: 'fieldEndpoint',
  secretRef: 'fieldSecretRef',
  displayName: 'fieldDisplayName',
  resourceGroup: 'fieldResourceGroup',
  maxConcurrency: 'fieldMaxConcurrency',
  parameters: 'fieldParameters',
  model: 'fieldModel',
  instance: 'fieldInstance',
  contextTokens: 'fieldContextTokens',
  maxOutputTokens: 'fieldMaxOutputTokens',
  capabilities: 'fieldCapabilities',
  capability: 'fieldCapability',
  modelBinding: 'fieldModelBinding',
  modelRoute: 'fieldModelRoute',
  capabilityBindings: 'fieldCapabilityBindings',
  prompts: 'fieldPrompts',
  permissions: 'fieldPermissions',
  budget: 'fieldBudget',
  allowedTools: 'fieldAllowedTools',
  requireApproval: 'fieldRequireApproval',
  maxTurns: 'fieldMaxTurns',
  timeoutSeconds: 'fieldTimeout',
  maxOutputBytes: 'fieldOutputBytes',
  content: 'fieldContent',
  variables: 'fieldVariables',
  mode: 'fieldMode',
  reference: 'fieldReference',
  version: 'fieldVersion',
  streaming: 'fieldStreaming',
  sideEffect: 'fieldSideEffect',
  inputSchema: 'fieldInputSchema',
  outputSchema: 'fieldOutputSchema',
  parametersSchema: 'fieldParametersSchema',
} as const;
/** Field names of the gateway configurations. */
const gatewayLabels = {
  kind: 'gatewayFieldKind',
  reference: 'gatewayFieldReference',
  enabled: 'gatewayFieldEnabled',
  aliases: 'gatewayFieldAliases',
  strategy: 'gatewayFieldStrategy',
  policy: 'gatewayFieldPolicy',
  requirements: 'gatewayFieldRequirements',
  profiles: 'gatewayFieldProfiles',
  continuationFormats: 'gatewayFieldContinuationFormats',
  minimumContextTokens: 'gatewayFieldMinimumContextTokens',
  embeddingFingerprint: 'gatewayFieldEmbeddingFingerprint',
  candidates: 'gatewayFieldCandidates',
  target: 'gatewayFieldTarget',
  priority: 'gatewayFieldPriority',
  weight: 'gatewayFieldWeight',
  retry: 'gatewayFieldRetry',
  allowFallback: 'gatewayFieldAllowFallback',
  backoffMs: 'gatewayFieldBackoffMs',
  maxQueueMs: 'gatewayFieldMaxQueueMs',
  maxQueued: 'gatewayFieldMaxQueued',
  quotaGroup: 'gatewayFieldQuotaGroup',
  circuit: 'gatewayFieldCircuit',
  windowSeconds: 'gatewayFieldWindowSeconds',
  cooldownMs: 'gatewayFieldCooldownMs',
  minimumSamples: 'gatewayFieldMinimumSamples',
  errorPercent: 'gatewayFieldErrorPercent',
  probe: 'gatewayFieldProbe',
  intervalSeconds: 'gatewayFieldIntervalSeconds',
  metric: 'gatewayFieldMetric',
  unit: 'gatewayFieldUnit',
  currency: 'gatewayFieldCurrency',
  pricePerUnit: 'gatewayFieldPricePerUnit',
  effectiveFromUnixMs: 'gatewayFieldEffectiveFromUnixMs',
  effectiveUntilUnixMs: 'gatewayFieldEffectiveUntilUnixMs',
  excludeMetrics: 'gatewayFieldExcludeMetrics',
  precision: 'gatewayFieldPrecision',
  limits: 'gatewayFieldLimits',
  limit: 'gatewayFieldLimit',
  periodSeconds: 'gatewayFieldPeriodSeconds',
  periodAnchorUnixMs: 'gatewayFieldPeriodAnchorUnixMs',
  timeZone: 'gatewayFieldTimeZone',
  scope: 'gatewayFieldScope',
  consumer: 'gatewayFieldConsumer',
  route: 'gatewayFieldRoute',
} as const;
/** The prompts a recipe can supply, each read by one part of the Host. */
const PROMPT_SLOTS = {
  system: 'recipeFieldSystem',
  compact: 'recipeFieldCompact',
  compactChunk: 'recipeFieldCompactChunk',
  memory: 'recipePromptMemory',
  sourceMemory: 'recipePromptSourceMemory',
} as const;
/** The part of a path inside one recipe: the path itself, or what follows a family's root or one of its branches. */
function recipeLocal(kind: Kind | undefined, path: Path): Path | undefined {
  if (kind === 'recipes') return path;
  if (kind !== 'recipeFamilies') return undefined;
  if (path[0] === 'root') return path.slice(1);
  if (path[0] === 'branches' && path.length > 1) return path.slice(2);
  return undefined;
}
/** The alias a recipe gives a capability binding: its name with a lower-case first letter. */
const capabilityAlias = (id: string) => {
  const name = id.replace(/[^A-Za-z0-9_-]/g, '-').replace(/^[^A-Za-z]+/, '');
  return (name.charAt(0).toLowerCase() + name.slice(1)).slice(0, 64) || 'capability';
};
/** The alias of a binding among those a recipe already has. */
function freeAlias(id: string, taken: Data) {
  const name = capabilityAlias(id);
  let alias = name;
  for (let i = 2; Object.hasOwn(taken, alias); i++) alias = `${name.slice(0, 60)}${i}`;
  return alias;
}
const recipeLabels = {
  agents: 'agents',
  prompts: 'recipeFieldPrompts',
  capabilityBindings: 'recipeFieldCapabilities',
  routes: 'recipeFieldSelectableRoutes',
  assistantText: 'recipeFieldAssistantText',
  context: 'recipeFieldContext',
  denseCandidates: 'recipeFieldDenseCandidates',
  denseWeight: 'recipeFieldDenseWeight',
  expandParent: 'recipeFieldExpandParent',
  historyMode: 'recipeFieldHistoryMode',
  lexicalCandidates: 'recipeFieldLexicalCandidates',
  lexicalWeight: 'recipeFieldLexicalWeight',
  minRerankScore: 'recipeFieldMinRerankScore',
  minSimilarity: 'recipeFieldMinSimilarity',
  maxActiveExecutions: 'recipeFieldMaxActiveExecutions',
  maxAgents: 'recipeFieldMaxAgents',
  maxBytes: 'recipeFieldMaxBytes',
  maxDepth: 'recipeFieldMaxDepth',
  maxEvidenceBytes: 'recipeFieldMaxEvidenceBytes',
  maxExecutions: 'recipeFieldMaxExecutions',
  maxInboxBytes: 'recipeFieldMaxInboxBytes',
  maxInboxMessages: 'recipeFieldMaxInboxMessages',
  maxRecordBytes: 'recipeFieldMaxRecordBytes',
  maxSources: 'recipeFieldMaxSources',
  maxTranscriptBytes: 'recipeFieldMaxTranscriptBytes',
  modelRoutes: 'recipeFieldModelRoutes',
  modelSelection: 'recipeFieldModelSelection',
  nativeTools: 'recipeFieldNativeTools',
  neighborChunks: 'recipeFieldNeighborChunks',
  onUnavailable: 'recipeFieldOnUnavailable',
  pinnedControls: 'recipeFieldPinnedControls',
  pinnedMessageIds: 'recipeFieldPinnedMessageIds',
  plan: 'recipeFieldPlan',
  policy: 'recipeFieldPolicy',
  preserveInitialUser: 'recipeFieldPreserveInitialUser',
  rankConstant: 'recipeFieldRankConstant',
  rerank: 'recipeFieldRerank',
  rerankCandidates: 'recipeFieldRerankCandidates',
  rerankFailure: 'recipeFieldRerankFailure',
  resultLimit: 'recipeFieldResultLimit',
  route: 'recipeFieldRoute',
  search: 'recipeFieldSearch',
  toolResults: 'recipeFieldToolResults',
  vectorFailure: 'recipeFieldVectorFailure',
  visibleMessages: 'recipeFieldVisibleMessages',
  compact: 'recipeFieldCompact',
  system: 'recipeFieldSystem',
  compactChunk: 'recipeFieldCompactChunk',
} as const;
const archiveLabels = {
  index: 'memoryFieldIndex',
  chunking: 'memoryFieldChunking',
  maxBytes: 'memoryFieldChunkBytes',
  overlapBytes: 'memoryFieldOverlapBytes',
  maxChunks: 'memoryFieldMaxChunks',
  embedding: 'modelTagEmbedding',
  binding: 'memoryFieldBinding',
  dimensions: 'memoryFieldDimensions',
} as const;
/** Parameters of a knowledge base. */
const knowledgeLabels = {
  datasets: 'knowledgeFieldDatasets',
  limit: 'knowledgeFieldLimit',
  similarityThreshold: 'recipeFieldMinSimilarity',
  vectorWeight: 'knowledgeFieldVectorWeight',
  candidates: 'recipeFieldRerankCandidates',
  rerankModel: 'knowledgeFieldRerankModel',
  index: 'memoryFieldIndex',
  textFields: 'knowledgeFieldTextFields',
  titleField: 'knowledgeFieldTitleField',
  locationField: 'knowledgeFieldLocationField',
  urlField: 'knowledgeFieldUrlField',
  filter: 'knowledgeFieldFilter',
  folders: 'knowledgeFolders',
  embedding: 'knowledgeFieldEmbedding',
  rerank: 'knowledgeFieldRerank',
} as const;
const recipeValues = {
  none: 'recipeValueNone',
  reference: 'recipeValueReference',
  error: 'recipeValueError',
  lexical: 'recipeValueLexical',
  fused: 'recipeValueFused',
  omit: 'recipeValueOmit',
  full: 'recipeValueFull',
  window: 'recipeValueWindow',
} as const;
export function fieldLabel(key: string, t: Translate, kind?: Kind | 'gateway'): string {
  if (kind === 'recipeFamilies') {
    if (key === 'root') return t('recipeFamilyRoot');
    if (key === 'branches') return t('recipeBranchOverrides');
    if (key === 'legacyBranches') return t('recipeLegacyBranches');
  }
  if (kind === 'gateway' && Object.hasOwn(gatewayLabels, key))
    return t(gatewayLabels[key as keyof typeof gatewayLabels]);
  if (kind === 'memoryArchives' && Object.hasOwn(archiveLabels, key))
    return t(archiveLabels[key as keyof typeof archiveLabels]);
  if (kind === 'capabilityBindings' && Object.hasOwn(knowledgeLabels, key))
    return t(knowledgeLabels[key as keyof typeof knowledgeLabels]);
  if ((kind === 'recipes' || kind === 'recipeFamilies') && Object.hasOwn(recipeLabels, key))
    return t(recipeLabels[key as keyof typeof recipeLabels]);
  return Object.hasOwn(labels, key) ? t(labels[key as keyof typeof labels]) : key;
}
/** A field name for display: a key without an interface name is an upstream parameter name, set in monospace. */
function labelOf(key: string, t: Translate, kind?: Kind | 'gateway'): ReactNode {
  const name = fieldLabel(key, t, kind);
  return name === key && key ? <code className="field-key">{key}</code> : name;
}
export interface Context {
  /** The configuration kind; `gateway` for the gateway's own configurations. */
  kind: Kind;
  body: Data;
  catalog: Catalog;
  buffers: Record<string, Buffer>;
  t: Translate;
  errors: Path[];
  set: (path: Path, value: unknown) => void;
  buffer: (path: Path, text: string, type: Buffer['type']) => void;
  remove: (path: Path) => void;
  append: (path: Path, value: unknown) => void;
  /** A branch of a recipe family: whether the field is set by the branch, and restoring the root's value. */
  override?: { at: (path: Path) => boolean; inherit: (path: Path) => void };
  /** The provider tools and media the last probe of an instance reported per model, when the page can read it. */
  probed?: (instance: Data) => Promise<Data | undefined>;
}
/** A field resolved against its schema: what the editors of every shape read. */
interface Resolved {
  context: Context;
  path: Path;
  depth: number;
  root: Schema;
  descriptor: Data;
  type: ReturnType<typeof shape> | 'json';
  buffer: Buffer | undefined;
  label: ReactNode;
  /** The label without marks, for group titles. */
  name: ReactNode;
  invalid: boolean;
  value: unknown;
  omit?: string[];
}

/** Longest key the page accepts for a new map entry. */
const KEY_LENGTH = 128;

/** A list of short names edited as removable tags; Enter adds the typed name. */
function StringList({
  context,
  path,
  label,
  value,
  max,
  choices,
}: {
  context: Context;
  path: Path;
  label: ReactNode;
  value: string[];
  max?: number;
  /** A closed set of names, each switched on or off by its readable label. */
  choices?: { value: string; label: string }[];
}) {
  const { t } = context;
  if (choices)
    return (
      <div className="config-field config-tags" data-field={path.join('/')}>
        <label htmlFor={`${path.join('-')}-choices`}>{label}</label>
        <div className="chip-choices" role="group" id={`${path.join('-')}-choices`}>
          {[
            ...choices,
            ...value.filter((v) => !choices.some((c) => c.value === v)).map((v) => ({ value: v, label: v })),
          ].map((choice) => {
            const on = value.includes(choice.value);
            return (
              <button
                type="button"
                key={choice.value}
                className="chip-choice"
                aria-pressed={on}
                title={choice.value}
                onClick={() =>
                  on
                    ? context.remove([...path, value.indexOf(choice.value)])
                    : context.set(path, [...value, choice.value])
                }
              >
                {choice.label}
              </button>
            );
          })}
        </div>
      </div>
    );
  const id = useId(),
    [text, setText] = useState('');
  const full = max !== undefined && value.length >= max;
  function add() {
    const item = text.trim();
    if (!item || value.includes(item) || full) return;
    context.set(path, [...value, item]);
    setText('');
  }
  return (
    <div className="config-field config-tags" data-field={path.join('/')}>
      <label htmlFor={id}>{label}</label>
      <ul className="chips">
        {value.map((item, i) => (
          <li key={item + i} className={context.errors.some((e) => equal(e, [...path, i])) ? 'chip invalid' : 'chip'}>
            <span>{item}</span>
            <button
              type="button"
              title={t('configItemRemove', { number: String(i + 1) })}
              aria-label={`${t('configItemRemove', { number: String(i + 1) })} · ${item}`}
              onClick={() => context.remove([...path, i])}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          </li>
        ))}
        <li className="chip-input">
          <input
            id={id}
            value={text}
            disabled={full}
            placeholder={t('configAddItem')}
            onChange={(event) => setText(event.target.value)}
            onBlur={add}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ',') {
                event.preventDefault();
                add();
              } else if (event.key === 'Backspace' && !text && value.length)
                context.remove([...path, value.length - 1]);
            }}
          />
        </li>
      </ul>
    </div>
  );
}

/** The editor of a field by the shape of its schema: a group, a list, a choice, a check, text, a number, or raw JSON. */
function ShapeFields({
  context,
  path,
  depth,
  root,
  descriptor,
  type,
  buffer,
  label,
  name,
  invalid,
  value,
  omit = [],
}: Resolved) {
  const id = useId();
  const [newKey, setNewKey] = useState('');
  const { t } = context;
  const child = (childPath: Path, childSchema: Schema) => (
    <Fields
      key={JSON.stringify(childPath)}
      context={context}
      path={childPath}
      schema={childSchema}
      root={root}
      depth={depth + 1}
    />
  );
  if (type === 'object' && object(value)) {
    const properties = object(descriptor.properties) ? descriptor.properties : {},
      required = new Set(Array.isArray(descriptor.required) ? descriptor.required : []);
    const needsModelRoute = !path.length && (context.kind === 'recipes' || context.kind === 'agents');
    if (needsModelRoute) required.add('modelRoute');
    // The revision a draft publishes follows from the revision it was opened from; the JSON view still shows it.
    const keys = [
      ...Object.keys(properties),
      ...Object.keys(value).filter((k) => !Object.hasOwn(properties, k)),
    ].filter((key) => depth > 0 || (key !== 'revision' && !omit.includes(key)));
    const open = descriptor.additionalProperties !== false;
    return (
      <fieldset className="config-group" data-field={path.join('/')} data-depth={Math.min(depth, 2)}>
        <legend>{name}</legend>
        {keys.map((key) => {
          const present = Object.hasOwn(value, key),
            needed = required.has(key),
            field = Object.hasOwn(properties, key)
              ? (properties[key] as Schema)
              : ((descriptor.additionalProperties ?? {}) as Schema);
          // Unset optional settings are offered together after the group's fields.
          // A recipe's knowledge bases are capabilities it binds, listed apart from the others.
          const bases =
            context.kind === 'recipes' && !path.length && key === 'capabilityBindings' ? (
              <KnowledgeBases context={context} />
            ) : context.kind === 'bindings' && !path.length && key === 'parameters' ? (
              <ProviderTools context={context} />
            ) : null;
          if (!present && !needed) return bases && <Fragment key={key}>{bases}</Fragment>;
          const name = fieldLabel(key, t, context.kind);
          const property = (
            <div
              className={needed ? 'config-property' : 'config-property removable'}
              key={key}
              data-property={[...path, key].join('/')}
            >
              {present && !needed && (
                <button
                  type="button"
                  className="property-remove"
                  title={t('configRemoveField', { name })}
                  aria-label={t('configRemoveField', { name })}
                  onClick={() => context.remove([...path, key])}
                >
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
                  </svg>
                </button>
              )}
              {(present || (needsModelRoute && key === 'modelRoute')) && child([...path, key], field)}
              {aliasRule(context.kind, context.body, context.catalog, [...path, key]) !== undefined && (
                <details className="model-alias-rule">
                  <summary>{t('modelCatalogRule')}</summary>
                  <pre>
                    {JSON.stringify(aliasRule(context.kind, context.body, context.catalog, [...path, key]), null, 2)}
                  </pre>
                </details>
              )}
              {needed && !present && !(needsModelRoute && key === 'modelRoute') && (
                <button type="button" onClick={() => context.set([...path, key], initial(field, root))}>
                  {t('configAdd')} · {fieldLabel(key, t, context.kind)} · {t('configRequired')}
                </button>
              )}
            </div>
          );
          return bases ? (
            <Fragment key={key}>
              {bases}
              {property}
            </Fragment>
          ) : (
            property
          );
        })}
        {keys.some((key) => !Object.hasOwn(value, key) && !required.has(key)) && (
          <div className="config-optional-tray" role="group" aria-label={t('configOptionalMore')}>
            <span>{t('configOptionalMore')}</span>
            {keys
              .filter((key) => !Object.hasOwn(value, key) && !required.has(key))
              .map((key) => (
                <button
                  type="button"
                  key={key}
                  className="add-chip"
                  data-property={[...path, key].join('/')}
                  onClick={() =>
                    context.set(
                      [...path, key],
                      initial(
                        (Object.hasOwn(properties, key)
                          ? properties[key]
                          : (descriptor.additionalProperties ?? {})) as Schema,
                        root,
                      ),
                    )
                  }
                >
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M8 3.5v9M3.5 8h9" />
                  </svg>
                  {labelOf(key, t, context.kind)}
                </button>
              ))}
          </div>
        )}
        {open && (
          <div className="config-map-add">
            <input
              value={newKey}
              placeholder={t('configKey')}
              aria-label={t('configKey')}
              onChange={(event) => setNewKey(event.target.value)}
              maxLength={KEY_LENGTH}
            />
            <button
              type="button"
              disabled={!newKey || Object.hasOwn(value, newKey)}
              onClick={() => {
                context.set([...path, newKey], initial((descriptor.additionalProperties ?? {}) as Schema, root));
                setNewKey('');
              }}
            >
              {t('configAdd')}
            </button>
          </div>
        )}
      </fieldset>
    );
  }
  const itemSchema = resolve((descriptor.items ?? {}) as Schema, root);
  if (
    type === 'array' &&
    Array.isArray(value) &&
    value.every((item) => typeof item === 'string') &&
    shape(itemSchema) === 'string' &&
    reference(context.kind, [...path, 0]) === undefined
  )
    return (
      <StringList
        context={context}
        path={path}
        label={label}
        value={value as string[]}
        max={typeof descriptor.maxItems === 'number' ? descriptor.maxItems : undefined}
        choices={
          (context.kind as string) === 'gateway' && path.join('/') === 'requirements/profiles'
            ? knownProfiles.map((p) => ({ value: p, label: profileName(context.t, p) }))
            : context.kind === 'recipes' && path.join('/') === 'modelSelection/routes'
              ? modelRouteChoices(context.catalog.routes ?? [])
                  .map((r) => String(r.id))
                  .filter((id) => !object(context.body.modelRoute) || context.body.modelRoute.id !== id)
                  .sort()
                  .map((id) => ({ value: id, label: id }))
              : undefined
        }
      />
    );
  if (type === 'array' && Array.isArray(value))
    return (
      <fieldset className="config-group" data-field={path.join('/')} data-depth={Math.min(depth, 2)}>
        <legend>{name}</legend>
        {value.map((_, i) => (
          <div className="config-array-item" key={i}>
            {child([...path, i], (descriptor.items ?? {}) as Schema)}
            <button
              type="button"
              className="item-remove"
              title={t('configItemRemove', { number: String(i + 1) })}
              onClick={() => context.remove([...path, i])}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
              </svg>
              <span className="sr-only">{t('configItemRemove', { number: String(i + 1) })}</span>
            </button>
          </div>
        ))}
        <button
          type="button"
          className="item-add"
          disabled={typeof descriptor.maxItems === 'number' && value.length >= descriptor.maxItems}
          onClick={() => context.append(path, initial((descriptor.items ?? {}) as Schema, root))}
        >
          {t('configAddItem')}
        </button>
      </fieldset>
    );
  if (type === 'enum')
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        <Select
          value={JSON.stringify(value)}
          aria-invalid={invalid}
          onChange={(event) => context.set(path, JSON.parse(event.target.value))}
        >
          {!(descriptor.enum as unknown[]).some((v) => equal(v, value)) && (
            <option value={JSON.stringify(value)}>{JSON.stringify(value)}</option>
          )}
          {(descriptor.enum as unknown[]).map((v, i) => (
            <option key={i} value={JSON.stringify(v)}>
              {context.kind === 'recipes' && typeof v === 'string' && Object.hasOwn(recipeValues, v)
                ? t(recipeValues[v as keyof typeof recipeValues])
                : String(v)}
            </option>
          ))}
        </Select>
      </label>
    );
  if (type === 'boolean' && typeof value === 'boolean')
    return (
      <label className="config-field config-check" data-field={path.join('/')}>
        <input type="checkbox" checked={value} onChange={(event) => context.set(path, event.target.checked)} />
        {label}
      </label>
    );
  if (type === 'string' && typeof value === 'string')
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        {['content', 'emptyArgumentsContent'].includes(String(path.at(-1))) || value.includes('\n') ? (
          <textarea
            value={value}
            rows={6}
            aria-invalid={invalid}
            onChange={(event) => context.set(path, event.target.value)}
          />
        ) : (
          <input value={value} aria-invalid={invalid} onChange={(event) => context.set(path, event.target.value)} />
        )}{' '}
      </label>
    );
  if ((type === 'number' || type === 'integer') && (typeof value === 'number' || buffer))
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        <input
          inputMode={type === 'integer' ? 'numeric' : 'decimal'}
          value={buffer?.text ?? String(value)}
          aria-invalid={invalid}
          onChange={(event) => context.buffer(path, event.target.value, type)}
        />
        {(descriptor.minimum !== undefined || descriptor.maximum !== undefined) && (
          <small>
            {descriptor.maximum === undefined
              ? `≥ ${String(descriptor.minimum)}`
              : descriptor.minimum === undefined
                ? `≤ ${String(descriptor.maximum)}`
                : `${String(descriptor.minimum)}–${String(descriptor.maximum)}`}
          </small>
        )}
      </label>
    );
  return (
    <label className="config-field config-json-field" data-field={path.join('/')} htmlFor={id}>
      {label}
      <CodeEditor
        id={id}
        value={buffer?.text ?? JSON.stringify(value ?? null, null, 2)}
        rows={5}
        invalid={invalid}
        onChange={(text) => context.buffer(path, text, 'json')}
        t={t}
      />
    </label>
  );
}

const isKnowledgeBase = (binding: Data) => object(binding.capability) && binding.capability.id === RETRIEVAL;
/** The tool a recipe searches its knowledge bases with. */
const SEARCH = 'KnowledgeSearch';

/** The knowledge bases a recipe may search. Choosing one also allows the tool that searches it. */
function KnowledgeBases({ context }: { context: Context }) {
  const { t } = context;
  const id = useId();
  const bases = newest(context.catalog.configs.capabilityBindings ?? []).filter(isKnowledgeBase);
  const value = at(context.body, ['capabilityBindings']);
  const current = object(value) ? value : {};
  const aliasOf = (base: unknown) =>
    Object.keys(current).find((alias) => object(current[alias]) && (current[alias] as Data).id === base);
  const allowed = at(context.body, ['permissions', 'allowedTools']);
  const tools = Array.isArray(allowed) ? allowed : [];
  const toggle = (base: Data) => {
    const alias = aliasOf(base.id);
    if (!alias) {
      context.set(['capabilityBindings', freeAlias(String(base.id), current)], {
        id: base.id,
        revision: base.revision,
      });
      if (!tools.includes(SEARCH)) context.append(['permissions', 'allowedTools'], SEARCH);
      return;
    }
    context.remove(['capabilityBindings', alias]);
    const last = !bases.some((other) => other.id !== base.id && aliasOf(other.id));
    if (last && tools.includes(SEARCH)) context.remove(['permissions', 'allowedTools', tools.indexOf(SEARCH)]);
  };
  if (!bases.length) return null;
  return (
    <div className="config-property" data-property="knowledgeBases">
      <div className="config-field config-tags">
        <label htmlFor={id}>{t('knowledgeTitle')}</label>
        <div className="chip-choices" role="group" id={id}>
          {bases.map((base) => (
            <button
              type="button"
              key={String(base.id)}
              className="chip-choice"
              aria-pressed={!!aliasOf(base.id)}
              title={
                object(base.parameters) && base.parameters.description ? String(base.parameters.description) : undefined
              }
              onClick={() => toggle(base)}
            >
              {String(base.id)}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

/**
 * The provider tools a binding declares under the `nativeTools` profile, one checkbox for each tool its driver
 * offers. A checked tool shows its settings; a tool the last probe reports unsupported for the model is left out.
 */
function ProviderTools({ context }: { context: Context }) {
  const { t, body, catalog } = context;
  const driver =
    (typeof body.driver === 'string' && catalog.drivers.find((item) => item.id === body.driver)) ||
    modelDriver(context.kind, body, catalog);
  const instance = object(body.instance) ? body.instance : undefined;
  const model = typeof body.providerModel === 'string' ? body.providerModel : '';
  const [reported, setReported] = useState<Data | undefined>();
  useEffect(() => {
    setReported(undefined);
    if (!instance || !context.probed) return;
    let live = true;
    void context.probed(instance).then((capabilities) => {
      const own = capabilities?.[model];
      if (live) setReported(object(own) ? own : undefined);
    });
    return () => {
      live = false;
    };
  }, [instance?.id, instance?.revision, model]);
  const recipe = at(body, ['recipe']);
  if (!driver?.nativeTools?.length || !object(recipe) || recipe.profile !== 'nativeTools') return null;
  const listed = at(body, ['parameters', 'tools']);
  const declared = Array.isArray(listed) ? listed : [];
  const index = (name: string) => declared.findIndex((tool) => declaredToolName(tool) === name);
  const unsupported = (name: string) => object(reported?.nativeTools) && reported.nativeTools[name] === false;
  const offered = driver.nativeTools.filter((tool) => !unsupported(tool.name) || index(tool.name) >= 0);
  function toggle(tool: (typeof offered)[number]) {
    const at = index(tool.name);
    if (at >= 0) context.remove(['parameters', 'tools', at]);
    else if (Array.isArray(listed)) context.append(['parameters', 'tools'], structuredClone(tool.declaration));
    else context.set(['parameters', 'tools'], [structuredClone(tool.declaration)]);
  }
  return (
    <div className="config-property provider-tools" data-property="providerTools">
      <fieldset className="config-group">
        <legend>{t('providerTools')}</legend>
        {offered.map((tool) => {
          const at = index(tool.name);
          const settings = object(tool.parameters) && object(tool.parameters.properties) ? tool.parameters : undefined;
          const written = object(tool.declaration) ? Object.keys(tool.declaration) : [];
          return (
            <div key={tool.name} className="provider-tool">
              <label className="config-check">
                <input type="checkbox" checked={at >= 0} onChange={() => toggle(tool)} />
                <span>{t(KIND_LABELS[tool.kind])}</span>
                <code>{tool.name}</code>
                {unsupported(tool.name) && <span className="field-warning">{t('providerToolUnsupported')}</span>}
              </label>
              {at >= 0 && settings && Object.keys(settings.properties as Data).length > 0 && (
                <Fields
                  context={context}
                  path={['parameters', 'tools', at]}
                  schema={{ ...settings, additionalProperties: {} } as Schema}
                  root={settings as Schema}
                  omit={written}
                />
              )}
            </div>
          );
        })}
      </fieldset>
    </div>
  );
}

/** The newest revision of each configuration, in the order the list first names them. */
/** Says when a reference points at settings that have since been saved again, and offers the newest. */
function Stale({
  value,
  choices,
  t,
  update,
}: {
  value: Data | undefined;
  choices: readonly Data[];
  t: Translate;
  update: (latest: { id: unknown; revision: unknown }) => void;
}) {
  const latest = value && choices.find((c) => c.id === value.id);
  if (!value || !latest || Number(latest.revision) <= Number(value.revision)) return null;
  return (
    <p className="reference-stale">
      {t('referenceStale', { name: String(value.id) })}
      <button type="button" className="quiet" onClick={() => update({ id: latest.id, revision: latest.revision })}>
        {t('referenceUpdate')}
      </button>
    </p>
  );
}

export function Fields({
  context,
  schema,
  root,
  path = [],
  depth = 0,
  omit = [],
}: {
  context: Context;
  schema: Schema;
  root: Schema;
  path?: Path;
  depth?: number;
  /** Top-level properties another control on the page edits. */
  omit?: string[];
}) {
  const { t } = context;
  const selected: Schemas = specialized(context.kind, context.body, context.catalog, path, { schema, root });
  const resolved = resolve(selected.schema, selected.root);
  const value = at(context.body, path);
  const descriptor = object(resolved) ? resolved : {};
  const last = path.at(-1);
  // A list item is named for assistive technology only; its removal action carries the visible number.
  const name: ReactNode =
    typeof last === 'number' ? (
      <span className="sr-only">{t('configItem', { number: String(last + 1) })}</span>
    ) : typeof descriptor.title === 'string' ? (
      descriptor.title
    ) : (
      labelOf(String(last ?? ''), t, context.kind)
    );
  const override = typeof last !== 'number' && path.length > 0 && context.override?.at(path) ? context.override : null;
  const label: ReactNode = override ? (
    <span className="field-name">
      {name}
      <button
        type="button"
        className="override-mark"
        title={t('recipeInherit')}
        onClick={(event) => {
          event.preventDefault();
          override.inherit(path);
        }}
      >
        {t('recipeOverridden')}
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 6h6a3 3 0 0 1 0 6H7M4 6l2.5-2.5M4 6l2.5 2.5" />
        </svg>
      </button>
    </span>
  ) : (
    name
  );
  const invalid = context.errors.some((error) => equal(error, path));
  const ref = reference(context.kind, path);
  const driver = context.kind === 'instances' && path.length === 1 && path[0] === 'driver';
  const local = recipeLocal(context.kind, path);
  if (local?.length === 1 && local[0] === 'prompts') {
    const current = object(value) ? value : {};
    const slots = [
      ...Object.keys(PROMPT_SLOTS),
      ...Object.keys(current).filter((k) => !Object.hasOwn(PROMPT_SLOTS, k)),
    ];
    return (
      <fieldset className="config-group" data-field="prompts" data-depth={Math.min(depth, 2)}>
        <legend>{label}</legend>
        <div className="prompt-slots">
          {slots.map((slot) => (
            <Fields key={slot} context={context} path={[...path, slot]} schema={{}} root={root} depth={depth + 1} />
          ))}
        </div>
      </fieldset>
    );
  }
  if (context.kind === 'recipes' && path.length === 1 && path[0] === 'capabilityBindings') {
    const current = object(value) ? value : {};
    const bindings = newest(context.catalog.configs.capabilityBindings ?? []);
    const bases = new Set(bindings.filter(isKnowledgeBase).map((c) => c.id));
    const options = bindings.filter((c) => !bases.has(c.id));
    const aliasOf = (id: unknown) =>
      Object.keys(current).find((alias) => object(current[alias]) && (current[alias] as Data).id === id);
    const listed = [
      ...options.map((c) => ({ id: String(c.id), revision: c.revision, capability: c.capability })),
      ...Object.values(current)
        .filter((ref): ref is Data => object(ref) && !bindings.some((c) => c.id === ref.id))
        .map((ref) => ({ id: String(ref.id), revision: ref.revision, capability: undefined })),
    ];
    return (
      <div className="config-field config-tags" data-field="capabilityBindings">
        <label htmlFor="capability-choices">{label}</label>
        <div className="chip-choices" role="group" id="capability-choices">
          {listed.map((c) => {
            const alias = aliasOf(c.id);
            return (
              <button
                type="button"
                key={c.id}
                className="chip-choice"
                aria-pressed={!!alias}
                title={object(c.capability) ? String(c.capability.id) : c.id}
                onClick={() =>
                  alias
                    ? context.remove([...path, alias])
                    : context.set([...path, freeAlias(c.id, current)], { id: c.id, revision: c.revision })
                }
              >
                {c.id}
              </button>
            );
          })}
        </div>
      </div>
    );
  }
  if (
    (local?.length === 2 && local[0] === 'prompts') ||
    (context.kind === 'agents' && path.length === 1 && ['prompt', 'sourceMemoryPrompt'].includes(String(last)))
  ) {
    const options = newest(context.catalog.configs.prompts);
    const slot = PROMPT_SLOTS[local?.[1] as keyof typeof PROMPT_SLOTS];
    const title = slot ? t(slot) : label;
    const none = object(value) && value.mode === 'none' && Object.keys(value).length === 1;
    const chosen = object(value) && value.mode === 'reference' && object(value.reference) ? value.reference : undefined;
    return (
      <div className="config-field" data-field={path.join('/')}>
        <label>
          {title}
          <Select
            value={none ? 'none' : chosen ? String(chosen.id) : ''}
            aria-invalid={invalid}
            onChange={(event) => {
              if (event.target.value === '') context.remove(path);
              else if (event.target.value === 'none') context.set(path, { mode: 'none' });
              else {
                const prompt = options.find((p) => String(p.id) === event.target.value);
                if (prompt) context.set(path, { mode: 'reference', reference: promptSelection(prompt, chosen) });
              }
            }}
          >
            <option value="">{t('recipePromptUnset')}</option>
            <option value="none">{t('recipeValueNone')}</option>
            <optgroup label={t('recipeValueReference')}>
              {chosen && !options.some((p) => p.id === chosen.id) && (
                <option value={String(chosen.id)}>{String(chosen.id)}</option>
              )}
              {options.map((prompt) => (
                <option key={String(prompt.id)} value={String(prompt.id)}>
                  {String(prompt.id)}
                </option>
              ))}
            </optgroup>
          </Select>
        </label>
        <PromptLanguageChoice context={context} reference={chosen} path={[...path, 'reference']} />
      </div>
    );
  }
  if (
    context.kind === 'bindings' &&
    path.join('/') === 'recipe/candidateSelection' &&
    object(value) &&
    value.kind === 'model'
  ) {
    return (
      <fieldset className="config-group">
        <legend>{label}</legend>
        <Fields context={context} root={root} schema={{}} path={[...path, 'binding']} depth={depth + 1} />
        <Fields context={context} root={root} schema={{}} path={[...path, 'prompt']} depth={depth + 1} />
        <label>
          {t('modelSelection')}
          <Select
            value="model"
            onChange={(e) =>
              context.set(path, e.target.value === 'index' ? { kind: 'index', index: 0 } : { kind: 'manual' })
            }
          >
            {['model', 'manual', 'index'].map((v) => (
              <option key={v}>{v}</option>
            ))}
          </Select>
        </label>
      </fieldset>
    );
  }
  if (ref) {
    const choices =
      ref === 'routes' && (context.kind === 'recipes' || context.kind === 'agents')
        ? modelRouteChoices(context.catalog.routes ?? [])
        : newest(
            ref === 'routes'
              ? (context.catalog.routes ?? [])
              : ref === 'policies'
                ? (context.catalog.policies ?? [])
                : (context.catalog.configs[ref] ?? []),
          );
    const chosen = object(value) && value.id !== undefined ? value : undefined;
    const base = ref === 'prompts' && chosen ? { id: chosen.id, revision: chosen.revision } : value;
    const encoded = JSON.stringify(base) ?? '';
    function selectReference(reference: Data) {
      if (path.length === 1 && path[0] === 'modelRoute' && Object.hasOwn(context.body, 'modelBinding')) {
        const migrated = primaryRoute(context.body, { id: String(reference.id), revision: Number(reference.revision) });
        context.remove(['modelBinding']);
        if (!equal(context.body.modelRoutes, migrated.modelRoutes)) {
          if (migrated.modelRoutes === undefined) context.remove(['modelRoutes']);
          else context.set(['modelRoutes'], migrated.modelRoutes);
        }
      }
      context.set(path, reference);
    }
    // Options carry the exact reference they set; each shows only the configuration's name.
    return (
      <div className="config-field" data-field={path.join('/')}>
        <label>
          {label}
          <Select
            value={encoded}
            aria-invalid={invalid}
            onChange={(event) => {
              const next = JSON.parse(event.target.value);
              const prompt = ref === 'prompts' && choices.find((p) => p.id === next.id && p.revision === next.revision);
              selectReference(prompt ? promptSelection(prompt, chosen) : next);
            }}
          >
            {!choices.some((c) => equal({ id: c.id, revision: c.revision }, base)) && (
              <option value={encoded} disabled={!chosen}>
                {chosen ? String(chosen.id) : t('configSelect')}
              </option>
            )}
            {choices.map((c) => (
              <option key={String(c.id)} value={JSON.stringify({ id: c.id, revision: c.revision })}>
                {String(c.id)}
              </option>
            ))}
          </Select>
        </label>
        {ref === 'prompts' && <PromptLanguageChoice context={context} path={path} reference={chosen} />}
        {ref !== 'prompts' && <Stale value={chosen} choices={choices} t={t} update={selectReference} />}
      </div>
    );
  }
  // A provider tool grant names a driver that has provider tools, then one of that driver's tools.
  if (path.length === 4 && path[0] === 'permissions' && path[1] === 'nativeTools' && typeof path[2] === 'number') {
    const grant = at(context.body, path.slice(0, 3));
    const driver = object(grant) && typeof grant.driver === 'string' ? grant.driver : '';
    const field = path[3];
    const tools = providerTools(context.catalog.drivers);
    const choices =
      field === 'driver'
        ? Object.keys(tools).map((id) => ({ value: id, label: id }))
        : field === 'tool'
          ? (tools[driver] ?? []).map((tool) => ({
              value: tool.name,
              label: `${t(KIND_LABELS[tool.kind])} · ${tool.name}`,
            }))
          : undefined;
    if (choices)
      return (
        <label className="config-field" data-field={path.join('/')}>
          {label}
          <Select
            value={String(value ?? '')}
            onChange={(event) => {
              const next = event.target.value;
              // One write for the whole grant: another driver has other tools, so its tool is cleared.
              if (field === 'driver' && object(grant))
                context.set(path.slice(0, 3), {
                  ...grant,
                  driver: next,
                  tool: (tools[next] ?? []).some((tool) => tool.name === grant.tool) ? grant.tool : '',
                });
              else context.set(path, next);
            }}
          >
            {!choices.some((c) => c.value === value) && (
              <option value={String(value ?? '')}>{String(value || t('configSelect'))}</option>
            )}
            {choices.map((c) => (
              <option key={c.value} value={c.value}>
                {c.label}
              </option>
            ))}
          </Select>
        </label>
      );
  }
  if (context.kind === 'searchInstances' && path.length === 1 && path[0] === 'provider' && context.catalog.research) {
    const choices = context.catalog.research.providers;
    return (
      <label className="config-field">
        {label}
        <Select value={String(value ?? '')} onChange={(event) => context.set(path, event.target.value)}>
          {!choices.some((p) => p.id === value) && (
            <option value={String(value ?? '')}>{String(value || t('configSelect'))}</option>
          )}
          {choices.map((p) => (
            <option key={p.id} value={p.id}>
              {p.id}
            </option>
          ))}
        </Select>
      </label>
    );
  }
  if (context.kind === 'bindings' && path.length === 2 && path[0] === 'recipe' && path[1] === 'profile') {
    const profiles = modelDriver(context.kind, context.body, context.catalog)?.modelRecipes?.profiles;
    if (profiles)
      return (
        <label className="config-field" data-field={path.join('/')}>
          {label}
          <Select value={String(value ?? '')} onChange={(event) => context.set(path, event.target.value)}>
            {!profiles.includes(String(value ?? '')) && (
              <option value={String(value ?? '')}>{String(value || t('configSelect'))}</option>
            )}
            {profiles.map((p) => (
              <option key={p} value={p} title={p}>
                {profileName(t, p)}
              </option>
            ))}
          </Select>
        </label>
      );
  }
  // The driver is part of the instance's ID, chosen when the instance is created.
  if (driver)
    return (
      <div className="config-field" data-field={path.join('/')}>
        {label}
        <code>{typeof value === 'string' ? value : ''}</code>
      </div>
    );
  if (
    context.kind === 'workflows' &&
    path.length === 3 &&
    path[0] === 'nodes' &&
    path[2] === 'kind' &&
    context.catalog.nodes?.length
  )
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        <Select
          value={typeof value === 'string' ? value : ''}
          onChange={(event) => context.set(path, event.target.value)}
        >
          {!context.catalog.nodes.some((n) => n.kind === value) && (
            <option value={String(value ?? '')}>{String(value || t('configSelect'))}</option>
          )}
          {context.catalog.nodes.map((n) => (
            <option key={n.kind} value={n.kind}>
              {n.kind}
            </option>
          ))}
        </Select>
      </label>
    );
  return (
    <ShapeFields
      context={context}
      path={path}
      depth={depth}
      root={selected.root}
      descriptor={descriptor}
      type={depth > 7 ? 'json' : shape(resolved)}
      buffer={context.buffers[JSON.stringify(path)]}
      label={label}
      name={name}
      invalid={invalid}
      value={value}
      omit={omit}
    />
  );
}
