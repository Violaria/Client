import type { DriverManifest, GatewayDiscoveredModel } from '@armillary/protocol';
import type { Data, Kind } from './editor.ts';
import type { Translate } from '../../l10n.ts';
import type { Catalog } from './schema.ts';

/** A binding that already uses one of an instance's models. */
export interface Bound {
  kind: Kind;
  Id: string;
  Revision: number;
  model: string;
  tags: string[];
  /** The binding as published. */
  body: Data;
}

/** What an instance's driver can serve and what is bound on the instance, for connecting listed models. */
export interface Roster {
  /** The instance driver, with every capability it serves. */
  driver?: DriverManifest;
  modelDetails?: Record<string, GatewayDiscoveredModel> | undefined;
  bound: Bound[];
  /** Every binding name in use, of either kind. */
  names: Set<string>;
  /** The latest revision of each published capability definition. */
  definitions: Data[];
  refresh: () => Promise<void>;
  publish: (kind: Kind, body: Data) => Promise<void>;
  /** Publishes a changed binding as the revision after `expected`. */
  update: (kind: Kind, body: Data, expected: number) => Promise<void>;
  catalog: Catalog;
  /** Deletes a binding, present when the Host deletes configurations. */
  disconnect?: (bound: Bound) => Promise<void>;
}

type Key = Parameters<Translate>[0];
const tagNames: Record<string, Key> = {
  Chat: 'modelTagChat',
  Tools: 'modelTagTools',
  Reasoning: 'modelTagReasoning',
  'Tensor.Infer': 'modelTagTensor',
  'Text.Embedding': 'modelTagEmbedding',
  'Text.Rerank': 'modelTagRerank',
  'Text.Retrieve': 'modelTagRetrieve',
  'Vision.Ocr': 'modelTagOcr',
  'Vision.Describe': 'modelTagDescribe',
  'Audio.Describe': 'modelTagListen',
  'Audio.Transcribe': 'modelTagTranscribe',
  'Audio.Synthesize': 'modelTagSynthesize',
  'Audio.ConvertVoice': 'modelTagConvertVoice',
  'Image.Render': 'modelTagRender',
  'Image.Generate': 'modelTagGenerate',
  'Video.Generate': 'modelTagVideo',
  'Audio.Generate': 'modelTagAudioGenerate',
  'Text.Decide': 'modelTagDecide',
  ImageInput: 'modelTagImageInput',
  DocumentInput: 'modelTagDocumentInput',
  AudioInput: 'modelTagAudioInput',
};

/** The readable name of a tag; a tag the console does not know keeps its ID. */
export function tagName(t: Translate, tag: string): string {
  const key = tagNames[tag];
  return key ? t(key) : tag;
}

/** A model driver binds models for conversations; any other driver serves one capability per binding. */
export const servesModels = (driver: DriverManifest) => !!driver.ModelRecipes;

// Names that mark a model for embedding, ranking, speech, images or moderation rather than conversation.
const special =
  /embed|rerank|whisper|asr|tts|speech|realtime|audio|transcri|dall-?e|image|omni|veo|sora|video|moderation|ocr|vision-only|lyria|music/i;
// The capability a special model name points to.
const named: [RegExp, string][] = [
  [/ocr/i, 'Vision.Ocr'],
  [/rerank/i, 'Text.Rerank'],
  [/embed/i, 'Text.Embedding'],
  [/asr|whisper|transcri/i, 'Audio.Transcribe'],
  [/tts|speech|realtime/i, 'Audio.Synthesize'],
  [/image|dall-?e/i, 'Image.Generate'],
  [/omni|veo|sora|video/i, 'Video.Generate'],
  [/lyria|music/i, 'Audio.Generate'],
];

/** A tag served by a capability binding: a published capability, or any tag of a driver that binds no models. */
const capabilityTag = (roster: Roster, tag: string) =>
  !roster.driver || !servesModels(roster.driver) || roster.definitions.some((item) => item.Id === tag);

/** The tags a model on this instance can take: every capability its driver serves. */
export function rosterTags(roster: Roster): string[] {
  return [...(roster.driver?.Capabilities ?? [])];
}

/**
 * The tags a model starts with: the conversation tags for a chat model, or the one capability its name points to, else
 * the first capability of a driver that binds no models. A chat model leaves out the media its instance's last probe
 * reports it does not accept (`reported`, the probe's entry for the model).
 */
