import { ConfigurationKinds, ProtocolHeaders, ProtocolLimits } from '@armillary/protocol';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';
import type { Route } from '../../routes.ts';
import { configTypes } from '../../configSchemas.ts';
/** A configuration kind the Protocol registers. */
export type Kind = (typeof ConfigurationKinds)[number][0];
export type Path = Array<string | number>;
export type Data = Record<string, unknown>;
export type Position = { x: number; y: number };
export type Layout = Record<string, Position>;
export function validLayout(value: unknown): value is Layout {
  return (
    object(value) &&
    Object.values(value).every(
      (p) =>
        object(p) && [p.x, p.y].every((n) => typeof n === 'number' && Number.isSafeInteger(n) && n >= 0 && n <= 8192),
    )
  );
}

export interface Buffer {
  path: Path;
  text: string;
  type: 'number' | 'integer' | 'json';
}
export interface Pending {
  body: Data;
  expected: string;
}
export interface Draft {
  kind: Kind;
  text: string;
  expected: string;
  mode: 'form' | 'json' | 'canvas';
  /** The text the draft was opened with; edits are measured against it. */
  base?: string;
  layout?: Layout;
  baseId?: string;
  buffers: Record<string, Buffer>;
  pending?: Pending;
}
export const revisionIdentity = (item: Data) => `${item.id}@${item.revision}`;
export function draftKey(kind: Kind, identity: string) {
  return JSON.stringify([kind, identity]);
}
export interface Book {
  version: 1;
  kind: Kind;
  active: Partial<Record<Kind, string>>;
  drafts: Record<string, Draft>;
}
export interface Storage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}
const limit = ProtocolLimits.requestBytes;
export const object = (value: unknown): value is Data => !!value && typeof value === 'object' && !Array.isArray(value);
/** Parses configuration JSON; `field` names the form field the text came from. */
export function parse(text: string, field?: Path): unknown {
  const where = field?.length ? `${field.join('.')}: ` : '';
  if (new TextEncoder().encode(text).length > limit)
    throw new Failure('config.input', `${where}Configuration exceeds the request size limit`);
  try {
    return JSON.parse(text, (key, value: unknown) => {
      if (
        typeof value === 'number' &&
        (!Number.isFinite(value) || (Number.isInteger(value) && !Number.isSafeInteger(value)))
      )
        throw new UnsafeNumber(`${key || 'value'} exceeds the exact integer range (±${Number.MAX_SAFE_INTEGER})`);
      return value;
    });
  } catch (error) {
    const detail = error instanceof Error ? error.message : 'Invalid JSON';
    throw new Failure('config.input', `${where}${error instanceof UnsafeNumber ? detail : `Invalid JSON: ${detail}`}`);
  }
}
class UnsafeNumber extends Error {}
export function at(value: unknown, path: Path): unknown {
  for (const key of path) {
    if (!value || typeof value !== 'object' || !Object.hasOwn(value, key)) return undefined;
    value = (value as Data)[key];
  }
  return value;
}
export function put(value: unknown, path: Path, next: unknown): unknown {
  if (path.length === 0) return next;
  const [key, ...rest] = path;
  if (key === undefined) throw new Failure('config.input', 'Missing path');
  if (Array.isArray(value)) {
    if (typeof key !== 'number' || key < 0 || key >= value.length)
      throw new Failure('config.input', 'Invalid array index');
    return value.map((v, i) => (i === key ? put(v, rest, next) : v));
  }
  if (!object(value)) throw new Failure('config.input', 'Invalid object path');
  return { ...value, [key]: put(at(value, [key]), rest, next) };
}
export const prefix = (parent: Path, path: Path) =>
  parent.length <= path.length && parent.every((p, i) => p === path[i]);
