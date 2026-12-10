import { Features, ProtocolHeaders, ProtocolLimits, CurrentProtocolVersion, ProtocolHeader } from '@armillary/protocol';
import type {
  ArtifactRef,
  AttentionEvent,
  AuthIdentity,
  BrowserLogin,
  ErrorInfo,
  Event,
  ModelCallEvent,
  ProtocolMeta,
  Scope,
} from '@armillary/protocol';
import {
  AttentionDecoder,
  CallDecoder,
  Failure,
  SseDecoder,
  Projection,
  ownedBySession,
  validate,
  validateSnapshot,
} from './protocol.ts';
import type { Snapshot } from './protocol.ts';
import { route } from './routes.ts';
import type { Operation, Route } from './routes.ts';

/** First delay before reconnecting an event stream; each further consecutive failure doubles it. */
export const RECONNECT_INITIAL_MS = ProtocolLimits.reconnectInitialMilliseconds;
/** Longest delay between reconnection attempts. */
export const RECONNECT_LIMIT_MS = ProtocolLimits.reconnectLimitMilliseconds;
/**
 * Longest silence accepted on an event stream, from the request to the response and between two frames. The Host
 * sends a keep-alive more often than this, so a stream silent for this long is a lost connection.
 */
export const STREAM_IDLE_LIMIT_MS = ProtocolLimits.eventIdleMilliseconds;
/** Consecutive snapshot reloads without an accepted event before observation fails. */
const RESET_LIMIT = 3;
/** Longest wait for a response before a request counts as unreachable. */
export const REQUEST_TIMEOUT_MS = 30000;
/** Codes of an event stream that could not be opened or kept. Observation reconnects after them. */
const lostStreamCodes: ReadonlySet<string> = new Set(['connection.stream', 'connection.idle']);
/** Codes of an event stream whose cursor the Host can no longer serve. Observation reloads the snapshot after them. */
const resetCodes: ReadonlySet<string> = new Set(['events.gap', 'events.resetRequired']);
/** The events that end a model call. */
const callEnded: ReadonlySet<string> = new Set(['call.completed', 'call.failed', 'call.cancelled', 'call.unknown']);
/** Operations whose request may name a skill explicitly. */
const skillOperations: ReadonlySet<Operation> = new Set<Operation>([
  'createRun',
  'enqueueSessionInput',
  'createSessionCron',
]);

export function reconnectDelay(failures: number, initial = RECONNECT_INITIAL_MS): number {
  return Math.min(RECONNECT_LIMIT_MS, initial * 2 ** (failures - 1));
}

/** A feature identifier the Protocol registers. */
export type Feature = (typeof Features)[number][0];

/** Whether the Host announced a registered feature. */
export function supports(host: { features: readonly string[] }, feature: Feature): boolean {
  return host.features.includes(feature);
}

/** The failure a non-success response reports. Only a 4xx response proves the command was rejected. */
export function responseFailure(value: unknown, status: number): Failure {
  const error = (value as { error?: unknown } | null)?.error;
  try {
    validate('ErrorInfo', error);
  } catch {
    return new Failure('protocol.invalid', 'Invalid structured error');
  }
  const info = error as ErrorInfo;
  return new Failure(info.code, info.message, status >= 400 && status < 500, info.class, info.params);
}

/** Whether a request body names a skill explicitly. */
function namesSkill(body: unknown): boolean {
  return typeof body === 'object' && body !== null && 'skill' in body && Boolean(body.skill);
}

/** Settles as `pending` does, or fails with `connection.idle` when `pending` is still unsettled after the stream idle limit. */
async function withinIdleLimit<Value>(pending: Promise<Value>): Promise<Value> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const silence = new Promise<never>((_resolve, reject) => {
    timer = setTimeout(() => reject(new Failure('connection.idle', 'Event stream went silent')), STREAM_IDLE_LIMIT_MS);
  });
  try {
    return await Promise.race([pending, silence]);
  } finally {
    clearTimeout(timer);
  }
}

/** Waits for `milliseconds`, or until `signal` aborts. */
export function pause(milliseconds: number, signal: AbortSignal): Promise<void> {
  return new Promise<void>((resolve) => {
    const finish = () => {
      clearTimeout(timer);
      signal.removeEventListener('abort', finish);
      resolve();
    };
    const timer = setTimeout(finish, milliseconds);
    signal.addEventListener('abort', finish, { once: true });
  });
}

