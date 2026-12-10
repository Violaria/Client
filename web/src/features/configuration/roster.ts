import type { DriverManifest, GatewayDiscoveredModel } from '@armillary/protocol';
import type { Data, Kind } from './editor.ts';
import type { Translate } from '../../l10n.ts';
import type { Catalog } from './schema.ts';

/** A binding that already uses one of an instance's models. */
export interface Bound {
  kind: Kind;
  id: string;
  revision: number;
  model: string;
  tags: string[];
  /** The driver the binding names when it is not the instance driver. */
  driver?: string;
  /** The binding as published. */
  body: Data;
}

/** What an instance's driver can serve and what is bound on the instance, for connecting listed models. */
export interface Roster {
  driver?: DriverManifest;
  modelDetails?: Record<string, GatewayDiscoveredModel> | undefined;
  /** The drivers of the instance driver's server family, the instance driver among them. */
  family: DriverManifest[];
  bound: Bound[];
  /** Every binding name in use, of either kind. */
  names: Set<string>;
  /** The latest revision of each published capability definition. */
  definitions: Data[];
  publish: (kind: Kind, body: Data) => Promise<void>;
  /** Publishes a changed binding as the revision after `expected`. */
  update: (kind: Kind, body: Data, expected: number) => Promise<void>;
  catalog: Catalog;
  /** Deletes a binding, present when the Host deletes configurations. */
  disconnect?: (bound: Bound) => Promise<void>;
}

type Key = Parameters<Translate>[0];
const tagNames: Record<string, Key> = {
  chat: 'modelTagChat',
  tools: 'modelTagTools',
  reasoning: 'modelTagReasoning',
  'text.embedding': 'modelTagEmbedding',
  'text.rerank': 'modelTagRerank',
  'text.retrieve': 'modelTagRetrieve',
  'vision.ocr': 'modelTagOcr',
  'vision.describe': 'modelTagDescribe',
  'audio.transcribe': 'modelTagTranscribe',
  'audio.synthesize': 'modelTagSynthesize',
  'audio.convertVoice': 'modelTagConvertVoice',
  'image.render': 'modelTagRender',
  'image.generate': 'modelTagGenerate',
  'video.generate': 'modelTagVideo',
  imageInput: 'modelTagImageInput',
  documentInput: 'modelTagDocumentInput',
  audioInput: 'modelTagAudioInput',
};

/** The readable name of a tag; a tag the console does not know keeps its ID. */
export function tagName(t: Translate, tag: string): string {
  const key = tagNames[tag];
  return key ? t(key) : tag;
}

/** A model driver binds models for conversations; any other driver serves one capability per binding. */
export const servesModels = (driver: DriverManifest) => !!driver.modelRecipes;

// Names that mark a model for embedding, ranking, speech, images or moderation rather than conversation.
const special =
  /embed|rerank|whisper|asr|tts|speech|realtime|audio|transcri|dall-?e|image|omni|veo|sora|video|moderation|ocr|vision-only/i;
// The capability a special model name points to.
const named: [RegExp, string][] = [
  [/ocr/i, 'vision.ocr'],
  [/rerank/i, 'text.rerank'],
  [/embed/i, 'text.embedding'],
  [/asr|whisper|transcri/i, 'audio.transcribe'],
  [/tts|speech|realtime/i, 'audio.synthesize'],
  [/image|dall-?e/i, 'image.generate'],
  [/omni|veo|sora|video/i, 'video.generate'],
];

/** A tag served by a capability binding: no model driver of the family declares it. */
const capabilityTag = (roster: Roster, tag: string) =>
  !roster.family.some((driver) => servesModels(driver) && driver.capabilities.includes(tag));

/** The tags a model on this instance can take: its driver's, then each capability another driver of its family serves. */
export function rosterTags(roster: Roster): string[] {
  const own = roster.driver?.capabilities ?? [];
  const others = roster.family
    .filter((driver) => driver !== roster.driver && !servesModels(driver))
    .flatMap((driver) => driver.capabilities);
  return [...new Set([...own, ...others])];
}

/**
 * The tags a model starts with: every capability of a capability driver, the conversation tags for a chat model, or
 * the capability its name points to when a driver of the family serves it. A chat model leaves out the media its
 * instance's last probe reports it does not accept (`reported`, the probe's entry for the model).
 */
export function suggestedTags(roster: Roster, model: string, reported?: unknown): string[] {
  const driver = roster.driver!;
  if (roster.modelDetails) {
    const supported = rosterTags(roster);
    return (roster.modelDetails[model]?.capabilities ?? []).filter((tag) => supported.includes(tag));
  }
  if (!servesModels(driver)) return [...driver.capabilities];
  const media =
    reported && typeof reported === 'object' && 'media' in reported ? (reported.media as Record<string, unknown>) : {};
  if (!special.test(model)) return driver.capabilities.filter((tag) => media[tag] !== false);
  const tag = named.find(([pattern]) => pattern.test(model))?.[1];
  return tag && rosterTags(roster).includes(tag) ? [tag] : [];
}