export function materialize(draft: Draft): Data {
  let body = parse(draft.text);
  for (const buffer of Object.values(draft.buffers)) {
    let value: unknown;
    if (buffer.type === 'json') value = parse(buffer.text, buffer.path);
    else {
      if (!/^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?$/.test(buffer.text))
        throw new Failure('config.input', `Invalid number: ${buffer.path.join('.')}`);
      value = Number(buffer.text);
      if (
        !Number.isFinite(value) ||
        (Number.isInteger(value) && !Number.isSafeInteger(value)) ||
        (buffer.type === 'integer' && !Number.isSafeInteger(value))
      )
        throw new Failure('config.input', `Invalid numeric range: ${buffer.path.join('.')}`);
    }
    body = put(body, buffer.path, value);
  }
  if (!object(body)) throw new Failure('config.input', 'Configuration must be an object');
  return body;
}
/** The body a draft saves: the revision after the one it extends, whatever revision its text carries. */
export function savedBody(draft: Draft): Data {
  return { ...materialize(draft), revision: Number(draft.expected) + 1 };
}
export function equal(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((v, i) => equal(v, b[i]));
  if (object(a) && object(b))
    return (
      Object.keys(a).length === Object.keys(b).length &&
      Object.keys(a).every((k) => Object.hasOwn(b, k) && equal(a[k], b[k]))
    );
  return false;
}
export class Drafts {
  book: Book;
  readonly key: string;
  private listeners = new Set<() => void>();
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  notify() {
    for (const listener of this.listeners) listener();
  }
  private storage: Storage;
  constructor(storage: Storage, host: string, legacyHost?: string, initialKind: Kind = 'recipes') {
    this.storage = storage;
    this.key = `armillary.configuration.v1.${encodeURIComponent(host)}`;
    try {
      const raw =
        storage.getItem(this.key) ??
        (legacyHost ? storage.getItem(`armillary.configuration.v1.${encodeURIComponent(legacyHost)}`) : null);
      const book = raw === null ? { version: 1, kind: initialKind, active: {}, drafts: {} } : parse(raw);
      if (
        !object(book) ||
        book.version !== 1 ||
        typeof book.kind !== 'string' ||
        !Object.hasOwn(configTypes, book.kind) ||
        !object(book.active) ||
        !object(book.drafts) ||
        Object.keys(book.drafts).length > 64
      )
        throw Error('Invalid book');
      for (const [key, value] of Object.entries(book.drafts)) {
        if (
          !object(value) ||
          typeof value.kind !== 'string' ||
          !Object.hasOwn(configTypes, value.kind) ||
          typeof value.text !== 'string' ||
          typeof value.expected !== 'string' ||
          !/^\d+$/.test(value.expected) ||
          !(['form', 'json'].includes(String(value.mode)) || (value.mode === 'canvas' && value.kind === 'workflows')) ||
          (value.baseId !== undefined && (value.kind !== 'workflows' || typeof value.baseId !== 'string')) ||
          (value.layout !== undefined && (value.kind !== 'workflows' || !validLayout(value.layout))) ||
          !object(value.buffers) ||
          key.length > 512
        )
          throw Error('Invalid draft');
        // Earlier workflow drafts identified the selected base in their storage key.
        if (value.kind === 'workflows' && value.expected !== '0' && value.baseId === undefined) {
          const identity = JSON.parse(key);
          const selected =
            Array.isArray(identity) && identity[0] === 'workflows' && typeof identity[1] === 'string'
              ? /^(.+)@[1-9]\d*$/.exec(identity[1])
              : undefined;
          if (selected) value.baseId = selected[1];
        }
        for (const [bufferKey, b] of Object.entries(value.buffers)) {
          if (
            !object(b) ||
            !Array.isArray(b.path) ||
            b.path.some(
              (v) => typeof v !== 'string' && !(typeof v === 'number' && Number.isSafeInteger(v) && v >= 0),
            ) ||
            typeof b.text !== 'string' ||
            !['number', 'integer', 'json'].includes(String(b.type)) ||
            bufferKey !== JSON.stringify(b.path)
          )
            throw Error('Invalid buffer');
        }
        if (
          value.pending !== undefined &&
          (!object(value.pending) ||
            !object(value.pending.body) ||
            typeof value.pending.expected !== 'string' ||
            !/^\d+$/.test(value.pending.expected))
        )
          throw Error('Invalid pending publication');
        if (object(value.pending)) {
          const pending = value.pending;
          validate(configTypes[value.kind as Kind], pending.body);
          const expected = Number(pending.expected);
          if (!Number.isSafeInteger(expected) || expected < 0 || (pending.body as Data).revision !== expected + 1)
            throw Error('Invalid pending revision');
        }
      }
      for (const [kind, key] of Object.entries(book.active))
        if (
          !Object.hasOwn(configTypes, kind) ||
          typeof key !== 'string' ||
          !Object.hasOwn(book.drafts, key) ||
          (book.drafts[key] as Draft).kind !== kind
        )
          throw Error('Invalid active draft');
      this.book = book as unknown as Book;
    } catch {
      throw new Failure('config.storage', 'Configuration drafts are unavailable or corrupt');
    }
  }
  private save(book: Book) {
    try {
      const encoded = JSON.stringify(book);
      if (new TextEncoder().encode(encoded).length > limit || Object.keys(book.drafts).length > 64)
        throw Error('Draft limit');
      this.storage.setItem(this.key, encoded);
    } catch {
      throw new Failure('config.storage', 'Could not persist configuration drafts');
    }
    this.book = book;
    this.notify();
  }
  switchKind(kind: Kind) {
    this.save({ ...this.book, kind });
  }
  select(kind: Kind, body: Data, expected: string, identity: string, fresh = false) {
    const key = draftKey(kind, identity);
    const kept = this.book.drafts[key];
    if (fresh && kept?.pending) throw new Failure('config.uncertain', 'Resolve the pending publication first');
    const draft =
      (fresh ? undefined : kept) ??
      ({
        kind,
        text: JSON.stringify(body, null, 2),
        base: JSON.stringify(body, null, 2),
        expected,
        mode: kind === 'workflows' ? 'canvas' : 'form',
        buffers: {},
        ...(kind === 'workflows' && expected !== '0' ? { baseId: String(body.id) } : {}),
      } as Draft);
    const active = { ...this.book.active, [kind]: key };
    // A draft without edits that no kind shows is the saved version again; it is let go.
    const shown = new Set(Object.values(active));
    const drafts = Object.fromEntries(
      Object.entries(this.book.drafts).filter(
        ([k, d]) =>
          shown.has(k) || d.pending || Object.keys(d.buffers).length || d.base === undefined || d.text !== d.base,
      ),
    );
    this.save({ ...this.book, kind, active, drafts: { ...drafts, [key]: draft } });
    return key;
  }
  /** Opens a new configuration of `kind`; it replaces a new draft of that kind that was never published. */
  create(kind: Kind, body: Data) {
    return this.select(kind, body, '0', 'new', true);
  }
  get(key: string): Draft {
    const draft = this.book.drafts[key];
    if (!draft) throw new Failure('config.input', 'Select a configuration draft');
    return draft;
  }
  change(key: string, change: Partial<Draft>) {
    this.save({ ...this.book, drafts: { ...this.book.drafts, [key]: { ...this.get(key), ...change } } });
  }
  set(key: string, path: Path, value: unknown) {
    const d = this.get(key);
    this.change(key, {
      text: JSON.stringify(put(parse(d.text), path, value), null, 2),
      buffers: Object.fromEntries(Object.entries(d.buffers).filter(([, b]) => !prefix(path, b.path))),
    });
  }
  buffer(key: string, path: Path, text: string, type: Buffer['type']) {
    const d = this.get(key);
    this.change(key, { buffers: { ...d.buffers, [JSON.stringify(path)]: { path, text, type } } });
  }
  remove(key: string, path: Path) {
    const d = this.get(key),
      data = parse(d.text),
      parent = path.slice(0, -1),
      part = path.at(-1),
      container = at(data, parent);
    if (part === undefined) throw new Failure('config.input', 'Cannot remove the document');
    let next: unknown;
    if (Array.isArray(container)) next = container.filter((_, i) => i !== part);
    else if (object(container)) {
      next = Object.fromEntries(Object.entries(container).filter(([k]) => k !== part));
    } else throw new Failure('config.input', 'Invalid removal');
    const buffers = Object.values(d.buffers)
      .filter((b) => !prefix(path, b.path))
      .map((b) => {
        if (
          Array.isArray(container) &&
          typeof part === 'number' &&
          prefix(parent, b.path) &&
          typeof b.path[parent.length] === 'number' &&
          Number(b.path[parent.length]) > part
        ) {
          const p = [...b.path];
          p[parent.length] = Number(p[parent.length]) - 1;
          return { ...b, path: p };
        }
        return b;
      });
    this.change(key, {
      text: JSON.stringify(put(data, parent, next), null, 2),
      buffers: Object.fromEntries(buffers.map((b) => [JSON.stringify(b.path), b])),
    });
  }
  append(key: string, path: Path, value: unknown) {
    const d = this.get(key),
      data = parse(d.text),
      list = at(data, path);
    if (!Array.isArray(list)) throw new Failure('config.input', 'Expected array');
    this.change(key, { text: JSON.stringify(put(data, path, [...list, value]), null, 2) });
  }
  mode(key: string, mode: Draft['mode']) {
    const d = this.get(key);
    const body = materialize(d);
    this.change(key, { mode, text: JSON.stringify(body, null, 2), buffers: {} });
  }
  /**
   * Moves a draft onto a newer published revision of its ID, keeping every edit and unfinished input. It becomes the
   * draft of that revision and replaces a draft already kept there.
   */
  rebase(key: string, latest: Data): string {
    const d = this.get(key);
    if (d.pending) throw new Failure('config.uncertain', 'Resolve the pending publication first');
    const data = parse(d.text);
    if (!object(data) || data.id !== latest.id) throw new Failure('config.input', 'The draft names another ID');
    if (d.kind === 'prompts' && d.base && object(data.variants) && object(latest.variants)) {
      const base = parse(d.base);
      const original = object(base) && object(base.variants) ? base.variants : {};
      if (object(base) && equal(base.variables, data.variables)) data.variables = latest.variables;
      const merged = { ...latest.variants };
      for (const tag of new Set([...Object.keys(original), ...Object.keys(data.variants)])) {
        if (data.variants[tag] === original[tag]) continue;
        const normalized = Object.keys(merged).find((k) => k.toLowerCase() === tag.toLowerCase()) ?? tag;
        if (Object.hasOwn(data.variants, tag)) merged[normalized] = data.variants[tag];
        else delete merged[normalized];
      }
      data.variants = merged;
    }
    const target = draftKey(d.kind, revisionIdentity(latest));
    const drafts = { ...this.book.drafts };
    delete drafts[key];
    drafts[target] = {
      ...d,
      base: JSON.stringify({ ...latest, revision: Number(latest.revision) + 1 }, null, 2),
      text: JSON.stringify({ ...data, revision: Number(latest.revision) + 1 }, null, 2),
      expected: String(latest.revision),
    };
    this.save({ ...this.book, active: { ...this.book.active, [d.kind]: target }, drafts });
    return target;
  }
  discard(key: string) {
    const d = this.get(key);
    if (d.pending) throw new Failure('config.uncertain', 'Resolve the pending publication first');
    const drafts = { ...this.book.drafts };
    delete drafts[key];
    const active = { ...this.book.active };
    delete active[d.kind];
    this.save({ ...this.book, drafts, active });
  }
}
export type Request = (target: Route, body?: unknown, headers?: Record<string, string>) => Promise<unknown>;
/** A publication receipt may carry the Host's normalized language-tag casing. */
function samePublication(kind: Kind, actual: unknown, submitted: Data): boolean {
  if (equal(actual, submitted)) return true;
  function fold(body: unknown) {
    if (!object(body)) return body;
    const copy = structuredClone(body);
    const tag = (ref: unknown) => {
      if (object(ref) && typeof ref.language === 'string') ref.language = ref.language.toLowerCase();
    };
    const recipe = (value: unknown) => {
      if (object(value) && object(value.prompts))
        for (const slot of Object.values(value.prompts)) if (object(slot)) tag(slot.reference);
    };
    if (kind === 'prompts' && object(copy.variants)) {
      const lower = Object.fromEntries(Object.entries(copy.variants).map(([tag, text]) => [tag.toLowerCase(), text]));
      if (Object.keys(lower).length === Object.keys(copy.variants).length) copy.variants = lower;
    } else if (kind === 'recipes') recipe(copy);
    else if (kind === 'recipeFamilies') {
      recipe(copy.root);
      if (object(copy.branches)) Object.values(copy.branches).forEach(recipe);
    } else if (kind === 'agents') {
      tag(at(copy, ['prompt', 'reference']));
      tag(at(copy, ['sourceMemoryPrompt', 'reference']));
    } else if (kind === 'bindings') tag(at(copy, ['recipe', 'candidateSelection', 'prompt']));
    return copy;
  }
  return equal(fold(actual), fold(submitted));
}
export class Publisher {
  busy = false;
  private drafts: Drafts;
  private request: Request;
  constructor(drafts: Drafts, request: Request) {
    this.drafts = drafts;
    this.request = request;
  }
  async publish(key: string, retry = false): Promise<'published'> {
    if (this.busy) throw new Failure('config.busy', 'A publication is in progress');
    this.busy = true;
    this.drafts.notify();
    try {
      const d = this.drafts.get(key);
      let pending = d.pending;
      if (pending) {
        const status = await this.read(d.kind, pending);
        if (status === 'same') {
          this.finish(key, pending);
          return 'published';
        }
        if (status === 'different') {
          this.drafts.change(key, { pending: undefined });
          throw new Failure('config.revisionConflict', 'That revision has different content');
        }
        if (!retry)
          throw new Failure('config.uncertain', 'Publication is unconfirmed; retry the exact request explicitly');
      } else {
        const body = savedBody(d);
        validate(configTypes[d.kind], body);
        const expected = Number(d.expected);
        if (
          !Number.isSafeInteger(expected) ||
          expected < 0 ||
          body.revision !== expected + 1 ||
          (d.baseId !== undefined && body.id !== d.baseId) ||
          typeof body.id !== 'string' ||
          !body.id.length ||
          body.id.length > 128
        )
          throw new Failure('config.input', 'ID and next revision must match the selected base');
        pending = { body, expected: d.expected };
        this.drafts.change(key, { pending });
      }
      try {
        const result = await this.request(route('publishConfig', { kind: d.kind }), pending.body, {
          [ProtocolHeaders.ifMatch]: pending.expected,
        });
        validate(configTypes[d.kind], result);
        if (!samePublication(d.kind, result, pending.body))
          throw new Failure('protocol.identity', 'Published configuration differs');
        this.finish(key, pending);
        return 'published';
      } catch (error) {
        const status = await this.read(d.kind, pending);
        if (status === 'same') {
          this.finish(key, pending);
          return 'published';
        }
        if (status === 'different' || (error instanceof Failure && error.rejected && !d.pending)) {
          this.drafts.change(key, { pending: undefined });
          if (status === 'different')
            throw new Failure('config.revisionConflict', 'That revision has different content');
          throw error;
        }
        throw new Failure('config.uncertain', 'Publication may have succeeded; the exact request is retained');
      }
    } finally {
      this.busy = false;
      this.drafts.notify();
    }
  }
  private async read(kind: Kind, pending: Pending): Promise<'same' | 'different' | 'unknown'> {
    try {
      const result = await this.request(
        route('getConfig', { kind, configId: String(pending.body.id), revision: String(pending.body.revision) }),
      );
      validate(configTypes[kind], result);
      return samePublication(kind, result, pending.body) ? 'same' : 'different';
    } catch {
      return 'unknown';
    }
  }
  private finish(key: string, pending: Pending) {
    const d = this.drafts.get(key);
    let unchanged = false;
    try {
      unchanged = equal(savedBody(d), pending.body) && d.expected === pending.expected;
    } catch {
      /* Keep later edits. */
    }
    // A saved draft is the saved version's next revision, so it becomes the base that later edits compare with.
    const saved = JSON.stringify({ ...pending.body, revision: Number(pending.body.revision) + 1 }, null, 2);
    this.drafts.change(
      key,
      unchanged
        ? {
            pending: undefined,
            expected: String(pending.body.revision),
            ...(d.kind === 'workflows' ? { baseId: String(pending.body.id) } : {}),
            text: saved,
            base: saved,
            buffers: {},
          }
        : { pending: undefined },
    );
  }
}

