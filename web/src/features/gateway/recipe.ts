import type { ConfigRef } from '@armillary/protocol';
import { equal, object, type Data } from '../configuration/editor.ts';
import { Failure } from '../../protocol.ts';

/** Replace a legacy primary binding and its mapping while retaining the routes used by other models. */
export function primaryRoute(body: Data, route: ConfigRef): Data {
  const next: Data = { ...body, ModelRoute: { ...route } };
  if (!Object.hasOwn(body, 'ModelBinding')) return next;
  delete next.ModelBinding;
  if (body.ModelRoutes === undefined) return next;
  if (!Array.isArray(body.ModelRoutes)) throw new Failure('Config.Input', 'Invalid model route list');
  const shared =
    object(body.ModelBindings) && Object.values(body.ModelBindings).some((ref) => equal(ref, body.ModelBinding));
  if (!shared) {
    const retained = body.ModelRoutes.filter(
      (mapping) => !object(mapping) || !equal(mapping.ModelBinding, body.ModelBinding),
    );
    if (retained.length) next.ModelRoutes = retained;
    else delete next.ModelRoutes;
  }
  return next;
}
