import { BudgetRates } from '../gateway/Exchange.tsx';
import { CurrencySelect } from '../gateway/CurrencySelect.tsx';
import { metrics, metricLabel, unitFor } from '../gateway/rates.ts';
import { driverName, instanceText } from './instanceName.ts';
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
import { Select } from '../../app/Select.tsx';
import { RETRIEVAL } from './knowledge.ts';
import { MAIL_APPROVED, MAIL_TOOLS, isMailbox } from './mail.ts';
const labels = {
  Without: 'layerWithout',
  DeniedTools: 'layerDenied',
  Instructions: 'layerInstructions',
  ProjectFiles: 'layerProjectFiles',
  Skills: 'skill',
  AllowedDomains: 'fieldAllowedDomains',
  BlockedDomains: 'fieldBlockedDomains',
  AllowedPorts: 'fieldAllowedPorts',
  MaxRedirects: 'fieldMaxRedirects',
  MaxResults: 'fieldMaxResults',
  TimeoutMs: 'fieldTimeoutMs',
  Provider: 'fieldProvider',
  ProviderModel: 'fieldProviderModel',
  Delegates: 'fieldDelegates',
  SkillAliases: 'fieldSkillAliases',
  Controls: 'fieldControls',
  Default: 'fieldDefault',
  Minimum: 'fieldMinimum',
  Maximum: 'fieldMaximum',
  Values: 'fieldValues',
  Native: 'fieldNative',
  Path: 'fieldPath',
  WhenTrue: 'fieldWhenTrue',
  WhenFalse: 'fieldWhenFalse',
  Expression: 'fieldExpression',
  Pointer: 'fieldPointer',
  Arguments: 'fieldArguments',
  Keys: 'fieldKeys',
  Key: 'fieldKey',
  Index: 'fieldIndex',
  Binding: 'fieldBinding',
  Schema: 'fieldSchema',
  IdleTimeoutSeconds: 'fieldIdleTimeout',
  MaxIterations: 'fieldMaxIterations',
  StateSchema: 'fieldStateSchema',
  FailurePolicy: 'fieldFailurePolicy',
  RetryOn: 'fieldRetryOn',
  InitialDelayMilliseconds: 'fieldInitialDelay',
  MaxDelayMilliseconds: 'fieldMaxDelay',
  ModelDefaults: 'modelDefaults',
  Recipe: 'modelRecipeOptions',
  Profile: 'modelProfile',
  Aliases: 'modelAliases',
  CatalogRevision: 'modelCatalogRevision',
  Remove: 'modelRemove',
  RequestOptions: 'modelRequestOptions',
  Headers: 'modelHeaders',
  RemoveHeaders: 'modelRemoveHeaders',
  Query: 'modelQuery',
  Name: 'modelQueryName',
  Value: 'modelRequestValue',
  Prefix: 'modelSecretPrefix',
  RunOverridePaths: 'modelRunOverrides',
  CandidateSelection: 'modelSelection',
  Research: 'researchTitle',
  FetchScope: 'researchScopes',
  NativeParameters: 'researchParameters',
  EgressRef: 'researchEgress',
  MaxRequests: 'researchRequestLimit',
  MaxWireBytes: 'researchWireLimit',
  MaxDecodedBytes: 'researchDecodedLimit',
  MaxTextBytes: 'researchTextLimit',
  AllowedOrigins: 'researchOrigins',
  PublicWeb: 'researchPublicWeb',
  AllowedOverrides: 'researchOverrides',
  SourceMemory: 'sourceMemoryTitle',
  SourceMemoryPrompt: 'sourceMemoryTitle',
  Archive: 'sourceMemoryArchives',
  Identity: 'sourceMemoryScope',
  Authority: 'sourceMemoryScope',
  SpaceId: 'sourceMemorySourceId',
  Scope: 'sourceMemoryScope',
  MaxVersions: 'memoryDocuments',
  Contributions: 'sourceMemoryTransfer',
  Recall: 'sourceMemorySearch',
  Bindings: 'memoryBindings',
  WorkspaceIds: 'memoryWorkspaces',
  MaxTotalBytes: 'memoryTotalBytes',
  Chunked: 'chunkedCompact',
  MaxCalls: 'chunkedMaxCalls',
  MaxTotalOutputTokens: 'chunkedMaxOutput',
  MaxSourceBytes: 'chunkedMaxSource',
  Automatic: 'automaticCompact',
  HeadroomTokens: 'automaticCompactHeadroom',
  MaxAttemptsPerRun: 'automaticCompactAttempts',
  MaxConsecutiveFailures: 'automaticCompactFailures',
  Compaction: 'compact',
  KeepRecentRounds: 'compactKeepRounds',
  MaxSummaryTokens: 'compactMaxTokens',
  SummaryRoute: 'compactSummaryRoute',
  Region: 'fxRegion',
  Contributor: 'metaContributor',
  ContextMeter: 'fieldContextMeter',
  UserInvocable: 'fieldUserInvocable',
  EmptyArgumentsContent: 'fieldEmptyArgumentsContent',
  SkillBindings: 'fieldSkillBindings',
  Description: 'fieldDescription',
  ArgumentNames: 'fieldArgumentNames',
  ArgumentHint: 'fieldArgumentHint',
  DisableModelInvocation: 'fieldDisableModelInvocation',
  Seconds: 'fieldWaitSeconds',
  Signal: 'workflowSignalName',
  ModelBindings: 'fieldModelBindings',
  Tools: 'fieldTools',
  Tool: 'activityTool',
  Prompt: 'prompt',
  MaxTokensPerTurn: 'fieldMaxTokensPerTurn',
  Workflow: 'fieldChildWorkflow',
  MaxItems: 'fieldMaxItems',
  WorkflowBindings: 'fieldWorkflowBindings',
  Nodes: 'fieldNodes',
  Kind: 'kind',
  Config: 'fieldNodeConfig',
  Input: 'workflowInput',
  Output: 'workflowOutput',
  DependsOn: 'fieldDependencies',
  When: 'fieldCondition',
  MaxAttempts: 'fieldMaxAttempts',
  MaxConcurrent: 'fieldMaxConcurrency',
  Id: 'fieldId',
  Revision: 'fieldRevision',
  Driver: 'fieldDriver',
  Endpoint: 'fieldEndpoint',
  SecretRef: 'fieldSecretRef',
  DisplayName: 'fieldDisplayName',
  ResourceGroup: 'fieldResourceGroup',
  MaxConcurrency: 'fieldMaxConcurrency',
  Parameters: 'fieldParameters',
  Model: 'fieldModel',
  Instance: 'fieldInstance',
  ContextTokens: 'fieldContextTokens',
  MaxOutputTokens: 'fieldMaxOutputTokens',
  Capabilities: 'fieldCapabilities',
  Capability: 'fieldCapability',
  ModelBinding: 'fieldModelBinding',
  ModelRoute: 'fieldModelRoute',
  CapabilityBindings: 'fieldCapabilityBindings',
  Prompts: 'fieldPrompts',
  Permissions: 'fieldPermissions',
  Budget: 'fieldBudget',
  AllowedTools: 'fieldAllowedTools',
  RequireApproval: 'fieldRequireApproval',
  MaxTurns: 'fieldMaxTurns',
  TimeoutSeconds: 'fieldTimeout',
  MaxOutputBytes: 'fieldOutputBytes',
  Content: 'fieldContent',
  Variables: 'fieldVariables',
  Mode: 'fieldMode',
  Reference: 'fieldReference',
  Version: 'fieldVersion',
  Streaming: 'fieldStreaming',
  SideEffect: 'fieldSideEffect',
  InputSchema: 'fieldInputSchema',
  OutputSchema: 'fieldOutputSchema',
  ParametersSchema: 'fieldParametersSchema',
} as const;
/** Field names of the gateway configurations. */
const gatewayLabels = {
  Kind: 'gatewayFieldKind',
  Reference: 'gatewayFieldReference',
  Enabled: 'gatewayFieldEnabled',
  Aliases: 'gatewayFieldAliases',
  Strategy: 'gatewayFieldStrategy',
  Policy: 'gatewayFieldPolicy',
  Requirements: 'gatewayFieldRequirements',
  Profiles: 'gatewayFieldProfiles',
  ContinuationFormats: 'gatewayFieldContinuationFormats',
  MinimumContextTokens: 'gatewayFieldMinimumContextTokens',
  EmbeddingFingerprint: 'gatewayFieldEmbeddingFingerprint',
  Candidates: 'gatewayFieldCandidates',
  Target: 'gatewayFieldTarget',
  Priority: 'gatewayFieldPriority',
  Weight: 'gatewayFieldWeight',
  Retry: 'gatewayFieldRetry',
  AllowFallback: 'gatewayFieldAllowFallback',
  BackoffMs: 'gatewayFieldBackoffMs',
  MaxQueueMs: 'gatewayFieldMaxQueueMs',
  MaxQueued: 'gatewayFieldMaxQueued',
  QuotaGroup: 'gatewayFieldQuotaGroup',
  Circuit: 'gatewayFieldCircuit',
  WindowSeconds: 'gatewayFieldWindowSeconds',
  CooldownMs: 'gatewayFieldCooldownMs',
  MinimumSamples: 'gatewayFieldMinimumSamples',
  ErrorPercent: 'gatewayFieldErrorPercent',
  Probe: 'gatewayFieldProbe',
  IntervalSeconds: 'gatewayFieldIntervalSeconds',
  Metric: 'gatewayFieldMetric',
  Unit: 'gatewayFieldUnit',
  Currency: 'gatewayFieldCurrency',
  PricePerUnit: 'gatewayFieldPricePerUnit',
  EffectiveFromUnixMs: 'gatewayFieldEffectiveFromUnixMs',
  EffectiveUntilUnixMs: 'gatewayFieldEffectiveUntilUnixMs',
  ExcludeMetrics: 'gatewayFieldExcludeMetrics',
  Precision: 'gatewayFieldPrecision',
  Limits: 'gatewayFieldLimits',
  Limit: 'gatewayFieldLimit',
  Calendar: 'gatewayCalendar',
  ExchangeRates: 'gatewayExchangeRates',
  From: 'gatewayRateFrom',
  Rate: 'gatewayRate',
  Source: 'gatewayRateSource',
  PeriodSeconds: 'gatewayFieldPeriodSeconds',
  PeriodAnchorUnixMs: 'gatewayFieldPeriodAnchorUnixMs',
  PhoneLocator: 'recipePhoneLocator',
  TimeZone: 'gatewayFieldTimeZone',
  Scope: 'gatewayFieldScope',
  Consumer: 'gatewayFieldConsumer',
  Route: 'gatewayFieldRoute',
} as const;
/** The alias a recipe gives a capability binding: its name with a lower-case first letter. */
const capabilityAlias = (id: string) => {
  const name = id.replace(/[^A-Za-z0-9_-]/g, '-').replace(/^[^A-Za-z]+/, '');
  return (name.charAt(0).toLowerCase() + name.slice(1)).slice(0, 64) || 'Capability';
};
/** The alias of a binding among those a recipe already has. */
function freeAlias(id: string, taken: Data) {
  const name = capabilityAlias(id);
  let alias = name;
  for (let i = 2; Object.hasOwn(taken, alias); i++) alias = `${name.slice(0, 60)}${i}`;
  return alias;
}
const recipeLabels = {
  Agents: 'agents',
  TimeZone: 'gatewayFieldTimeZone',
  Reflection: 'recipeFieldReflection',
  Recipe: 'recipeFieldReflectionRecipe',
  Signals: 'recipeFieldSignals',
  Prompts: 'recipeFieldPrompts',
  CapabilityBindings: 'recipeFieldCapabilities',
  Routes: 'recipeFieldSelectableRoutes',
  Context: 'recipeFieldContext',
  DenseCandidates: 'recipeFieldDenseCandidates',
  DenseWeight: 'recipeFieldDenseWeight',
  ExpandParent: 'recipeFieldExpandParent',
  HistoryMode: 'recipeFieldHistoryMode',
  LexicalCandidates: 'recipeFieldLexicalCandidates',
  LexicalWeight: 'recipeFieldLexicalWeight',
  MinRerankScore: 'recipeFieldMinRerankScore',
  MinSimilarity: 'recipeFieldMinSimilarity',
  MaxActiveExecutions: 'recipeFieldMaxActiveExecutions',
  MaxAgents: 'recipeFieldMaxAgents',
  MaxBytes: 'recipeFieldMaxBytes',
  MaxDepth: 'recipeFieldMaxDepth',
  MaxEvidenceBytes: 'recipeFieldMaxEvidenceBytes',
  MaxExecutions: 'recipeFieldMaxExecutions',
  MaxInboxBytes: 'recipeFieldMaxInboxBytes',
  MaxInboxMessages: 'recipeFieldMaxInboxMessages',
  MaxRecordBytes: 'recipeFieldMaxRecordBytes',
  MaxSources: 'recipeFieldMaxSources',
  MaxTranscriptBytes: 'recipeFieldMaxTranscriptBytes',
  ModelRoutes: 'recipeFieldModelRoutes',
  ModelSelection: 'recipeFieldModelSelection',
  NativeTools: 'recipeFieldNativeTools',
  NeighborChunks: 'recipeFieldNeighborChunks',
  OnUnavailable: 'recipeFieldOnUnavailable',
  PinnedControls: 'recipeFieldPinnedControls',
  PinnedMessageIds: 'recipeFieldPinnedMessageIds',
  Plan: 'recipeFieldPlan',
  Policy: 'recipeFieldPolicy',
  PreserveInitialUser: 'recipeFieldPreserveInitialUser',
  RankConstant: 'recipeFieldRankConstant',
  Rerank: 'recipeFieldRerank',
  RerankCandidates: 'recipeFieldRerankCandidates',
  RerankFailure: 'recipeFieldRerankFailure',
  ResultLimit: 'recipeFieldResultLimit',
  Route: 'recipeFieldRoute',
  Search: 'recipeFieldSearch',
  VectorFailure: 'recipeFieldVectorFailure',
  Compact: 'recipeFieldCompact',
  System: 'recipeFieldSystem',
  CompactChunk: 'recipeFieldCompactChunk',
} as const;
const archiveLabels = {
  Index: 'memoryFieldIndex',
  Chunking: 'memoryFieldChunking',
  MaxBytes: 'memoryFieldChunkBytes',
  OverlapBytes: 'memoryFieldOverlapBytes',
  MaxChunks: 'memoryFieldMaxChunks',
  Embedding: 'modelTagEmbedding',
  Binding: 'memoryFieldBinding',
  Dimensions: 'memoryFieldDimensions',
} as const;
/** Parameters of a knowledge base. */
const knowledgeLabels = {
  Datasets: 'knowledgeFieldDatasets',
  Limit: 'knowledgeFieldLimit',
  SimilarityThreshold: 'recipeFieldMinSimilarity',
  VectorWeight: 'knowledgeFieldVectorWeight',
  Candidates: 'recipeFieldRerankCandidates',
  RerankModel: 'knowledgeFieldRerankModel',
  Index: 'memoryFieldIndex',
  TextFields: 'knowledgeFieldTextFields',
  TitleField: 'knowledgeFieldTitleField',
  LocationField: 'knowledgeFieldLocationField',
  UrlField: 'knowledgeFieldUrlField',
  Filter: 'knowledgeFieldFilter',
  Folders: 'knowledgeFolders',
  Embedding: 'knowledgeFieldEmbedding',
  Rerank: 'knowledgeFieldRerank',
} as const;
const recipeValues = {
  None: 'recipeValueNone',
  Reference: 'recipeValueReference',
  Error: 'recipeValueError',
  Lexical: 'recipeValueLexical',
  Fused: 'recipeValueFused',
  Omit: 'recipeValueOmit',
  Full: 'recipeValueFull',
  Window: 'recipeValueWindow',
  ToolFailed: 'recipeValueToolFailed',
  ApprovalDenied: 'recipeValueApprovalDenied',
  OutcomeUnknown: 'recipeValueOutcomeUnknown',
  Reconciled: 'recipeValueReconciled',
  RunFailed: 'recipeValueRunFailed',
  RunInterrupted: 'recipeValueRunInterrupted',
  RunCompleted: 'recipeValueRunCompleted',
} as const;
export function fieldLabel(key: string, t: Translate, kind?: Kind | 'gateway'): string {
  if (kind === 'RecipeFamilies') {
    if (key === 'Root') return t('recipeFamilyRoot');
    if (key === 'Branches') return t('recipeBranchOverrides');
    if (key === 'LegacyBranches') return t('recipeLegacyBranches');
  }
  if (kind === 'gateway' && Object.hasOwn(gatewayLabels, key))
    return t(gatewayLabels[key as keyof typeof gatewayLabels]);
  if (kind === 'MemoryArchives' && Object.hasOwn(archiveLabels, key))
    return t(archiveLabels[key as keyof typeof archiveLabels]);
  if (kind === 'CapabilityBindings' && Object.hasOwn(knowledgeLabels, key))
    return t(knowledgeLabels[key as keyof typeof knowledgeLabels]);
  if ((kind === 'Recipes' || kind === 'RecipeFamilies') && Object.hasOwn(recipeLabels, key))
    return t(recipeLabels[key as keyof typeof recipeLabels]);
  return Object.hasOwn(labels, key) ? t(labels[key as keyof typeof labels]) : key;
}
/** A field name for display: a key without an interface name is an upstream parameter name, set in monospace. */
/** The IANA zones this browser knows, UTC first. */
function timeZones(): string[] {
  const zones = Intl.supportedValuesOf('timeZone');
  return zones.includes('UTC') ? zones : ['UTC', ...zones];
}
const browserTimeZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
function labelOf(key: string, t: Translate, kind?: Kind | 'gateway'): ReactNode {
  const name = fieldLabel(key, t, kind);
  return name === key && key ? <code className="field-key">{key}</code> : name;
}
export interface Context {
  budgetApi?: import('../../api.ts').Api;
  /** The configuration kind; `gateway` for the gateway's own configurations. */
  kind: Kind;
  quoteTokens?: boolean;
  price?: 'new' | 'existing';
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
  /** The text a prompt binding renders now, and each of its parts. */
  previewPrompt?: (purpose: string, binding: Data) => Promise<import('@armillary/protocol').PromptPreview>;
  /** The files of a knowledge base that a document part of a prompt may name. */
  promptDocuments?: (base: string) => Promise<string[]>;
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

/** Marks a field a branch sets itself; choosing it restores the inherited value. */
export function OverrideMark({ context, path }: { context: Context; path: Path }) {
  const { override, t } = context;
  if (!override?.at(path)) return null;
  return (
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
  );
}

/** A list of short names edited as removable tags; Enter adds the typed name. */
export function StringList({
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
              title={t('configItemRemove', { Number: String(i + 1) })}
              aria-label={`${t('configItemRemove', { Number: String(i + 1) })} · ${item}`}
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
function AgentTools({ context, children }: { context: Context; children: ReactNode }) {
  const { body, catalog, t } = context;
  const [listed, setListed] = useState<Data>({ Tools: [] });
  const [policy, setPolicy] = useState<Data>({});
  const current = object(body.InheritTools) ? body.InheritTools : undefined;
  const excluded: string[] = Array.isArray(current?.Exclude) ? current.Exclude : [];
  function switchMode(inherit: boolean) {
    if (inherit === !!current) return;
    const { Tools, NativeTools, SkillAliases, InheritTools, ...rest } = body;
    if (inherit) {
      setListed({ Tools, ...(NativeTools ? { NativeTools } : {}), ...(SkillAliases ? { SkillAliases } : {}) });
      context.set([], { ...rest, Tools: [], InheritTools: policy });
    } else {
      setPolicy(current ?? {});
      context.set([], { ...rest, ...listed });
    }
  }
  const { Recipes = [], RecipeFamilies = [] } = catalog.configs;
  const aliases = [
    ...Recipes,
    ...RecipeFamilies.flatMap((f) => [f.Root, ...(object(f.Branches) ? Object.values(f.Branches) : [])]),
  ].flatMap((r) => (object(r) && object(r.SkillBindings) ? Object.keys(r.SkillBindings) : []));
  const names = [
    ...new Set([
      ...(catalog.tools ?? []).filter((tool) => tool.Attributes.Scope !== 'Main').map((tool) => tool.Name),
      ...catalog.drivers.flatMap((driver) => driver.NativeTools?.map((tool) => tool.Name) ?? []),
      ...aliases,
    ]),
  ]
    .filter((name) => !excluded.includes(name))
    .sort();
  return (
    <>
      <div className="actions config-mode" role="group" aria-label={t('agentToolMode')}>
        <button type="button" aria-pressed={!!current} onClick={() => switchMode(true)}>
          {t('agentInherit')}
        </button>
        <button type="button" aria-pressed={!current} onClick={() => switchMode(false)}>
          {t('agentList')}
        </button>
      </div>
      {current ? (
        <>
          <StringList
            context={context}
            path={['InheritTools', 'Exclude']}
            label={t('agentExclude')}
            value={excluded}
            max={256}
          />
          <Select
            value=""
            aria-label={t('agentPick')}
            disabled={excluded.length >= 256}
            onChange={(event) => {
              const name = event.target.value;
              if (name) context.set(['InheritTools', 'Exclude'], [...excluded, name]);
            }}
          >
            <option value="">{t('agentPick')}</option>
            {names.map((name) => (
              <option value={name} key={name}>
                {name}
              </option>
            ))}
          </Select>
        </>
      ) : (
        children
      )}
    </>
  );
}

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
    const agent = !path.length && context.kind === 'Agents';
    const needsModelRoute = !path.length && (context.kind === 'Recipes' || context.kind === 'Agents');
    // The revision a draft publishes follows from the revision it was opened from; the JSON view still shows it.
    const keys = [...Object.keys(properties), ...Object.keys(value).filter((k) => !Object.hasOwn(properties, k))]
      .filter(
        (key) =>
          !agent ||
          (key !== 'InheritTools' && (!object(value.InheritTools) || !['NativeTools', 'SkillAliases'].includes(key))),
      )
      .filter((key) => depth > 0 || (key !== 'Revision' && !omit.includes(key)));
    // A configuration's own properties are those its schema declares; nested maps take new keys.
    const open = depth > 0 && descriptor.additionalProperties !== false;
    return (
      <fieldset className="config-group" data-field={path.join('/')} data-depth={Math.min(depth, 2)}>
        <legend>{name}</legend>
        {keys.map((key) => {
          if (value.Calendar === 'Month' && ['PeriodSeconds', 'PeriodAnchorUnixMs'].includes(key)) return null;
          const present = Object.hasOwn(value, key),
            needed = required.has(key),
            field = Object.hasOwn(properties, key)
              ? (properties[key] as Schema)
              : ((descriptor.additionalProperties ?? {}) as Schema);
          if (agent && key === 'Tools')
            return (
              <div key={JSON.stringify([value.Id, value.Revision])} className="config-property" data-property="Tools">
                <AgentTools context={context}>{child(['Tools'], field)}</AgentTools>
              </div>
            );
          // Unset optional settings are offered together after the group's fields.
          // A recipe's knowledge bases are capabilities it binds, listed apart from the others.
          const bases =
            context.kind === 'Recipes' && !path.length && key === 'CapabilityBindings' ? (
              <>
                <KnowledgeBases context={context} />
                <MailboxChoice context={context} />
              </>
            ) : context.kind === 'Bindings' && !path.length && key === 'Parameters' ? (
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
                  title={t('configRemoveField', { Name: name })}
                  aria-label={t('configRemoveField', { Name: name })}
                  onClick={() => context.remove([...path, key])}
                >
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
                  </svg>
                </button>
              )}
              {(present || (needsModelRoute && key === 'ModelRoute')) && child([...path, key], field)}
              {aliasRule(context.kind, context.body, context.catalog, [...path, key]) !== undefined && (
                <details className="model-alias-rule">
                  <summary>{t('modelCatalogRule')}</summary>
                  <pre>
                    {JSON.stringify(aliasRule(context.kind, context.body, context.catalog, [...path, key]), null, 2)}
                  </pre>
                </details>
              )}
              {needed && !present && !(needsModelRoute && key === 'ModelRoute') && (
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
                      key === 'TimeZone'
                        ? browserTimeZone()
                        : initial(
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
          (context.kind as string) === 'gateway' && path.join('/') === 'Requirements/Profiles'
            ? knownProfiles.map((p) => ({ value: p, label: profileName(context.t, p) }))
            : context.kind === 'Recipes' && path.join('/') === 'ModelSelection/Routes'
              ? modelRouteChoices(context.catalog.routes ?? [])
                  .map((r) => String(r.Id))
                  .filter((id) => !object(context.body.ModelRoute) || context.body.ModelRoute.Id !== id)
                  .sort()
                  .map((id) => ({ value: id, label: id }))
              : undefined
        }
      />
    );
  // A set of named values is switched on and off as chips.
  const named = object(itemSchema) && Array.isArray(itemSchema.enum) ? (itemSchema.enum as unknown[]) : undefined;
  if (
    type === 'array' &&
    Array.isArray(value) &&
    descriptor.uniqueItems === true &&
    named?.every((item) => typeof item === 'string')
  )
    return (
      <StringList
        context={context}
        path={path}
        label={label}
        value={value as string[]}
        choices={(named as string[]).map((item) => ({
          value: item,
          label:
            (context.kind === 'Recipes' || context.kind === 'RecipeFamilies') && Object.hasOwn(recipeValues, item)
              ? t(recipeValues[item as keyof typeof recipeValues])
              : item,
        }))}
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
              title={t('configItemRemove', { Number: String(i + 1) })}
              onClick={() => context.remove([...path, i])}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
              </svg>
              <span className="sr-only">{t('configItemRemove', { Number: String(i + 1) })}</span>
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
              {path.at(-1) === 'Calendar' && v === 'Month'
                ? t('gatewayMonth')
                : (context.kind === 'Recipes' || context.kind === 'RecipeFamilies') &&
                    typeof v === 'string' &&
                    Object.hasOwn(recipeValues, v)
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
  if (
    type === 'string' &&
    typeof value === 'string' &&
    path.at(-2) === 'Reflection' &&
    path.at(-1) === 'Recipe' &&
    (context.kind === 'Recipes' || context.kind === 'RecipeFamilies')
  ) {
    const { Recipes = [], RecipeFamilies = [] } = context.catalog.configs;
    const recipes = [
      ...new Set([
        ...RecipeFamilies.flatMap((family) => [
          String(family.Id),
          ...(object(family.Branches) ? Object.keys(family.Branches).map((branch) => `${family.Id}@${branch}`) : []),
        ]),
        ...Recipes.map((recipe) => String(recipe.Id)),
      ]),
    ].sort();
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        <Select value={value} aria-invalid={invalid} onChange={(event) => context.set(path, event.target.value)}>
          {!recipes.includes(value) && <option value={value}>{value}</option>}
          {recipes.map((recipe) => (
            <option key={recipe} value={recipe}>
              {recipe}
            </option>
          ))}
        </Select>
      </label>
    );
  }
  if (type === 'string' && typeof value === 'string' && path.at(-1) === 'TimeZone') {
    const zones = timeZones();
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        <Select value={value} aria-invalid={invalid} onChange={(event) => context.set(path, event.target.value)}>
          {!zones.includes(value) && <option value={value}>{value}</option>}
          {zones.map((zone) => (
            <option key={zone} value={zone}>
              {zone}
            </option>
          ))}
        </Select>
      </label>
    );
  }
  if (type === 'string' && typeof value === 'string')
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        {['Content', 'EmptyArgumentsContent'].includes(String(path.at(-1))) || value.includes('\n') ? (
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

const isKnowledgeBase = (binding: Data) => object(binding.Capability) && binding.Capability.Id === RETRIEVAL;
/** The tools a recipe searches its knowledge bases with, and reads files of those the Host indexes with. */
const SEARCH = 'KnowledgeSearch';
const READ = 'KnowledgeRead';

/** The knowledge bases a recipe may search. Choosing one also allows the tool that searches it. */
function KnowledgeBases({ context }: { context: Context }) {
  const { t } = context;
  const id = useId();
  const bases = newest(context.catalog.configs.CapabilityBindings ?? []).filter(isKnowledgeBase);
  const value = at(context.body, ['CapabilityBindings']);
  const current = object(value) ? value : {};
  const aliasOf = (base: unknown) =>
    Object.keys(current).find((alias) => object(current[alias]) && (current[alias] as Data).Id === base);
  const allowed = at(context.body, ['Permissions', 'AllowedTools']);
  const tools = Array.isArray(allowed) ? allowed : [];
  const toggle = (base: Data) => {
    const alias = aliasOf(base.Id);
    if (!alias) {
      context.set(['CapabilityBindings', freeAlias(String(base.Id), current)], { Id: base.Id });
      for (const tool of [SEARCH, READ])
        if (!tools.includes(tool)) context.append(['Permissions', 'AllowedTools'], tool);
      return;
    }
    context.remove(['CapabilityBindings', alias]);
    const last = !bases.some((other) => other.Id !== base.Id && aliasOf(other.Id));
    if (last)
      // The later entry goes first, so the index of the other stays.
      for (const index of [tools.indexOf(SEARCH), tools.indexOf(READ)].sort((a, b) => b - a))
        if (index >= 0) context.remove(['Permissions', 'AllowedTools', index]);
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
              key={String(base.Id)}
              className="chip-choice"
              aria-pressed={!!aliasOf(base.Id)}
              title={
                object(base.Parameters) && base.Parameters.Description ? String(base.Parameters.Description) : undefined
              }
              onClick={() => toggle(base)}
            >
              {String(base.Id)}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

/** The mailbox a recipe uses, at most one. Choosing it also allows the mail tools, sending with approval. */
function MailboxChoice({ context }: { context: Context }) {
  const { t } = context;
  const id = useId();
  const boxes = newest(context.catalog.configs.CapabilityBindings ?? []).filter(isMailbox);
  const value = at(context.body, ['CapabilityBindings']);
  const current = object(value) ? value : {};
  const aliasOf = (box: unknown) =>
    Object.keys(current).find((alias) => object(current[alias]) && (current[alias] as Data).Id === box);
  const chosen = boxes.find((box) => aliasOf(box.Id));
  const allowed = at(context.body, ['Permissions', 'AllowedTools']);
  const tools = Array.isArray(allowed) ? allowed : [];
  const asked = at(context.body, ['Permissions', 'RequireApproval']);
  const approved = Array.isArray(asked) ? asked : [];
  const choose = (next: Data | undefined) => {
    if (chosen) context.remove(['CapabilityBindings', aliasOf(chosen.Id)!]);
    if (next) {
      context.set(['CapabilityBindings', freeAlias(String(next.Id), current)], { Id: next.Id });
      for (const tool of MAIL_TOOLS) if (!tools.includes(tool)) context.append(['Permissions', 'AllowedTools'], tool);
      for (const tool of MAIL_APPROVED)
        if (!approved.includes(tool)) context.append(['Permissions', 'RequireApproval'], tool);
      return;
    }
    // The later entries go first, so the indexes of the others stay.
    for (const index of MAIL_TOOLS.map((tool) => tools.indexOf(tool)).sort((a, b) => b - a))
      if (index >= 0) context.remove(['Permissions', 'AllowedTools', index]);
    for (const index of MAIL_APPROVED.map((tool) => approved.indexOf(tool)).sort((a, b) => b - a))
      if (index >= 0) context.remove(['Permissions', 'RequireApproval', index]);
  };
  if (!boxes.length) return null;
  return (
    <div className="config-property" data-property="mailbox">
      <div className="config-field config-tags">
        <label htmlFor={id}>{t('mailTitle')}</label>
        <div className="chip-choices" role="radiogroup" id={id}>
          {boxes.map((box) => (
            <button
              type="button"
              key={String(box.Id)}
              className="chip-choice"
              role="radio"
              aria-checked={chosen?.Id === box.Id}
              aria-pressed={chosen?.Id === box.Id}
              title={
                object(box.Parameters) && box.Parameters.Description ? String(box.Parameters.Description) : undefined
              }
              onClick={() => choose(chosen?.Id === box.Id ? undefined : box)}
            >
              {String(box.Id)}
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
    (typeof body.Driver === 'string' && catalog.drivers.find((item) => item.Id === body.Driver)) ||
    modelDriver(context.kind, body, catalog);
  const instance = object(body.Instance) ? body.Instance : undefined;
  const model = typeof body.ProviderModel === 'string' ? body.ProviderModel : '';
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
  }, [instance?.Id, instance?.Revision, model]);
  const recipe = at(body, ['Recipe']);
  if (!driver?.NativeTools?.length || !object(recipe) || recipe.Profile !== 'NativeTools') return null;
  const listed = at(body, ['Parameters', 'tools']);
  const declared = Array.isArray(listed) ? listed : [];
  const index = (name: string) => declared.findIndex((tool) => declaredToolName(tool) === name);
  const unsupported = (name: string) => object(reported?.NativeTools) && reported.NativeTools[name] === false;
  const offered = driver.NativeTools.filter((tool) => !unsupported(tool.Name) || index(tool.Name) >= 0);
  function toggle(tool: (typeof offered)[number]) {
    const at = index(tool.Name);
    if (at >= 0) context.remove(['Parameters', 'tools', at]);
    else if (Array.isArray(listed)) context.append(['Parameters', 'tools'], structuredClone(tool.Declaration));
    else context.set(['Parameters', 'tools'], [structuredClone(tool.Declaration)]);
  }
  return (
    <div className="config-property provider-tools" data-property="providerTools">
      <fieldset className="config-group">
        <legend>{t('providerTools')}</legend>
        {offered.map((tool) => {
          const at = index(tool.Name);
          const settings = object(tool.Parameters) && object(tool.Parameters.properties) ? tool.Parameters : undefined;
          const written = object(tool.Declaration) ? Object.keys(tool.Declaration) : [];
          return (
            <div key={tool.Name} className="provider-tool">
              <label className="config-check">
                <input type="checkbox" checked={at >= 0} onChange={() => toggle(tool)} />
                <span>{t(KIND_LABELS[tool.Kind])}</span>
                <code>{tool.Name}</code>
                {unsupported(tool.Name) && <span className="field-warning">{t('providerToolUnsupported')}</span>}
              </label>
              {at >= 0 && settings && Object.keys(settings.properties as Data).length > 0 && (
                <Fields
                  context={context}
                  path={['Parameters', 'tools', at]}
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
  if (context.budgetApi && last === 'ExchangeRates') {
    const code = at(context.body, [...path.slice(0, -1), 'Currency']);
    return typeof code === 'string' && code ? (
      <BudgetRates
        api={context.budgetApi}
        t={t}
        rows={Array.isArray(value) ? value : []}
        to={code}
        change={(next) => context.set(path, next)}
      />
    ) : null;
  }
  // A list item is named for assistive technology only; its removal action carries the visible number.
  const name: ReactNode =
    context.quoteTokens && last === 'PricePerUnit' ? (
      t('gatewayFieldPricePerUnit') + ' · ' + t('rateTokens')
    ) : typeof last === 'number' ? (
      <span className="sr-only">{t('configItem', { Number: String(last + 1) })}</span>
    ) : typeof descriptor.title === 'string' ? (
      descriptor.title
    ) : (
      labelOf(String(last ?? ''), t, context.kind)
    );
  const label: ReactNode =
    typeof last !== 'number' && path.length > 0 && context.override?.at(path) ? (
      <span className="field-name">
        {name}
        <OverrideMark context={context} path={path} />
      </span>
    ) : (
      name
    );
  const invalid = context.errors.some((error) => equal(error, path));
  const ref = reference(context.kind, path);
  const driver = context.kind === 'Instances' && path.length === 1 && path[0] === 'Driver';
  if (context.kind === 'Recipes' && path.length === 1 && path[0] === 'CapabilityBindings') {
    const current = object(value) ? value : {};
    const bindings = newest(context.catalog.configs.CapabilityBindings ?? []);
    const bases = new Set(bindings.filter((c) => isKnowledgeBase(c) || isMailbox(c)).map((c) => c.Id));
    const options = bindings.filter((c) => !bases.has(c.Id));
    const aliasOf = (id: unknown) =>
      Object.keys(current).find((alias) => object(current[alias]) && (current[alias] as Data).Id === id);
    const capabilityOf = (c: { capability: unknown }) => (object(c.capability) ? String(c.capability.Id) : '');
    const listed = [
      ...options.map((c) => ({ id: String(c.Id), capability: c.Capability })),
      ...Object.values(current)
        .filter((ref): ref is Data => object(ref) && !bindings.some((c) => c.Id === ref.Id))
        .map((ref) => ({ id: String(ref.Id), capability: undefined })),
    ];
    return (
      <div className="config-field config-tags" data-field="capabilityBindings">
        <label htmlFor="capability-choices">{label}</label>
        <div className="chip-groups" role="group" id="capability-choices">
          {[...new Set(listed.map(capabilityOf))]
            .toSorted((left, right) => left.localeCompare(right))
            .map((capability) => (
              <Fragment key={capability}>
                <code>{capability}</code>
                <div className="chip-choices">
                  {listed
                    .filter((c) => capabilityOf(c) === capability)
                    .map((c) => {
                      const alias = aliasOf(c.id);
                      return (
                        <button
                          type="button"
                          key={c.id}
                          className="chip-choice"
                          aria-pressed={!!alias}
                          title={object(c.capability) ? String(c.capability.Id) : c.id}
                          onClick={() =>
                            alias
                              ? context.remove([...path, alias])
                              : context.set([...path, freeAlias(c.id, current)], { Id: c.id })
                          }
                        >
                          {c.id}
                        </button>
                      );
                    })}
                </div>
              </Fragment>
            ))}
        </div>
      </div>
    );
  }
  if (context.kind === 'Agents' && path.length === 1 && ['Prompt', 'SourceMemoryPrompt'].includes(String(last))) {
    const options = newest(context.catalog.configs.Prompts);
    const none = object(value) && value.Mode === 'None' && Object.keys(value).length === 1;
    const chosen = object(value) && value.Mode === 'Reference' && object(value.Reference) ? value.Reference : undefined;
    return (
      <div className="config-field" data-field={path.join('/')}>
        <label>
          {label}
          <Select
            value={none ? 'none' : chosen ? String(chosen.Id) : ''}
            aria-invalid={invalid}
            onChange={(event) => {
              if (event.target.value === '') context.remove(path);
              else if (event.target.value === 'none') context.set(path, { Mode: 'None' });
              else {
                const prompt = options.find((p) => String(p.Id) === event.target.value);
                if (prompt) context.set(path, { Mode: 'Reference', Reference: promptSelection(prompt, chosen) });
              }
            }}
          >
            <option value="">{t('recipePromptUnset')}</option>
            <option value="none">{t('recipeValueNone')}</option>
            <optgroup label={t('recipeValueReference')}>
              {chosen && !options.some((p) => p.Id === chosen.Id) && (
                <option value={String(chosen.Id)}>{String(chosen.Id)}</option>
              )}
              {options.map((prompt) => (
                <option key={String(prompt.Id)} value={String(prompt.Id)}>
                  {String(prompt.Id)}
                </option>
              ))}
            </optgroup>
          </Select>
        </label>
        <PromptLanguageChoice context={context} reference={chosen} path={[...path, 'Reference']} />
      </div>
    );
  }
  if (
    context.kind === 'Bindings' &&
    path.join('/') === 'Recipe/CandidateSelection' &&
    object(value) &&
    value.Kind === 'Model'
  ) {
    return (
      <fieldset className="config-group">
        <legend>{label}</legend>
        <Fields context={context} root={root} schema={{}} path={[...path, 'Binding']} depth={depth + 1} />
        <Fields context={context} root={root} schema={{}} path={[...path, 'Prompt']} depth={depth + 1} />
        <label>
          {t('modelSelection')}
          <Select
            value="Model"
            onChange={(e) =>
              context.set(path, e.target.value === 'Index' ? { Kind: 'Index', Index: 0 } : { Kind: 'Manual' })
            }
          >
            {['Model', 'Manual', 'Index'].map((v) => (
              <option key={v}>{v}</option>
            ))}
          </Select>
        </label>
      </fieldset>
    );
  }
  if (ref) {
    const saved =
      ref === 'Routes'
        ? (context.catalog.routes ?? [])
        : ref === 'Policies'
          ? (context.catalog.policies ?? [])
          : (context.catalog.configs[ref] ?? []);
    const choices =
      ref === 'Routes' && (context.kind === 'Recipes' || context.kind === 'Agents')
        ? modelRouteChoices(context.catalog.routes ?? [])
        : newest(saved);
    // An instance shows its name and driver; its ID never changes but says nothing to a person.
    const shown = (id: unknown) => (ref === 'Instances' ? instanceText(id, saved) : String(id));
    const chosen = object(value) && value.Id !== undefined ? value : undefined;
    // A configuration names another by ID; the Host resolves the revision.
    const base = chosen ? { Id: chosen.Id } : value;
    const encoded = JSON.stringify(base) ?? '';
    function selectReference(reference: Data) {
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
              const prompt = ref === 'Prompts' && choices.find((p) => p.Id === next.Id);
              selectReference(prompt ? promptSelection(prompt, chosen) : next);
            }}
          >
            {!choices.some((c) => chosen && c.Id === chosen.Id) && (
              <option value={encoded} disabled={!chosen} title={chosen ? String(chosen.Id) : undefined}>
                {chosen ? shown(chosen.Id) : t('valueNone')}
              </option>
            )}
            {choices.map((c) => (
              <option
                key={String(c.Id)}
                value={JSON.stringify({ Id: c.Id })}
                title={ref === 'Instances' ? String(c.Id) : undefined}
              >
                {shown(c.Id)}
              </option>
            ))}
          </Select>
        </label>
        {ref === 'Prompts' && <PromptLanguageChoice context={context} path={path} reference={chosen} />}
      </div>
    );
  }
  // A provider tool grant names a driver that has provider tools, then one of that driver's tools.
  if (path.length === 4 && path[0] === 'Permissions' && path[1] === 'NativeTools' && typeof path[2] === 'number') {
    const grant = at(context.body, path.slice(0, 3));
    const driver = object(grant) && typeof grant.Driver === 'string' ? grant.Driver : '';
    const field = path[3];
    const tools = providerTools(context.catalog.drivers);
    const choices =
      field === 'Driver'
        ? Object.keys(tools).map((id) => ({ value: id, label: driverName(id) }))
        : field === 'Tool'
          ? (tools[driver] ?? []).map((tool) => ({
              value: tool.Name,
              label: `${t(KIND_LABELS[tool.Kind])} · ${tool.Name}`,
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
              if (field === 'Driver' && object(grant))
                context.set(path.slice(0, 3), {
                  ...grant,
                  Driver: next,
                  Tool: (tools[next] ?? []).some((tool) => tool.Name === grant.Tool) ? grant.Tool : '',
                });
              else context.set(path, next);
            }}
          >
            {!choices.some((c) => c.value === value) && (
              <option value={String(value ?? '')}>{String(value || t('valueNone'))}</option>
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
  if (context.price && (last === 'EffectiveFromUnixMs' || last === 'EffectiveUntilUnixMs')) {
    const ms = Number(value);
    const stamp =
      typeof value === 'number' && ms >= 0 && ms < 253402300800000 ? new Date(ms).toISOString().slice(0, 16) : '';
    return (
      <label className="config-field">
        {label}
        <input
          type="datetime-local"
          min="1970-01-01T00:00"
          max="9999-12-31T23:59"
          value={stamp}
          onChange={(e) => context.set(path, e.target.value ? Date.parse(e.target.value + 'Z') : null)}
        />
      </label>
    );
  }
  if (last === 'Currency' && String(context.kind) === 'gateway') {
    return (
      <label className="config-field">
        {label}
        <CurrencySelect
          t={t}
          value={String(value ?? '')}
          disabled={context.price === 'existing'}
          change={(code) => {
            if (context.price === 'new') context.set([], { ...context.body, Currency: code, PricePerUnit: '' });
            else context.set(path, code);
          }}
        />
      </label>
    );
  }
  if (
    context.price &&
    last === 'Unit' &&
    (context.price === 'existing' || Object.hasOwn(metrics, String(context.body.Metric)))
  ) {
    if (value === 'Token' && context.quoteTokens) return null;
    return (
      <div className="config-field">
        {label}
        <span>{String(value)}</span>
      </div>
    );
  }
  if (context.price && last === 'Metric') {
    const code = String(value ?? '');
    const custom = !Object.hasOwn(metrics, code);
    return (
      <label className="config-field">
        {label}
        <Select
          value={custom ? '' : code}
          disabled={context.price === 'existing'}
          onChange={(e) =>
            context.set([], {
              ...context.body,
              Metric: e.target.value,
              Unit: unitFor(e.target.value),
              PricePerUnit: '',
            })
          }
        >
          {Object.keys(metrics).map((m) => (
            <option key={m} value={m}>
              {metricLabel(m, t)}
            </option>
          ))}
          <option value="">{t('rateOther')}</option>
        </Select>
        {custom && (
          <input
            disabled={context.price === 'existing'}
            value={code}
            onChange={(e) => context.set(path, e.target.value)}
          />
        )}
      </label>
    );
  }
  if (context.kind === 'SearchInstances' && path.length === 1 && path[0] === 'Provider' && context.catalog.research) {
    const choices = context.catalog.research.Providers;
    return (
      <label className="config-field">
        {label}
        <Select value={String(value ?? '')} onChange={(event) => context.set(path, event.target.value)}>
          {!choices.some((p) => p.Id === value) && (
            <option value={String(value ?? '')}>{String(value || t('valueNone'))}</option>
          )}
          {choices.map((p) => (
            <option key={p.Id} value={p.Id}>
              {p.Id}
            </option>
          ))}
        </Select>
      </label>
    );
  }
  if (context.kind === 'Bindings' && path.length === 2 && path[0] === 'Recipe' && path[1] === 'Profile') {
    const profiles = modelDriver(context.kind, context.body, context.catalog)?.ModelRecipes?.Profiles;
    if (profiles)
      return (
        <label className="config-field" data-field={path.join('/')}>
          {label}
          <Select value={String(value ?? '')} onChange={(event) => context.set(path, event.target.value)}>
            {!profiles.includes(String(value ?? '')) && (
              <option value={String(value ?? '')}>{String(value || t('valueNone'))}</option>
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
        <code>{typeof value === 'string' ? driverName(value) : ''}</code>
      </div>
    );
  if (
    context.kind === 'Workflows' &&
    path.length === 3 &&
    path[0] === 'Nodes' &&
    path[2] === 'Kind' &&
    context.catalog.nodes?.length
  )
    return (
      <label className="config-field" data-field={path.join('/')}>
        {label}
        <Select
          value={typeof value === 'string' ? value : ''}
          onChange={(event) => context.set(path, event.target.value)}
        >
          {!context.catalog.nodes.some((n) => n.Kind === value) && (
            <option value={String(value ?? '')}>{String(value || t('valueNone'))}</option>
          )}
          {context.catalog.nodes.map((n) => (
            <option key={n.Kind} value={n.Kind}>
              {n.Kind}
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
