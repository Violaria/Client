import type { Data } from './editor.ts';

/** The capability a knowledge base serves. */
export const RETRIEVAL = 'Text.Retrieve';
/** The setting every knowledge base needs to answer within a conversation, in seconds and bytes. */
export const knowledgeLimits = { TimeoutSeconds: 30, MaxOutputBytes: 2 ** 23 };

const text = (maxLength: number) => ({ type: 'string', minLength: 1, maxLength });
const list = (maxItems: number) => ({ type: 'array', items: { type: 'string' }, minItems: 1, maxItems });
const reference = {
  type: 'object',
  properties: { Id: text(128), Revision: { type: 'integer', minimum: 1 } },
  required: ['Id', 'Revision'],
  additionalProperties: false,
};
const fraction = { type: 'number', minimum: 0, maximum: 1 };
// What a knowledge base of any driver takes.
const shared = {
  Description: text(1024),
  Limit: { type: 'integer', minimum: 1, maximum: 50 },
};
const parameters = (required: string[], properties: Data): Data => ({
  type: 'object',
  properties: { ...properties, ...shared },
  required,
  additionalProperties: false,
});

// Notes the Host indexes itself.
const notes = parameters([], { Folders: list(64), Embedding: reference, Rerank: reference });

/** The parameters of a knowledge base, by the driver of its instance. */
const schemas: Record<string, Data> = {
  RAGFlow: parameters(['Datasets'], {
    Datasets: list(64),
    SimilarityThreshold: fraction,
    VectorWeight: fraction,
    Candidates: { type: 'integer', minimum: 1, maximum: 1024 },
    RerankModel: text(256),
  }),
  Elasticsearch: parameters(['Index', 'TextFields'], {
    Index: text(255),
    TextFields: list(32),
    TitleField: text(256),
    LocationField: text(256),
    UrlField: text(256),
    Filter: { type: 'object' },
  }),
  MediaWiki: parameters([], {
    Namespaces: { type: 'array', items: { type: 'integer', minimum: 0, maximum: 65535 }, minItems: 1, maxItems: 64 },
  }),
  Confluence: parameters([], { Spaces: list(64) }),
  Markdown: notes,
  Notion: notes,
  // Projects of code the Host copies and indexes itself.
  GitLab: parameters([], {
    Projects: list(256),
    Groups: list(256),
    Wiki: { type: 'boolean' },
    Snippets: { type: 'boolean' },
    Folders: list(64),
    Embedding: reference,
    Rerank: reference,
  }),
};
export const knowledgeSchema = (driver: unknown): Data | undefined =>
  typeof driver === 'string' && Object.hasOwn(schemas, driver) ? schemas[driver] : undefined;

/** The parameters a new knowledge base starts with: the required ones, empty. */
export function newParameters(driver: string): Data {
  const schema = knowledgeSchema(driver);
  const properties = (schema?.properties ?? {}) as Record<string, Data>;
  return Object.fromEntries(
    ((schema?.required ?? []) as string[]).map((key) => [key, properties[key]!.type === 'array' ? [] : '']),
  );
}
