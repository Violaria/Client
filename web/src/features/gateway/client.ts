import { initial, initialConfig } from '../configuration/schema.ts';
import { gatewayCatalogKinds, gatewayConfigTypes, configDefinitions } from '../../configSchemas.ts';
import { GatewayConfigurationKinds, GatewayOperations, ProtocolLimits } from '@armillary/protocol';
import type {
  GatewayCatalogItem,
  GatewayConfiguration,
  GatewayCredentialReceipt,
  GatewayRatePage,
  GatewayRateReading,
  VersionRef,
} from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { tableRoute } from '../../routes.ts';
import { errorText } from '../../l10n.ts';
import type { Translate } from '../../l10n.ts';
import { Failure, validate } from '../../protocol.ts';
import { equal, object } from '../configuration/editor.ts';

/** Configurations requested per page of a list. */
const PAGE_LIMIT = 50;

/** A registered configuration kind the gateway serves through its catalog. */
type CatalogKind = (typeof gatewayCatalogKinds)[number];
/** A configuration kind of the gateway's own, as the Protocol registers it. */
type GatewayKind = (typeof GatewayConfigurationKinds)[number][0];
/** Every kind the gateway page edits: the catalog kinds, then the gateway's own. */
export const kinds: readonly Kind[] = [...gatewayCatalogKinds, ...GatewayConfigurationKinds.map(([kind]) => kind)];
export type Kind = CatalogKind | GatewayKind;
export type Configuration = GatewayCatalogItem | GatewayConfiguration;
export interface Page {
  Items: Configuration[];
  Budgets?: import('@armillary/protocol').GatewayBudgetBalance[];
  NextId?: string;
}
/** The sub-path of a row of the Protocol gateway operation table. */
export type Operation = (typeof GatewayOperations)[number][0];
export interface Command {
  operation: Operation;
  input: Record<string, unknown>;
}
type Input = Command['input'];

function servedByCatalog(kind: Kind): kind is CatalogKind {
  return (gatewayCatalogKinds as readonly string[]).includes(kind);
}
export function initialConfiguration(kind: Kind): unknown {
  if (kind === 'Prices')
    return {
      Id: operationId(),
      Revision: 1,
      Instance: { Id: '' },
      Metric: 'Input',
      Unit: 'Token',
      Currency: 'USD',
      PricePerUnit: '',
      EffectiveFromUnixMs: Date.now(),
    };
  if (servedByCatalog(kind)) {
    return initialConfig(kind);
  }
  if (kind === 'Quotas')
    return {
      Id: '',
      Revision: 1,
      Enabled: true,
      Limits: [
        {
          Id: 'monthly',
          Metric: 'Cost',
          Unit: 'Currency',
          Currency: 'USD',
          Limit: '0',
          Calendar: 'Month',
          TimeZone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
          PeriodSeconds: 2678400,
          PeriodAnchorUnixMs: 0,
          ExchangeRates: [],
        },
      ],
    };
  return initial({ $ref: `#/$defs/${gatewayConfigTypes[kind]}` }, { $defs: configDefinitions });
}
/** The group of gateway operations that serves a kind. The kind itself is the wire value in both groups. */
export function namespace(kind: Kind): 'Catalog' | 'Configurations' {
  return servedByCatalog(kind) ? 'Catalog' : 'Configurations';
}
/** The Host tests an instance at most once in this many milliseconds. */
export const TEST_GAP = 10_500;
/** Asks the Host to test an instance; a test that comes too soon is made when it is due. */
export async function testInstance(api: Api, instance: { Id: string; Revision: number }): Promise<unknown> {
  for (let attempt = 0; ; attempt++)
    try {
      return await send(api, { operation: 'Instances/Probe', input: { Instance: instance } });
    } catch (error) {
      if (attempt >= 2 || !(error instanceof Failure) || error.code !== 'Gateway.ProbeInterval') throw error;
      await new Promise((resolve) => setTimeout(resolve, TEST_GAP));
    }
}
/** Why a test of an instance failed. */
export function testFault(t: Translate, error: unknown): string {
  if (!(error instanceof Failure)) return t('gatewayTestUnreachable');
  const status = object(error.params) ? error.params.Status : undefined;
  if (typeof status === 'number')
    return t(status === 401 || status === 403 ? 'gatewayTestDenied' : 'gatewayTestRefused', { Status: String(status) });
  if (/^(Model|Capability)\.(Unavailable|Transport)$/.test(error.code)) return t('gatewayTestUnreachable');
  if (/^(Model|Capability)\.(InvalidJson|InvalidOutput|Output)$/.test(error.code)) return t('gatewayTestAnswer');
  return errorText(t, error, location.origin);
}
export function list(kind: Kind, afterId?: string): Command {
  return {
    operation: `${namespace(kind)}/List`,
    input: { Kind: kind, Limit: PAGE_LIMIT, ...(afterId ? { AfterId: afterId } : {}) },
  };
}
export function publication(kind: Kind, value: unknown, expectedRevision: number, operationId: string): Command {
  const group = namespace(kind);
  return {
    operation: `${group}/Publish`,
    input: {
      ExpectedRevision: expectedRevision,
      Configuration: { Kind: kind, Value: value },
      ...(group === 'Configurations' ? { OperationId: operationId } : {}),
    },
  };
}