export function suggestedTags(roster: Roster, model: string, reported?: unknown): string[] {
  if (roster.driver?.Id === 'Armillary') return roster.modelDetails?.[model]?.Contract?.Capabilities ?? [];
  const tags = rosterTags(roster);
  if (roster.modelDetails) return (roster.modelDetails[model]?.Capabilities ?? []).filter((tag) => tags.includes(tag));
  const pointed = named.find(([pattern, capability]) => pattern.test(model) && tags.includes(capability))?.[1];
  if (!servesModels(roster.driver!)) return pointed ? [pointed] : tags.slice(0, 1);
  const media =
    reported && typeof reported === 'object' && 'Media' in reported ? (reported.Media as Record<string, unknown>) : {};
  if (!special.test(model)) return tags.filter((tag) => !capabilityTag(roster, tag) && media[tag] !== false);
  return pointed ? [pointed] : [];
}

/** The tags after toggling `tag`: a capability binding serves one capability, a model binding any model tags. */
export function toggledTags(roster: Roster, tags: string[], tag: string): string[] {
  if (tags.includes(tag)) return tags.filter((item) => item !== tag);
  if (capabilityTag(roster, tag)) return [tag];
  return [...tags.filter((item) => !capabilityTag(roster, item)), tag];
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

/** Keep a custom name for a complete replacement. Partial changes need a separate name. */
export function replacementName(
  source: Pick<Bound, 'Id' | 'model'>,
  model: string,
  taken: Set<string>,
  complete: boolean,
): string {
  // A name written by hand stays; a name spelled from the old model follows the new one.
  const spelling = (name: string) => name.toLowerCase().replace(/[^a-z0-9]/g, '');
  if (complete && spelling(source.Id) !== spelling(suggestedName(source.model, new Set()))) return source.Id;
  return suggestedName(model, taken);
}

/** Model IDs in reading order: letters without case, numbers by value. */
export const naturalOrder = (a: string, b: string) =>
  a.localeCompare(b, 'en', { numeric: true, sensitivity: 'base' }) || a.localeCompare(b);

/** The binding a connected model is published as: a model binding for conversation tags, else a capability binding. */
export function bindingFor(
  roster: Roster,
  instance: { Id: string; Revision: number },
  model: string,
  name: string,
  tags: string[],
): { kind: Kind; body: Data } | { missing: string } {
  if (roster.driver?.Id === 'Armillary') {
    const contract = roster.modelDetails?.[model]?.Contract;
    if (!contract?.Enabled || contract.Model !== model) return { missing: model };
    return {
      kind: 'Bindings',
      body: {
        Id: name,
        Revision: 1,
        Instance: { Id: instance.Id },
        ProviderModel: model,
        Capabilities: contract.Capabilities,
        ContextTokens: contract.ContextTokens,
        MaxOutputTokens: contract.MaxOutputTokens,
        Parameters: { Contract: contract },
        Recipe: { Version: '1', Profile: 'Agent' },
      },
    };
  }
  if (tags.length && !capabilityTag(roster, tags[0]!))
    return {
      kind: 'Bindings',
      body: {
        Id: name,
        Revision: 1,
        Instance: { Id: instance.Id },
        ProviderModel: model,
        Capabilities: tags,
        ContextTokens: roster.modelDetails?.[model]?.ContextTokens ?? 131072,
        MaxOutputTokens: Math.min(
          8192,
          roster.modelDetails?.[model]?.ContextTokens ?? 131072,
          roster.modelDetails?.[model]?.MaxOutputTokens ?? 8192,
        ),
        Parameters: {},
        Recipe: { Version: '1', Profile: 'Agent' },
      },
    };
  const capability = tags[0]!;
  const definition = roster.definitions.find((item) => item.Id === capability);
  if (!definition) return { missing: capability };
  const tensor = roster.modelDetails?.[model]?.Tensor;
  if (roster.driver?.Id === 'Triton' && (!tensor || capability !== 'Tensor.Infer')) return { missing: model };
  return {
    kind: 'CapabilityBindings',
    body: {
      Id: name,
      Revision: 1,
      Capability: { Id: capability },
      Instance: { Id: instance.Id },
      Model: model,
      Parameters: capability === 'Tensor.Infer' ? { Contract: tensor } : {},
      // Generated media arrive as base64 in the response; a video takes minutes.
      ...(capability === 'Video.Generate'
        ? { MaxOutputBytes: 2 ** 24, TimeoutSeconds: 900 }
        : ['Image.Generate', 'Audio.Synthesize'].includes(capability)
          ? { MaxOutputBytes: 2 ** 24, TimeoutSeconds: 300 }
          : { MaxOutputBytes: 2 ** 20, TimeoutSeconds: 120 }),
    },
  };
}
