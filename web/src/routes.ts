import { HttpRoutes } from '@armillary/protocol';
import type { GatewayOperations, MemoryOperations } from '@armillary/protocol';

type Entry = (typeof HttpRoutes)[number];
/** The name of an operation the Protocol registers. */
export type Operation = Entry[2];
type PathOf<Name extends Operation> = Extract<Entry, readonly [string, string, Name, ...unknown[]]>[0];
type Placeholders<Path extends string> = Path extends `${string}{${infer Name}}${infer Rest}`
  ? Name | Placeholders<Rest>
  : never;
/** One value for every `{placeholder}` in the registered path of an operation. */
export type RouteParameters<Name extends Operation> = Record<Placeholders<PathOf<Name>>, string>;
export type Query = Record<string, string>;
type RouteArguments<Name extends Operation> =
  Placeholders<PathOf<Name>> extends never
    ? [parameters?: Record<never, string>, query?: Query]
    : [parameters: RouteParameters<Name>, query?: Query];

/** A registered operation resolved to one request target. `request` and `response` name its Protocol wire types. */
export interface Route {
  operation: Operation;
  method: string;
  path: string;
  request: string | null;
  response: string | null;
}

// Operation names are unique in the registry.
const entries = new Map<string, Entry>(HttpRoutes.map((entry) => [entry[2], entry]));

function registered(operation: Operation): Entry {
  const entry = entries.get(operation);
  if (!entry) {
    throw Error(`Operation ${operation} has no registered route`);
  }
  return entry;
}

/** Resolves an operation to its registered method and path. Path parameters are percent-encoded into their placeholders; `query` becomes the query string. */
export function route<Name extends Operation>(operation: Name, ...[parameters, query]: RouteArguments<Name>): Route {
  return resolve(registered(operation), parameters ?? {}, query);
}

function resolve(
  [template, method, operation, request, response]: Entry,
  values: Record<string, string>,
  query?: Query,
): Route {
  const path = template.replace(/\{([^}]+)\}/g, (_placeholder, name: string) => {
    const value = values[name];
    if (value === undefined) {
      throw Error(`Operation ${operation} requires the path parameter ${name}`);
    }
    return encodeURIComponent(value);
  });
  const search = new URLSearchParams(query).toString();
  return { operation, method: method.toUpperCase(), path: search ? `${path}?${search}` : path, request, response };
}

/** The Protocol wire types an operation exchanges. */
export function contract(operation: Operation): Pick<Route, 'request' | 'response'> {
  const [, , , request, response] = registered(operation);
  return { request, response };
}

/** One row of a Protocol operation table: sub-path, request type, response type, operation name. */
export type TableOperation = (typeof MemoryOperations)[number] | (typeof GatewayOperations)[number];

/** The route that serves a row of an operation table: the route registered under the row's operation name. */
export function tableRoute(row: TableOperation): Route {
  return resolve(registered(row[3]), {});
}
