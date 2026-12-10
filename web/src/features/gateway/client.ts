import { initial, initialConfig } from '../configuration/schema.ts';
import { gatewayCatalogKinds, gatewayConfigTypes, configDefinitions } from '../../configSchemas.ts';
import { GatewayConfigurationKinds, GatewayOperations, ProtocolLimits } from '@armillary/protocol';
import type { GatewayCatalogItem, GatewayConfiguration, GatewayCredentialReceipt } from '@armillary/protocol';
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
  items: Configuration[];
  nextId?: string;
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
  if (servedByCatalog(kind)) {
    return initialConfig(kind);
  }
  return initial({ $ref: `#/$defs/${gatewayConfigTypes[kind]}` }, { $defs: configDefinitions });
}
/** The group of gateway operations that serves a kind. The kind itself is the wire value in both groups. */
export function namespace(kind: Kind): 'catalog' | 'configurations' {
  return servedByCatalog(kind) ? 'catalog' : 'configurations';
}
/** The Host tests an instance at most once in this many milliseconds. */
export const TEST_GAP = 10_500;
/** Asks the Host to test an instance; a test that comes too soon is made when it is due. */
export async function testInstance(api: Api, instance: { id: string; revision: number }): Promise<unknown> {
  for (let attempt = 0; ; attempt++)
    try {
      return await send(api, { operation: 'instances/probe', input: { instance } });
    } catch (error) {
      if (attempt >= 2 || !(error instanceof Failure) || error.code !== 'gateway.probeInterval') throw error;
      await new Promise((resolve) => setTimeout(resolve, TEST_GAP));
    }
}
/** Why a test of an instance failed. */
export function testFault(t: Translate, error: unknown): string {
  if (!(error instanceof Failure)) return t('gatewayTestUnreachable');
  const status = object(error.params) ? error.params.status : undefined;
  if (typeof status === 'number')
    return t(status === 401 || status === 403 ? 'gatewayTestDenied' : 'gatewayTestRefused', { status: String(status) });
  if (/^(model|capability)\.(unavailable|transport)$/.test(error.code)) return t('gatewayTestUnreachable');
  if (/^(model|capability)\.(invalidJson|invalidOutput|output)$/.test(error.code)) return t('gatewayTestAnswer');
  return errorText(t, error, location.origin);
}
export function list(kind: Kind, afterId?: string): Command {
  return {
    operation: `${namespace(kind)}/list`,
    input: { kind, limit: PAGE_LIMIT, ...(afterId ? { afterId } : {}) },
  };
}
export function publication(kind: Kind, value: unknown, expectedRevision: number, operationId: string): Command {
  const group = namespace(kind);
  return {
    operation: `${group}/publish`,
    input: {
      expectedRevision,
      configuration: { kind, value },
      ...(group === 'configurations' ? { operationId } : {}),
    },
  };
}

type Check = (input: Input, value: Record<string, unknown>) => boolean;

const sameInstance: Check = (input, value) => equal(value.instance, input.instance);
const published: Check = (input, value) => equal(value, input.configuration);
const readBack: Check = (input, value) =>
  value.kind === input.kind &&
  object(value.value) &&
  object(input.reference) &&
  value.value.id === input.reference.id &&
  value.value.revision === input.reference.revision;

/** A page of configurations of `kind`: within the requested limit, ascending by identity after the cursor, and ending in its own cursor. */
function pageOf(kind: (input: Input) => unknown): Check {
  return (input, value) => {
    if (!Array.isArray(value.items) || value.items.length > Number(input.limit)) {
      return false;
    }
    let previous = String(input.afterId ?? '');
    for (const item of value.items) {
      if (
        !object(item) ||
        item.kind !== kind(input) ||
        !object(item.value) ||
        typeof item.value.id !== 'string' ||
        item.value.id <= previous
      ) {
        return false;
      }
      if (input.instance && !equal(item.value.instance, input.instance)) {
        return false;
      }
      previous = item.value.id;
    }
    return value.nextId === undefined || (value.items.length === Number(input.limit) && value.nextId === previous);
  };
}
const requestedKind = pageOf((input) => input.kind);

/** Whether one usage record is consistent in itself and matches every filter of the query. */
function usageRecord(input: Input, item: Record<string, unknown>): boolean {
  if (!object(item.call) || !object(item.attempt)) {
    return false;
  }
  const { call, attempt } = item;
  const decision = attempt.decision;
  if (
    !object(decision) ||
    call.callId !== attempt.callId ||
    decision.callId !== call.callId ||
    decision.attemptId !== attempt.attemptId ||
    decision.consumer !== call.consumer
  ) {
    return false;
  }
  if (
    (input.consumer && call.consumer !== input.consumer) ||
    (input.callId && call.callId !== input.callId) ||
    (input.state && attempt.state !== input.state)
  ) {
    return false;
  }
  const createdAt = Number(attempt.createdAtUnixMs);
  if (createdAt < Number(input.fromUnixMs) || createdAt >= Number(input.untilUnixMs)) {
    return false;
  }
  if (!input.instanceId) {
    return true;
  }
  return (
    object(decision.target) && object(decision.target.instance) && decision.target.instance.id === input.instanceId
  );
}
const usagePage: Check = (input, value) => {
  if (!Array.isArray(value.items) || value.items.length > Number(input.limit)) {
    return false;
  }
  let previous = Number(input.afterSequence ?? 0);
  for (const item of value.items) {
    if (!object(item) || typeof item.sequence !== 'number' || item.sequence <= previous || !usageRecord(input, item)) {
      return false;
    }
    previous = item.sequence;
  }
  return (
    value.nextSequence === undefined || (value.items.length === Number(input.limit) && value.nextSequence === previous)
  );
};

