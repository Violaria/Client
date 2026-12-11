import { ProtocolLimits, ProtocolHeader, CurrentProtocolVersion } from '@armillary/protocol';
import type { AttentionEvent, GatewayInstanceStatus, HostHealth, ProtocolMeta } from '@armillary/protocol';
import { boundedJson, followAttention, REQUEST_TIMEOUT_MS, responseFailure, supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import type { Route } from '../../routes.ts';
import { list, send } from '../gateway/client.ts';
import type { Page } from '../gateway/client.ts';

export const PEER_LIMIT = 8;

export function loginOrigin(value: string): string {
  const url = URL.parse(value.trim());
  if (!url || !['http:', 'https:'].includes(url.protocol) || ![url.origin, url.origin + '/'].includes(value.trim())) {
    throw new Failure('Request.Invalid', 'Enter a complete HTTP or HTTPS Host origin without a path');
  }
  return url.origin;
}

export function sessionUrl(origin: string, session: string): string {
  const url = new URL(origin);
  url.searchParams.set('session', session);
  return url.href;
}

export async function readHostHealth(api: Api): Promise<HostHealth> {
  const value = await api.request(route('Health'), undefined, {}, { bytes: ProtocolLimits.EventFrameBytes });
  validate('HostHealth', value);
  return value as HostHealth;
}

export async function instanceHealth(api: Api, after?: string) {
  const page = await send<Page>(api, list('Instances', after));
  const items = await Promise.all(
    page.Items.map(({ Value: value }) => {
      const instance = { Id: value.Id, Revision: value.Revision };
      return send<GatewayInstanceStatus>(api, { operation: 'Instances/Status', input: { Instance: instance } });
    }),
  );
  return { items, nextId: page.NextId };
}

export interface AttentionSource {
  read: (target: Route, signal: AbortSignal, bytes: number) => Promise<unknown>;
  observe: (
    cursor: string,
    signal: AbortSignal,
    apply: (event: AttentionEvent) => void,
    connected: (value: boolean) => void,
  ) => Promise<void>;
}

export function localAttention(api: Api): AttentionSource {
  return {
    read: (target, signal, bytes) => api.request(target, undefined, {}, { bytes, signal }),
    observe: (...args) => api.observeAttention(...args),
  };
}

export class Peer implements AttentionSource {
  #key: string;
  #hostId = '';
  displayName?: string;

  constructor(
    readonly origin: string,
    key: string,
  ) {
    const url = new URL(loginOrigin(origin));
    // The Server enforces the same scheme rule at its dashboard configuration boundary.
    if (url.protocol !== 'https:' && !/^(localhost|127(\.\d{1,3}){3}|\[::1\])$/.test(url.hostname)) {
      throw new Failure('Request.Invalid', 'A peer must use HTTPS or loopback HTTP');
    }
    this.#key = key.trim();
    if (!this.#key) throw new Failure('Auth.Required', 'A peer key is required');
  }

  get hostId(): string {
    return this.#hostId;
  }

  async identify(signal: AbortSignal) {
    const value = await this.read(route('Discover'), signal, ProtocolLimits.EventFrameBytes);
    validate('ProtocolMeta', value);
    const meta = value as ProtocolMeta;
    if (!meta.SupportedProtocols.includes(CurrentProtocolVersion)) {
      throw new Failure('Protocol.UnsupportedVersion', 'Unsupported peer Protocol');
    }
    if (!supports({ features: meta.Features }, 'AttentionView')) {
      throw new Failure('Request.Invalid', 'The peer does not offer attention');
    }
    if (this.#hostId && this.#hostId !== meta.ServerInstanceId) {
      throw new Failure('Protocol.Identity', 'The peer at this origin changed');
    }
    this.#hostId = meta.ServerInstanceId;
    this.displayName = meta.DisplayName;
  }

  async read(target: Route, signal: AbortSignal, bytes: number): Promise<unknown> {
    const deadline = AbortSignal.any([signal, AbortSignal.timeout(REQUEST_TIMEOUT_MS)]);
    const response = await this.open(target, deadline);
    const value = await boundedJson(response, bytes);
    if (!response.ok) throw responseFailure(value, response.status);
    return value;
  }

  observe(
    cursor: string,
    signal: AbortSignal,
    apply: (event: AttentionEvent) => void,
    connected: (value: boolean) => void,
  ) {
    return followAttention(
      cursor,
      signal,
      apply,
      async (target, connection) => {
        await this.identify(connection);
        return this.open(target, connection);
      },
      undefined,
      connected,
    );
  }

  private open(target: Route, signal: AbortSignal): Promise<Response> {
    if (target.method !== 'GET' || !['Discover', 'ListAttention', 'AttentionEvents'].includes(target.operation)) {
      throw new Failure('Request.Invalid', 'The peer operation is read-only');
    }
    return fetch(this.origin + target.path, {
      credentials: 'omit',
      redirect: 'error',
      cache: 'no-store',
      headers: { [ProtocolHeader]: CurrentProtocolVersion, Authorization: `Bearer ${this.#key}` },
      signal,
    });
  }
}
