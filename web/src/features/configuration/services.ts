import type { ServiceDirectory, ServiceGroup } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';
import type { Data } from './editor.ts';

export async function services(api: Pick<Api, 'request'>): Promise<ServiceDirectory> {
  const directory = await api.request(route('ListServices'));
  validate('ServiceDirectory', directory);
  return directory as ServiceDirectory;
}

export function inferenceGroups(directory?: ServiceDirectory) {
  if (!directory) return [];
  return [
    { label: 'hostInstanceChat', group: directory.LanguageModels },
    { label: 'hostInstanceInference', group: directory.SpecializedInference },
  ] as const;
}

export function inferenceServices(directory?: ServiceDirectory) {
  return inferenceGroups(directory).flatMap(({ group }) => group.Items.map((item) => ({ ...item })));
}

/** Full configuration is fetched separately, only for editing. */
export function connections(group: ServiceGroup, records: Data[]) {
  const byId = new Map(records.map((item) => [item.Id, item]));
  return group.Items.flatMap(({ Id, Driver }) => {
    const item = byId.get(Id);
    return item?.Driver === Driver ? [item] : [];
  });
}

/** A provider has one price list even if connections use both inference roles. */
export function providerGroups(directory: ServiceDirectory, priced: readonly string[]) {
  const groups = inferenceGroups(directory);
  const owners = new Map<string, string>();
  for (const { label, group } of groups) {
    for (const { Driver } of group.Items) if (!owners.has(Driver)) owners.set(Driver, label);
  }
  for (const { label, group } of groups) {
    for (const id of group.Drivers) if (!owners.has(id) && priced.includes(id)) owners.set(id, label);
  }
  return groups
    .map(({ label }) => ({
      label,
      providers: [...owners]
        .filter(([, owner]) => owner === label)
        .map(([id]) => id)
        .sort(),
    }))
    .filter(({ providers }) => providers.length);
}
