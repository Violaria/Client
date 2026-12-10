import { ProtocolHeaders } from '@armillary/protocol';
import type {
  ModelCall,
  ModelCallPage,
  ModelCallPreview,
  ModelCallRequest,
  ModelContract,
  ModelControlContract,
  ModelList,
  RecipeList,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

/** A control's value: a string, number, boolean or list of strings, as its contract declares. */
export type ControlValue = string | number | boolean | string[];
/** Control values by control name. */
export type ControlValues = Record<string, ControlValue>;

export async function models(api: Api, after?: string): Promise<ModelList> {
  const value = await api.request(route('listModels', {}, after ? { after } : undefined));
  validate('ModelList', value);
  return value as ModelList;
}
export async function model(api: Api, id: string): Promise<ModelContract> {
  const value = await api.request(route('getModel', { model: id }));
  validate('ModelContract', value);
  return value as ModelContract;
}
/** Accepts a call under `key`; a repeated key returns the call it accepted. */
export async function createCall(api: Api, id: string, key: string, request: ModelCallRequest): Promise<ModelCall> {
  validate('ModelCallRequest', request);
  const value = await api.request(route('createModelCall', { model: id }), request, {
    [ProtocolHeaders.idempotencyKey]: key,
  });
  validate('ModelCall', value);
  return value as ModelCall;
}
export async function previewCall(api: Api, id: string, request: ModelCallRequest): Promise<ModelCallPreview> {
  validate('ModelCallRequest', request);
  const value = await api.request(route('previewModelCall', { model: id }), request);
  validate('ModelCallPreview', value);
  return value as ModelCallPreview;
}
export async function calls(api: Api, after?: string): Promise<ModelCallPage> {
  const value = await api.request(route('listModelCalls', {}, after ? { after } : undefined));
  validate('ModelCallPage', value);
  return value as ModelCallPage;
}
export async function cancelCall(api: Api, id: string): Promise<ModelCall> {
  const value = await api.request(route('cancelModelCall', { callId: id }));
  validate('ModelCall', value);
  return value as ModelCall;
}
export async function recipes(api: Api, after?: string): Promise<RecipeList> {
  const value = await api.request(route('listRecipes', {}, after ? { after } : undefined));
  validate('RecipeList', value);
  return value as RecipeList;
}

/** The request of one user message with its options. Empty options are left out. */
export function callRequest(
  message: string,
  system: string,
  controls: ControlValues,
  after?: string,
): ModelCallRequest {
  return {
    messages: [{ role: 'user', blocks: [{ kind: 'text', text: message }] }],
    ...(system.trim() ? { system } : {}),
    ...(Object.keys(controls).length ? { controls } : {}),
    ...(after ? { after } : {}),
  };
}

/** The text a form field holds for a control value. */
export function controlText(value: unknown): string {
  if (value === undefined || value === null) return '';
  return Array.isArray(value) ? value.join('\n') : String(value);
}

/**
 * The value a control takes from the text of its field, or the reason the text is refused. An empty field leaves the
 * control at its default.
 */
export function controlValue(
  control: ModelControlContract,
  text: string,
): { value?: ControlValue; error?: 'invalid' | 'range' } {
  if (text === '') return {};
  switch (control.kind) {
    case 'enum':
      return control.values?.includes(text) ? { value: text } : { error: 'invalid' };
    case 'boolean':
      return text === 'true' ? { value: true } : text === 'false' ? { value: false } : { error: 'invalid' };
    case 'number':
    case 'integer': {
      const number = Number(text);
      if (!Number.isFinite(number) || (control.kind === 'integer' && !Number.isInteger(number))) {
        return { error: 'invalid' };
      }
      if (
        (control.minimum !== undefined && number < control.minimum) ||
        (control.maximum !== undefined && number > control.maximum)
      ) {
        return { error: 'range' };
      }
      return { value: number };
    }
    case 'list': {
      // One item per line.
      const items = text.split('\n').filter((item) => item !== '');
      return items.length > (control.maxItems ?? 16) ? { error: 'range' } : { value: items };
    }
    default:
      return { error: 'invalid' };
  }
}

/** The values the fields give, or nothing when a field is refused. */
export function controlValues(
  controls: Record<string, ModelControlContract>,
  fields: Record<string, string>,
): ControlValues | null {
  const values: ControlValues = {};
  for (const [name, control] of Object.entries(controls)) {
    const { value, error } = controlValue(control, fields[name] ?? '');
    if (error) return null;
    if (value !== undefined) values[name] = value;
  }
  return values;
}