/** Reads the body of an artifact response, refusing more bytes than the reference declares or the Protocol allows. */
async function artifactBytes(body: ReadableStream<Uint8Array>, ref: ArtifactRef): Promise<Uint8Array<ArrayBuffer>[]> {
  const reader = body.getReader();
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let size = 0;
  try {
    while (true) {
      const next = await reader.read();
      if (next.done) {
        break;
      }
      size += next.value.length;
      if (size > Number(ref.size) || size > ProtocolLimits.artifactBytes) {
        throw new Failure('artifact.limit', 'Artifact exceeds expected size');
      }
      chunks.push(new Uint8Array(next.value));
    }
  } finally {
    // The download is over either way; a reader that cannot be cancelled has already released the body.
    await reader.cancel().catch(() => {});
  }
  if (String(size) !== ref.size) {
    throw new Failure('artifact.size', 'Artifact size differs');
  }
  return chunks;
}

/** One observation of a Session's event stream: the applied cursor and the callbacks that receive what the stream delivers. */
interface Observation {
  session: string;
  projection: Projection;
  signal: AbortSignal;
  onEvent: (event: Event) => void;
  /** Called for every frame the stream delivers, an event or a keep-alive. */
  onFrame: () => void;
}

export interface ReadPolicy {
  bytes: number;
  signal?: AbortSignal;
}
export async function boundedJson(response: Response, limit: number): Promise<unknown> {
  if (!response.body) throw new Failure('protocol.invalid', 'Missing response body');
  const reader = response.body.getReader();
  const decoder = new TextDecoder('utf-8', { fatal: true });
  let count = 0,
    text = '';
  try {
    while (true) {
      const chunk = await reader.read();
      if (chunk.done) break;
      count += chunk.value.length;
      if (count > limit) throw new Failure('protocol.invalid', 'Response exceeds its byte limit');
      text += decoder.decode(chunk.value, { stream: true });
    }
    return JSON.parse(text + decoder.decode());
  } catch (error) {
    if (error instanceof SyntaxError || error instanceof TypeError) {
      throw new Failure('protocol.invalid', 'Invalid JSON response');
    }
    throw error;
  } finally {
    // Parsing is complete or failed; cancellation only releases the remaining response.
    await reader.cancel().catch(() => {});
  }
}

/** Follows one Host's attention stream with its own cursor, reconnect delay and cancellation. */
export async function followAttention(
  after: string,
  signal: AbortSignal,
  onEvent: (event: AttentionEvent) => void,
  open: (target: Route, signal: AbortSignal) => Promise<Response>,
  initial = RECONNECT_INITIAL_MS,
  connectionChanged?: (connected: boolean) => void,
): Promise<void> {
  let cursor = after;
  let failures = 0;
  while (!signal.aborted) {
    const connection = new AbortController();
    const disconnect = () => connection.abort();
    signal.addEventListener('abort', disconnect, { once: true });
    try {
      const target = route('attentionEvents', {}, { after: cursor });
      const request = open(target, connection.signal).catch((error: unknown) => {
        if (error instanceof Failure) throw error;
        throw new Failure('connection.stream', 'Could not open event stream');
      });
      const response = await withinIdleLimit(request);
      if (!response.ok) {
        if (response.status >= 500) throw new Failure('connection.stream', 'Event endpoint unavailable');
        throw responseFailure(
          await withinIdleLimit(boundedJson(response, ProtocolLimits.eventFrameBytes)),
          response.status,
        );
      }
      if (!response.body) throw new Failure('protocol.invalid', 'Missing response body');
      connectionChanged?.(true);
      const reader = response.body.getReader();
      const decoder = new AttentionDecoder();
      try {
        while (!signal.aborted) {
          const chunk = reader.read().catch(() => {
            throw new Failure('connection.stream', 'Event stream disconnected');
          });
          const result = await withinIdleLimit(chunk);
          if (result.done) break;
          failures = 0;
          for (const event of decoder.push(result.value)) {
            onEvent(event);
            cursor = event.sequence;
          }
        }
      } finally {
        connection.abort();
        await reader.cancel().catch(() => {});
      }
    } catch (error) {
      if (signal.aborted) return;
      if (!(error instanceof Failure) || !lostStreamCodes.has(error.code)) throw error;
    } finally {
      signal.removeEventListener('abort', disconnect);
      connection.abort();
    }
    if (signal.aborted) return;
    connectionChanged?.(false);
    failures++;
    await pause(reconnectDelay(failures, initial), signal);
  }
}

