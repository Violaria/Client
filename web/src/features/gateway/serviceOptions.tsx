import type { ServiceDirectory } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { inferenceGroups } from '../configuration/services.ts';
import { instanceName } from '../configuration/instanceName.ts';
import { naturalOrder } from '../configuration/roster.ts';

export function serviceOptions(directory: ServiceDirectory | undefined, t: Translate) {
  return inferenceGroups(directory).map(({ label, group }) => (
    <optgroup key={label} label={t(label)}>
      {group.Items.map((item) => ({ id: item.Id, ...instanceName(item) }))
        .toSorted((a, b) => naturalOrder(a.label, b.label) || naturalOrder(a.badge ?? '', b.badge ?? ''))
        .map(({ id, label, badge }) => (
          <option key={id} value={id}>
            {badge ? label + ' · ' + badge : label}
          </option>
        ))}
    </optgroup>
  ));
}
