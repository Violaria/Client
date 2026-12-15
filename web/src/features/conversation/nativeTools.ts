import type { DriverManifest, DriverNativeTool } from '@armillary/protocol';
import type { MessageArgs } from '../../messages.ts';

/** The label of each kind of provider tool the drivers declare. */
export const KIND_LABELS: Record<DriverNativeTool['Kind'], keyof MessageArgs> = {
  WebSearch: 'nativeToolWebSearch',
  WebFetch: 'nativeToolWebFetch',
  FileSearch: 'nativeToolFileSearch',
  XSearch: 'fxXSearch',
  CodeExecution: 'nativeToolCodeExecution',
  ImageGeneration: 'nativeToolImageGeneration',
};
/**
 * Names a provider's activity record uses for a call, by the grant name of the tool that made it, where the two
 * differ.
 */
const ACTIVITY: Record<string, string> = { google_search: 'googleSearch' };
/** The kind of each provider tool the drivers declare, by grant name. */
let KINDS: Record<string, DriverNativeTool['Kind']> = {};
/** Takes the provider tools of the drivers the Host serves, so labels follow their manifests. */
export function learnProviderTools(drivers: readonly DriverManifest[]) {
  KINDS = {};
  for (const driver of drivers) for (const tool of driver.NativeTools ?? []) KINDS[tool.Name] = tool.Kind;
}
export const nativeToolKey = (tool: string): keyof MessageArgs | undefined => {
  const kind = KINDS[ACTIVITY[tool] ?? tool];
  return kind && KIND_LABELS[kind];
};

export function declaredToolName(tool: unknown): string | undefined {
  if (!tool || typeof tool !== 'object' || Array.isArray(tool)) return undefined;
  const fields = tool as Record<string, unknown>;
  if (typeof fields.name === 'string') return fields.name;
  if (typeof fields.type === 'string') return fields.type;
  return Object.keys(fields)[0];
}

/** The drivers that declare provider tools, with their tools. */
export function providerTools(drivers: readonly DriverManifest[]): Record<string, readonly DriverNativeTool[]> {
  return Object.fromEntries(
    drivers.filter((driver) => driver.NativeTools?.length).map((driver) => [driver.Id, driver.NativeTools!]),
  );
}
