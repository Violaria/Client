import type { VersionRef } from '@armillary/protocol';
import { object } from '../configuration/editor.ts';
import { Failure } from '../../protocol.ts';

/** Change only the primary model's route; auxiliary and delegated mappings survive. */
export function primaryRoute(body: unknown, route?: VersionRef): Record<string, unknown> {
  if (
    !object(body) ||
    !object(body.modelBinding) ||
    typeof body.modelBinding.id !== 'string' ||
    !Number.isSafeInteger(body.modelBinding.revision)
  )
    throw new Failure('config.input', 'Recipe requires an exact primary model binding');
  const binding = body.modelBinding;
  if (body.modelRoutes !== undefined && !Array.isArray(body.modelRoutes))
    throw new Failure('config.input', 'Invalid model route list');
  const mappings = (body.modelRoutes ?? []) as unknown[];
  const retained = mappings.filter(
    (mapping) =>
      !(
        object(mapping) &&
        object(mapping.modelBinding) &&
        mapping.modelBinding.id === binding.id &&
        mapping.modelBinding.revision === binding.revision
      ),
  );
  const next = { ...body };
  if (route) retained.push({ modelBinding: { ...binding }, route: { ...route } });
  if (retained.length) next.modelRoutes = retained;
  else delete next.modelRoutes;
  return next;
}
