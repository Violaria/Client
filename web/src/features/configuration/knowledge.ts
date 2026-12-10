import type { Data } from './editor.ts';

/** The capability a knowledge base serves. */
export const RETRIEVAL = 'text.retrieve';
/** The setting every knowledge base needs to answer within a conversation, in seconds and bytes. */
export const knowledgeLimits = { timeoutSeconds: 30, maxOutputBytes: 2 ** 23 };

const text = (maxLength: number) => ({ type: 'string', minLength: 1, maxLength });
const list = (maxItems: number) => ({ type: 'array', items: { type: 'string' }, minItems: 1, maxItems });
const reference = {
  type: 'object',
  properties: { id: text(128), revision: { type: 'integer', minimum: 1 } },
  required: ['id', 'revision'],
  additionalProperties: false,
};
const fraction = { type: 'number', minimum: 0, maximum: 1 };
// What a knowledge base of any driver takes.
const shared = {
  description: text(1024),
  limit: { type: 'integer', minimum: 1, maximum: 50 },
};
const parameters = (required: string[], properties: Data): Data => ({
  type: 'object',
  properties: { ...properties, ...shared },
  required,
  additionalProperties: false,
});

// Notes the Host indexes itself.
const notes = parameters([], { folders: list(64), embedding: reference, rerank: reference });

/** The parameters of a knowledge base, by the driver of its instance. */
const schemas: Record<string, Data> = {
  RAGFlow: parameters(['datasets'], {
    datasets: list(64),
    similarityThreshold: fraction,
    vectorWeight: fraction,
    candidates: { type: 'integer', minimum: 1, maximum: 1024 },
    rerankModel: text(256),
  }),
  Elasticsearch: parameters(['index', 'textFields'], {
    index: text(255),
    textFields: list(32),
    titleField: text(256),
    locationField: text(256),
    urlField: text(256),
    filter: { type: 'object' },
  }),
  MediaWiki: parameters([], {
    namespaces: { type: 'array', items: { type: 'integer', minimum: 0, maximum: 65535 }, minItems: 1, maxItems: 64 },
  }),
  Confluence: parameters([], { spaces: list(64) }),
  Markdown: notes,
  Notion: notes,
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