/** Owned by one App, so tab navigation shares drafts and the in-flight publication lock. */
export class Editors {
  private hosts = new Map<string, { store: Drafts; publisher: Publisher }>();
  get(storage: Storage, host: string, request: Request, legacyHost?: string, initialKind: Kind = 'recipes') {
    let editor = this.hosts.get(host);
    if (!editor) {
      const store = new Drafts(storage, host, legacyHost, initialKind);
      editor = { store, publisher: new Publisher(store, request) };
      this.hosts.set(host, editor);
    }
    return editor;
  }
}

/**
 * The JSON of a draft as the operator edits it: the revision a draft saves follows from the version it was opened
 * from, so the text shows everything but that field.
 */
export function withoutRevision(text: string): string {
  try {
    const value = parse(text);
    if (!object(value) || !('revision' in value)) return text;
    const { revision: _, ...rest } = value;
    return JSON.stringify(rest, null, 2);
  } catch {
    return text;
  }
}
/** Edited JSON with the revision of the text the draft was opened with put back after the ID; text that does not parse stays as typed. */
export function withRevision(text: string, opened: string): string {
  let revision: unknown;
  try {
    const before = parse(opened);
    revision = object(before) ? before.revision : undefined;
  } catch {
    return text;
  }
  try {
    const value = parse(text);
    if (!object(value) || revision === undefined) return text;
    const { id, revision: _, ...rest } = value;
    return JSON.stringify(id === undefined ? { revision, ...rest } : { id, revision, ...rest }, null, 2);
  } catch {
    return text;
  }
}