/** The tags after toggling `tag`: a capability binding serves one capability, a model binding any model tags. */
export function toggledTags(roster: Roster, tags: string[], tag: string): string[] {
  if (tags.includes(tag)) return tags.filter((item) => item !== tag);
  if (capabilityTag(roster, tag)) return [tag];
  return [...tags.filter((item) => !capabilityTag(roster, item)), tag];
}

/** The drivers of the family that serve every tag, of the binding kind the tags make. */
export function driversFor(roster: Roster, tags: string[]): DriverManifest[] {
  if (!tags.length) return [];
  const models = !capabilityTag(roster, tags[0]!);
  return roster.family.filter(
    (driver) => servesModels(driver) === models && tags.every((tag) => driver.capabilities.includes(tag)),
  );
}

/** The driver a connection proposes for its tags: the instance driver when it serves them, else the first of the family. */
export function proposedDriver(roster: Roster, tags: string[]): DriverManifest | undefined {
  const candidates = driversFor(roster, tags);
  return candidates.find((driver) => driver === roster.driver) ?? candidates[0];
}

// Words a suggested name writes in their own spelling.
const spelled = Object.fromEntries(
  ['GPT', 'DeepSeek', 'Qwen', 'GLM', 'MiniCPM', 'OCR', 'ASR', 'TTS', 'VL', 'HD', 'AI', 'LLM', 'Llama', 'MoE'].map(
    (word) => [word.toLowerCase(), word],
  ),
);

/**
 * The binding name a model starts with: its words capitalized and joined by hyphens, known names in their spelling,
 * and version numbers joined by dots, as in the binding name Model-2.1. A taken name gains `-2`.
 */
export function suggestedName(model: string, taken: Set<string>): string {
  const words = (model.split('/').pop() ?? model).split(/[-_:\s]+/).filter(Boolean);
  const parts: string[] = [];
  // After a four-digit year the numbers of a date stay apart.
  let dated = false;
  for (const word of words) {
    if (/^\d{4}$/.test(word)) dated = true;
    const previous = parts[parts.length - 1];
    if (!dated && /^\d{1,2}$/.test(word) && previous !== undefined && /^\d{1,2}(\.\d{1,2})*$/.test(previous)) {
      parts[parts.length - 1] = `${previous}.${word}`;
      continue;
    }
    const known = spelled[word.toLowerCase()];
    // OpenAI's o-series and MiniCPM's -o keep their lower case.
    parts.push(
      known ?? (/^[a-z]/.test(word) && !/^o(\d.*)?$/.test(word) ? word[0]!.toUpperCase() + word.slice(1) : word),
    );
  }
  const base = parts.join('-').slice(0, 120) || 'Model';
  let name = base;
  for (let i = 2; taken.has(name); i++) name = `${base}-${i}`;
  return name;
}

/** Model IDs in reading order: letters without case, numbers by value. */
export const naturalOrder = (a: string, b: string) =>
  a.localeCompare(b, 'en', { numeric: true, sensitivity: 'base' }) || a.localeCompare(b);

/** The binding a connected model is published as; it names its driver when that is not the instance driver. */
export function bindingFor(
  roster: Roster,
  instance: { id: string; revision: number },
  model: string,
  name: string,
  tags: string[],
  driver: DriverManifest = roster.driver!,
): { kind: Kind; body: Data } | { missing: string } {
  const own = driver.id === roster.driver?.id ? {} : { driver: driver.id };
  if (servesModels(driver))
    return {
      kind: 'bindings',
      body: {
        id: name,
        revision: 1,
        instance,
        ...own,
        providerModel: model,
        capabilities: tags,
        contextTokens: roster.modelDetails?.[model]?.contextTokens ?? 131072,
        maxOutputTokens: Math.min(
          8192,
          roster.modelDetails?.[model]?.contextTokens ?? 131072,
          roster.modelDetails?.[model]?.maxOutputTokens ?? 8192,
        ),
        parameters: {},
        recipe: { version: '1', profile: 'agent' },
      },
    };
  const capability = tags[0]!;
  const definition = roster.definitions.find((item) => item.id === capability);
  if (!definition) return { missing: capability };
  return {
    kind: 'capabilityBindings',
    body: {
      id: name,
      revision: 1,
      capability: { id: capability, revision: Number(definition.revision) },
      instance,
      ...own,
      model,
      parameters: {},
      // Generated media arrive as base64 in the response; a video takes minutes.
      ...(capability === 'video.generate'
        ? { maxOutputBytes: 2 ** 24, timeoutSeconds: 900 }
        : ['image.generate', 'audio.synthesize'].includes(capability)
          ? { maxOutputBytes: 2 ** 24, timeoutSeconds: 300 }
          : { maxOutputBytes: 2 ** 20, timeoutSeconds: 120 }),
    },
  };
}