// Every gateway operation with the check that its response answers the request that was sent.
const identities: Record<Operation, Check> = {
  'configurations/list': requestedKind,
  'configurations/read': readBack,
  'configurations/publish': published,
  'catalog/list': requestedKind,
  'catalog/read': readBack,
  'catalog/publish': published,
  // A roster lists the model bindings of one instance.
  'rosters/list': pageOf(() => 'bindings'),
  'instances/status': sameInstance,
  'instances/probe': sameInstance,
  'health/read': sameInstance,
  'credentials/status': (input, value) => value.secretRef === input.secretRef,
  'credentials/write': (input, value) =>
    value.secretRef === input.secretRef &&
    value.operationId === input.operationId &&
    value.appliedRevision === Number(input.expectedRevision ?? 0) + 1 &&
    object(value.status) &&
    value.status.secretRef === input.secretRef,
  'usage/query': usagePage,
};

export async function send<T>(api: Pick<Api, 'features' | 'request'>, command: Command): Promise<T> {
  const operation = GatewayOperations.find(([path]) => path === command.operation);
  if (!operation) {
    throw new Failure('gateway.operationNotFound', 'Unknown gateway operation', true);
  }
  if (
    !supports(api, 'modelGatewayManagement') ||
    (command.operation === 'credentials/write' && !supports(api, 'managedModelCredentials'))
  ) {
    throw new Failure('gateway.unsupported', 'Host does not support this operation', true);
  }
  if (new TextEncoder().encode(JSON.stringify(command.input)).length > ProtocolLimits.requestBytes) {
    throw new Failure('request.tooLarge', 'Request exceeds its size limit', true);
  }
  try {
    validate(operation[1], command.input);
  } catch {
    throw new Failure('request.invalid', 'Invalid gateway request', true);
  }
  let value: unknown;
  try {
    value = await api.request(tableRoute(operation), command.input);
  } catch (error) {
    if (command.operation === 'credentials/write') {
      // The fault text of the Host is replaced: it may quote the request, which carries the credential.
      throw new Failure(
        error instanceof Failure ? error.code : 'connection.failed',
        'Credential write could not be confirmed',
        error instanceof Failure && error.rejected,
      );
    }
    throw error;
  }
  validate(operation[2], value);
  if (!object(value) || !identities[command.operation](command.input, value)) {
    throw new Failure('protocol.identity', 'Gateway response belongs to another selection');
  }
  return value as T;
}
export class Publisher {
  pending: Command | null = null;
  busy = false;
  async publish(api: Pick<Api, 'features' | 'request'>, command?: Command): Promise<Configuration> {
    if (this.busy) throw new Failure('gateway.pending', 'A publication is in progress', true);
    if (command && this.pending) throw new Failure('gateway.pending', 'Resolve the original publication first', true);
    const retry = !!this.pending;
    if (command) this.pending = structuredClone(command);
    const pending = this.pending;
    if (!pending) throw new Failure('gateway.pending', 'No pending publication', true);
    this.busy = true;
    try {
      // Native catalog publication is CAS-only. Read back the exact revision before retrying.
      if (retry && pending.operation === 'catalog/publish') {
        const config = pending.input.configuration as Configuration;
        try {
          const found = await send<Configuration>(api, {
            operation: 'catalog/read',
            input: { kind: config.kind, reference: { id: config.value.id, revision: config.value.revision } },
          });
          if (!equal(found, config))
            throw new Failure('config.revisionConflict', 'That revision has different content', true);
          this.pending = null;
          return found;
        } catch (error) {
          if (!(error instanceof Failure) || error.code !== 'config.missing') throw error;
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
    if (this.busy) throw new Failure('gateway.pending', 'Credential write is in progress', true);
    if (this.pending && !equal(this.pending, intent))
      throw new Failure('gateway.pending', 'Retry the original credential operation', true);
    const retry = !!this.pending;
    // Keep only metadata. Neither credentials nor their digests become a UI draft.
    this.pending = { ...intent };
    this.busy = true;
    try {
      const result = await send<GatewayCredentialReceipt>(api, {
        operation: 'credentials/write',
        input: { ...intent, value },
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