export class Api {
  csrf = '';
  hostId = '';
  displayName?: string;
  /** The principal, credential and effective access of the browser session. */
  identity: AuthIdentity | null = null;
  features: string[] = [];
  reconnectInitialMs = RECONNECT_INITIAL_MS;

  /** A command refused for its CSRF token did not run: the token is read again from the session and the command sent once more. */
  async request(
    target: Route,
    body?: unknown,
    extra: Record<string, string> = {},
    read?: ReadPolicy,
  ): Promise<unknown> {
    try {
      return await this.send(target, body, extra, read);
    } catch (error) {
      if (!(error instanceof Failure) || error.code !== 'auth.csrf') {
        throw error;
      }
      await this.session();
      return this.send(target, body, extra, read);
    }
  }

  /** Opens a browser session with `key`, or reads the CSRF token and identity of the open one. */
  private async session(key?: string): Promise<void> {
    this.signedIn(await this.send(route('browserLogin'), undefined, key ? { Authorization: `Bearer ${key}` } : {}));
  }

  private signedIn(result: unknown): void {
    validate('BrowserLogin', result);
    const login = result as BrowserLogin;
    this.csrf = login.csrfToken;
    this.identity = login.identity;
  }

  /** Whether the browser session's effective access holds `scope`. */
  holds(scope: Scope): boolean {
    return this.identity?.access.scopes.includes(scope) ?? false;
  }

  /**
   * Follows a model call until its terminal event or until `signal` aborts: its status events after `after` and, while
   * it runs, its live output deltas.
   */
  async followCall(
    call: string,
    signal: AbortSignal,
    onEvent: (event: ModelCallEvent) => void,
    after = '0',
  ): Promise<void> {
    const connection = new AbortController();
    const disconnect = () => connection.abort();
    signal.addEventListener('abort', disconnect, { once: true });
    try {
      const request = fetch(route('modelCallEvents', { callId: call }, { after }).path, {
        headers: { [ProtocolHeader]: CurrentProtocolVersion },
        credentials: 'same-origin',
        signal: connection.signal,
      }).catch(() => {
        throw new Failure('connection.stream', 'Could not open event stream');
      });
      const response = await withinIdleLimit(request);
      if (!response.ok) {
        throw responseFailure(await response.json(), response.status);
      }
      if (!response.body) {
        throw new Failure('protocol.invalid', 'Missing response body');
      }
      const reader = response.body.getReader();
      const decoder = new CallDecoder(call);
      while (!signal.aborted) {
        const chunk = reader.read().catch(() => {
          throw new Failure('connection.stream', 'Event stream disconnected');
        });
        const result = await withinIdleLimit(chunk);
        if (result.done) {
          throw new Failure('connection.stream', 'Call event stream ended before the call');
        }
        for (const event of decoder.push(result.value)) {
          onEvent(event);
          if (callEnded.has(event.kind)) {
            return;
          }
        }
      }
    } finally {
      signal.removeEventListener('abort', disconnect);
      connection.abort();
    }
  }

  /** Ends the browser session. */
  async logout(): Promise<void> {
    await this.request(route('browserLogout'));
    this.csrf = '';
    this.identity = null;
  }

  private async send(target: Route, body: unknown, extra: Record<string, string>, read?: ReadPolicy): Promise<unknown> {
    if (skillOperations.has(target.operation) && namesSkill(body) && !supports(this, 'explicitSkillInput')) {
      throw new Failure('skill.unsupported', 'Host does not support explicit skill inputs', true);
    }
    const headers: Record<string, string> = { [ProtocolHeader]: CurrentProtocolVersion, ...extra };
    if (body !== undefined) {
      headers['Content-Type'] = body instanceof Blob ? 'application/octet-stream' : 'application/json';
    }
    if (target.method !== 'GET' && this.csrf) {
      headers[ProtocolHeaders.csrfToken] = this.csrf;
    }
    let response: Response;
    try {
      response = await fetch(target.path, {
        method: target.method,
        headers,
        body: body instanceof Blob ? body : body === undefined ? undefined : JSON.stringify(body),
        credentials: 'same-origin',
        signal: AbortSignal.any([AbortSignal.timeout(REQUEST_TIMEOUT_MS), ...(read?.signal ? [read.signal] : [])]),
      });
    } catch {
      throw new Failure('connection.failed', 'Could not reach server');
    }
    // A command that answers with no content succeeded or failed by its status alone.
    if (response.status === 204) {
      return undefined;
    }
    let value: unknown;
    try {
      value = read ? await boundedJson(response, read.bytes) : await response.json();
    } catch {
      throw new Failure('protocol.invalid', 'Invalid JSON response');
    }
    if (!response.ok) {
      throw responseFailure(value, response.status);
    }
    return value;
  }