type Check = (input: Input, value: Record<string, unknown>) => boolean;

const sameInstance: Check = (input, value) => equal(value.Instance, input.Instance);
const published: Check = (input, value) => equal(value, input.Configuration);
const readBack: Check = (input, value) =>
  value.Kind === input.Kind &&
  object(value.Value) &&
  object(input.Reference) &&
  value.Value.Id === input.Reference.Id &&
  value.Value.Revision === input.Reference.Revision;

/** A page of configurations of `kind`: within the requested limit, ascending by identity after the cursor, and ending in its own cursor. */
function pageOf(kind: (input: Input) => unknown): Check {
  return (input, value) => {
    if (!Array.isArray(value.Items) || value.Items.length > Number(input.Limit)) {
      return false;
    }
    let previous = String(input.AfterId ?? '');
    for (const item of value.Items) {
      if (
        !object(item) ||
        item.Kind !== kind(input) ||
        !object(item.Value) ||
        typeof item.Value.Id !== 'string' ||
        item.Value.Id <= previous
      ) {
        return false;
      }
      if (input.Instance && !equal(item.Value.Instance, input.Instance)) {
        return false;
      }
      previous = item.Value.Id;
    }
    return value.NextId === undefined || (value.Items.length === Number(input.Limit) && value.NextId === previous);
  };
}
const requestedKind = pageOf((input) => input.Kind);

/** Whether one usage record is consistent in itself and matches every filter of the query. */
function usageRecord(input: Input, item: Record<string, unknown>): boolean {
  if (!object(item.Call) || !object(item.Attempt)) {
    return false;
  }
  const { Call: call, Attempt: attempt } = item;
  const decision = attempt.Decision;
  if (
    !object(decision) ||
    call.CallId !== attempt.CallId ||
    decision.CallId !== call.CallId ||
    decision.AttemptId !== attempt.AttemptId ||
    decision.Consumer !== call.Consumer
  ) {
    return false;
  }
  if (
    (input.Consumer && call.Consumer !== input.Consumer) ||
    (input.CallId && call.CallId !== input.CallId) ||
    (input.State && attempt.State !== input.State)
  ) {
    return false;
  }
  const createdAt = Number(attempt.CreatedAtUnixMs);
  if (createdAt < Number(input.FromUnixMs) || createdAt >= Number(input.UntilUnixMs)) {
    return false;
  }
  if (!input.InstanceId) {
    return true;
  }
  return (
    object(decision.Target) && object(decision.Target.Instance) && decision.Target.Instance.Id === input.InstanceId
  );
}
const usagePage: Check = (input, value) => {
  if (!Array.isArray(value.Items) || value.Items.length > Number(input.Limit)) {
    return false;
  }
  let previous = Number(input.AfterSequence ?? 0);
  for (const item of value.Items) {
    if (!object(item) || typeof item.Sequence !== 'number' || item.Sequence <= previous || !usageRecord(input, item)) {
      return false;
    }
    previous = item.Sequence;
  }
  return (
    value.NextSequence === undefined || (value.Items.length === Number(input.Limit) && value.NextSequence === previous)
  );
};

