import type { MessageArgs } from '../../messages.ts';

/** The label of each provider tool, by the name its grant and its activity record use. */
const LABELS: Record<string, keyof MessageArgs> = {
  web_search: 'nativeToolWebSearch',
  googleSearch: 'nativeToolWebSearch',
  deepseek_web_search: 'nativeToolWebSearch',
  web_fetch: 'nativeToolWebFetch',
  urlContext: 'nativeToolWebFetch',
  deepseek_read_url: 'nativeToolWebFetch',
  file_search: 'nativeToolFileSearch',
  code_execution: 'nativeToolCodeExecution',
  codeExecution: 'nativeToolCodeExecution',
  code_interpreter: 'nativeToolCodeExecution',
};
export const nativeToolKey = (tool: string): keyof MessageArgs | undefined => LABELS[tool];

export function declaredToolName(tool: unknown): string | undefined {
  if (!tool || typeof tool !== 'object' || Array.isArray(tool)) return undefined;
  const fields = tool as Record<string, unknown>;
  if (typeof fields.name === 'string') return fields.name;
  if (typeof fields.type === 'string') return fields.type;
  return Object.keys(fields)[0];
}

/** The provider tools each driver may declare, as the Runtime's whitelists name them for grants. */
export const PROVIDER_TOOLS: Record<string, readonly string[]> = {
  Gemini: ['googleSearch', 'urlContext', 'codeExecution'],
  OpenAI: ['web_search', 'web_search_preview', 'file_search', 'code_interpreter', 'image_generation'],
  DeepSeek: ['deepseek_web_search', 'deepseek_read_url'],
};