  async importMedia(session: string, file: File): Promise<ArtifactRef> {
    if (file.size === 0 || file.size > ProtocolLimits.mediaAttachmentBytes) {
      throw new Failure('attachment.limit', 'Media attachment exceeds its byte limit');
    }
    const response = await this.request(route('importSessionAttachment', { sessionId: session }), file);
    validate('ArtifactRef', response);
    const reference = response as ArtifactRef;
    if (!ownedBySession(reference, session) || BigInt(reference.size) !== BigInt(file.size)) {
      throw new Failure('artifact.identity', 'Media attachment receipt differs');
    }
    return reference;
  }

  async artifact(session: string, ref: ArtifactRef): Promise<Blob> {
    validate('ArtifactRef', ref);
    if (!ownedBySession(ref, session) || BigInt(ref.size) > BigInt(ProtocolLimits.artifactBytes)) {
      throw new Failure('artifact.identity', 'Artifact owner or size differs');
    }
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);
    try {
      const response = await fetch(route('getArtifact', { artifactId: ref.id }, { sessionId: session }).path, {
        headers: { [ProtocolHeader]: CurrentProtocolVersion },
        credentials: 'same-origin',
        signal: controller.signal,
      });
      if (!response.ok) {
        throw responseFailure(await response.json(), response.status);
      }
      if (
        response.headers.get(ProtocolHeaders.artifactSession) !== session ||
        response.headers.get(ProtocolHeaders.contentSha256) !== ref.sha256 ||
        !response.body
      ) {
        throw new Failure('artifact.identity', 'Artifact response differs');
      }
      const blob = new Blob(await artifactBytes(response.body, ref), { type: ref.mediaType });
      // HTTP LAN deployments may lack SubtleCrypto; the Host always verifies stored bytes.
      if (globalThis.crypto?.subtle) {
        const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', await blob.arrayBuffer()));
        const hash = Array.from(digest, (byte) => byte.toString(16).padStart(2, '0')).join('');
        if (hash !== ref.sha256) {
          throw new Failure('artifact.hash', 'Artifact checksum differs');
        }
      }
      return blob;
    } catch (error) {
      if (error instanceof Failure) {
        throw error;
      }
      throw new Failure('connection.failed', 'Artifact download interrupted');
    } finally {
      clearTimeout(timer);
    }
  }

  async login(key?: string): Promise<void> {
    await this.session(key);
    await this.discover();
  }

  /** Opens a browser session with an account and password; `remember` keeps it for 30 days instead of 12 hours. */
  async passwordLogin(account: string, password: string, remember: boolean): Promise<void> {
    this.signedIn(await this.send(route('passwordLogin'), { account, password, remember }, {}));
    await this.discover();
  }

  private async discover(): Promise<void> {
    const meta = await this.request(route('discover'));
    validate('ProtocolMeta', meta);
    const value = meta as ProtocolMeta;
    if (!value.supportedProtocols.includes(CurrentProtocolVersion)) {
      throw new Failure('protocol.unsupportedVersion', 'Unsupported server protocol');
    }
    this.hostId = value.serverInstanceId;
    this.displayName = value.displayName;
    this.features = value.features;
  }

  /**
   * Applies the events of a Session after `cursor` until `signal` aborts. A lost or silent stream is reopened from the
   * applied cursor after a delay that doubles with each consecutive failure; a gap or a stale cursor reloads the
   * snapshot; every other failure ends observation.
   */
  async observe(
    session: string,
    cursor: string,
    signal: AbortSignal,
    onEvent: (event: Event) => void,
    onReset?: (snapshot: Snapshot) => void,
  ): Promise<void> {
    // `failures` counts connection failures since a stream last delivered a frame; `resets` counts snapshot reloads since the last accepted event.
    const projection = new Projection(session, cursor);
    let failures = 0;
    let resets = 0;
    const observation: Observation = {
      session,
      projection,
      signal,
      onEvent: (event) => {
        onEvent(event);
        resets = 0;
      },
      // A stream proves itself by delivering a frame; opening it does not.
      onFrame: () => {
        failures = 0;
      },
    };
    while (!signal.aborted) {
      try {
        await this.follow(observation);
      } catch (error) {
        if (signal.aborted) {
          return;
        }
        if (!(error instanceof Failure)) {
          throw error;
        }
        if (resetCodes.has(error.code) && onReset) {
          resets++;
          if (resets > RESET_LIMIT) {
            throw new Failure('connection.stream', 'Repeated event resets');
          }
          const snapshot = validateSnapshot(
            await this.request(route('sessionSnapshot', { sessionId: session })),
            session,
          );
          if (signal.aborted) {
            return;
          }
          onReset(snapshot);
          projection.cursor = BigInt(snapshot.cursor);
          continue;
        }
        // Only a lost stream is retried; every other failure ends observation.
        if (!lostStreamCodes.has(error.code)) {
          throw error;
        }
      }
      if (signal.aborted) {
        return;
      }
      // A lost stream is retried without limit; only the delay grows.
      failures++;
      await pause(reconnectDelay(failures, this.reconnectInitialMs), signal);
    }
  }

  /**
   * Delivers the attention events after `after` until `signal` aborts. A lost or silent stream is reopened after the
   * last delivered event, after a delay that doubles with each consecutive failure; every other failure, among them a
   * cursor older than the retained events (`events.resetRequired`), ends the stream for the caller to read the list again.
   */
  async observeAttention(
    after: string,
    signal: AbortSignal,
    onEvent: (event: AttentionEvent) => void,
    connectionChanged?: (connected: boolean) => void,
  ): Promise<void> {
    return followAttention(
      after,
      signal,
      onEvent,
      (target, signal) =>
        fetch(target.path, {
          headers: { [ProtocolHeader]: CurrentProtocolVersion },
          credentials: 'same-origin',
          signal,
        }),
      this.reconnectInitialMs,
      connectionChanged,
    );
  }

  /** Opens the event stream at the applied cursor and applies what it delivers until the stream ends, fails or falls silent. */
  private async follow(observation: Observation): Promise<void> {
    const { session, projection, signal } = observation;
    // Ends this connection alone: when observation ends, and when the connection is abandoned as silent.
    const connection = new AbortController();
    const disconnect = () => connection.abort();
    signal.addEventListener('abort', disconnect, { once: true });
    try {
      const target = route('sessionEvents', { sessionId: session }, { after: String(projection.cursor) });
      const request = fetch(target.path, {
        headers: { [ProtocolHeader]: CurrentProtocolVersion },
        credentials: 'same-origin',
        signal: connection.signal,
      }).catch(() => {
        throw new Failure('connection.stream', 'Could not open event stream');
      });
      const response = await withinIdleLimit(request);
      if (!response.ok) {
        if (response.status >= 500) {
          throw new Failure('connection.stream', 'Event endpoint unavailable');
        }
        throw responseFailure(await response.json(), response.status);
      }
      if (!response.body) {
        throw new Failure('protocol.invalid', 'Missing response body');
      }
      await this.apply(response.body, observation);
    } finally {
      signal.removeEventListener('abort', disconnect);
      connection.abort();
    }
  }

  /** Decodes an open event stream and applies its events in order. An event the page fails to apply leaves the cursor before it. */
  private async apply(body: ReadableStream<Uint8Array>, observation: Observation): Promise<void> {
    const { projection, signal } = observation;
    const reader = body.getReader();
    const decoder = new SseDecoder();
    try {
      while (!signal.aborted) {
        const chunk = reader.read().catch(() => {
          throw new Failure('connection.stream', 'Event stream disconnected');
        });
        const result = await withinIdleLimit(chunk);
        if (result.done) {
          break;
        }
        observation.onFrame();
        for (const event of decoder.push(result.value)) {
          const previous = projection.cursor;
          if (projection.accept(event)) {
            try {
              observation.onEvent(event);
            } catch (error) {
              projection.cursor = previous;
              throw error;
            }
          }
        }
      }
    } finally {
      // The connection is over either way; a reader that cannot be cancelled has already released the body.
      await reader.cancel().catch(() => {});
    }
  }
}