// Every gateway operation with the check that its response answers the request that was sent.
const identities: Record<Operation, Check> = {
  'Billing/Exchange': (i, v) =>
    v.Kind === 'ExchangeRates' &&
    i.From === v.From &&
    i.To === v.To &&
    !!v.Rate &&
    !!v.Source &&
    typeof v.EffectiveFromUnixMs === 'number',
  'Billing/Subscribe': (i, v) =>
    v.Kind === 'ExchangeRates' && i.From === v.From && i.To === v.To && !!v.Rate && !!v.Source,
  'Billing/Read': (_, v) => typeof v.ReportingCurrency === 'string',
  'Billing/Publish': (input, v) => equal(input, v),
  'Billing/Review': (input, v) => equal(input, v.Request),
  'Billing/Reestimate': (input, v) => equal(input, v.Request),
  'PriceBooks/Read': (input, value) => value.Provider === input.Provider,
  'PriceBooks/Quote': (input, value) => equal(value.Request, input),
  'Models/Change': (input, value) =>
    object(value.Target) &&
    value.Target.Id === input.Target &&
    (input.ProviderModel === undefined || value.Target.ProviderModel === input.ProviderModel) &&
    (input.Confirm === undefined
      ? value.Applied === false
      : value.Applied === true && value.Digest === input.Confirm && value.CostIssue === undefined),
  'Configurations/List': requestedKind,
  'Configurations/Read': readBack,
  'Configurations/Publish': published,
  'Catalog/List': requestedKind,
  'Catalog/Read': readBack,
  'Catalog/Publish': published,
  // A roster lists the model bindings of one instance.
  'Rosters/List': pageOf(() => 'Bindings'),
  'Rates/List': (input, value) =>
    Array.isArray(value.Items) &&
    value.Items.length <= Number(input.Limit) &&
    (value.Next === undefined || (value.Items.length > 0 && value.Next === Number(input.Offset) + value.Items.length)),
  'Instances/Status': sameInstance,
  'Instances/Probe': sameInstance,
  'Health/Read': sameInstance,
  'Credentials/Status': (input, value) => value.SecretRef === input.SecretRef,
  'Credentials/Write': (input, value) =>
    value.SecretRef === input.SecretRef &&
    value.OperationId === input.OperationId &&
    value.AppliedRevision === Number(input.ExpectedRevision ?? 0) + 1 &&
    object(value.Status) &&
    value.Status.SecretRef === input.SecretRef,
  'Usage/Query': usagePage,
};

