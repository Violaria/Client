import type { VersionRef } from '@armillary/protocol';
import { equal, object, type Data } from '../configuration/editor.ts';
import { Failure } from '../../protocol.ts';

/** Replace a legacy primary binding and its mapping while retaining the routes used by other models. */
export function primaryRoute(body: Data, route: VersionRef): Data {
  const next: Data = { ...body, modelRoute: { ...route } };
  if (!Object.hasOwn(body, 'modelBinding')) return next;
  delete next.modelBinding;
  if (body.modelRoutes === undefined) return next;
  if (!Array.isArray(body.modelRoutes)) throw new Failure('config.input', 'Invalid model route list');
  const shared =
    object(body.modelBindings) && Object.values(body.modelBindings).some((ref) => equal(ref, body.modelBinding));
  if (!shared) {
    const retained = body.modelRoutes.filter(
      (mapping) => !object(mapping) || !equal(mapping.modelBinding, body.modelBinding),
    );
    if (retained.length) next.modelRoutes = retained;
    else delete next.modelRoutes;
  }
  return next;
}