export async function send<T>(
  api: Pick<Api, 'features' | 'request'>,
  command: Command,
  signal?: AbortSignal,
): Promise<T> {
  const operation = GatewayOperations.find(([path]) => path === command.operation);
  if (!operation) {
    throw new Failure('Gateway.OperationNotFound', 'Unknown gateway operation', true);
  }
  if (
    !supports(api, 'ModelGatewayManagement') ||
    (command.operation === 'Credentials/Write' && !supports(api, 'ManagedModelCredentials'))
  ) {
    throw new Failure('Gateway.Unsupported', 'Host does not support this operation', true);
  }
  if (new TextEncoder().encode(JSON.stringify(command.input)).length > ProtocolLimits.RequestBytes) {
    throw new Failure('Request.TooLarge', 'Request exceeds its size limit', true);
  }
  try {
    validate(operation[1], command.input);
  } catch {
    throw new Failure('Request.Invalid', 'Invalid gateway request', true);
  }
  let value: unknown;
  try {
    value = await api.request(tableRoute(operation), command.input, {}, signal ? { signal } : undefined);
  } catch (error) {
    if (command.operation === 'Credentials/Write') {
      // The fault text of the Host is replaced: it may quote the request, which carries the credential.
      throw new Failure(
        error instanceof Failure ? error.code : 'Connection.Failed',
        'Credential write could not be confirmed',
        error instanceof Failure && error.rejected,
      );
    }
    throw error;
  }
  validate(operation[2], value);
  if (!object(value) || !identities[command.operation](command.input, value)) {
    throw new Failure('Protocol.Identity', 'Gateway response belongs to another selection');
  }
  return value as T;
}
export class Publisher {
  pending: Command | null = null;
  busy = false;
  async publish(api: Pick<Api, 'features' | 'request'>, command?: Command): Promise<Configuration> {
    if (this.busy) throw new Failure('Gateway.Pending', 'A publication is in progress', true);
    if (command && this.pending) throw new Failure('Gateway.Pending', 'Resolve the original publication first', true);
    const retry = !!this.pending;
    if (command) this.pending = structuredClone(command);
    const pending = this.pending;
    if (!pending) throw new Failure('Gateway.Pending', 'No pending publication', true);
    this.busy = true;
    try {
      // Native catalog publication is CAS-only. Read back the exact revision before retrying.
      if (retry && pending.operation === 'Catalog/Publish') {
        const config = pending.input.Configuration as Configuration;
        try {
          const found = await send<Configuration>(api, {
            operation: 'Catalog/Read',
            input: { Kind: config.Kind, Reference: { Id: config.Value.Id, Revision: config.Value.Revision } },
          });
          if (!equal(found, config))
            throw new Failure('Config.RevisionConflict', 'That revision has different content', true);
          this.pending = null;
          return found;
        } catch (error) {
          if (!(error instanceof Failure) || error.code !== 'Config.Missing') throw error;
        }
      }
      const value = await send<Configuration>(api, pending);
      this.pending = null;
      return value;
    } catch (error) {
      if (!retry && error instanceof Failure && error.rejected) this.pending = null;
      throw error;
    } finally {
      this.busy = false;
    }
  }
}
export type SecretIntent = { secretRef: string; expectedRevision: number; operationId: string };
export class CredentialWriter {
  pending: SecretIntent | null = null;
  busy = false;
  async write(
    api: Pick<Api, 'features' | 'request'>,
    intent: SecretIntent,
    value: string,
  ): Promise<GatewayCredentialReceipt> {
    if (this.busy) throw new Failure('Gateway.Pending', 'Credential write is in progress', true);
    if (this.pending && !equal(this.pending, intent))
      throw new Failure('Gateway.Pending', 'Retry the original credential operation', true);
    const retry = !!this.pending;
    // Keep only metadata. Neither credentials nor their digests become a UI draft.
    this.pending = { ...intent };
    this.busy = true;
    try {
      const result = await send<GatewayCredentialReceipt>(api, {
        operation: 'Credentials/Write',
        input: {
          SecretRef: intent.secretRef,
          ExpectedRevision: intent.expectedRevision,
          OperationId: intent.operationId,
          Value: value,
        },
      });
      this.pending = null;
      return result;
    } catch (error) {
      if (!retry && error instanceof Failure && error.rejected) this.pending = null;
      throw error;
    } finally {
      this.busy = false;
    }
  }
}

// randomUUID is unavailable on some private HTTP LAN origins.
export function operationId() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (v) => v.toString(16).padStart(2, '0')).join('');
}

/** The account in view may share its ID with another scope or a past policy. */
export async function activeRate(
  api: Pick<Api, 'features' | 'request'>,
  id: string,
  policy: VersionRef | undefined,
  signal: AbortSignal,
): Promise<GatewayRateReading | undefined> {
  let offset = 0;
  while (!signal.aborted) {
    const page = await send<GatewayRatePage>(
      api,
      { operation: 'Rates/List', input: { Offset: offset, Limit: PAGE_LIMIT } },
      signal,
    );
    const found = page.Items.find(
      (item) =>
        item.Id === id &&
        (policy
          ? item.Scope === 'Instance' && item.Policy?.Id === policy.Id && item.Policy.Revision === policy.Revision
          : item.Scope === 'Principal'),
    );
    if (found || page.Next === undefined) return found;
    offset = page.Next;
  }
}
