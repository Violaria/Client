import { useEffect, useState } from 'react';
import type { CompactionSettings, CompactionSettingsUpdate } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

/** The user's compaction settings on the Host; `save` publishes a change against the version read. */
export function useCompactionSettings(api: Api, report: (error: unknown) => void, saved: () => void) {
  const [settings, setSettings] = useState<CompactionSettings>();
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let alive = true;
    void api
      .request(route('compactionSettings'))
      .then((value) => {
        validate('CompactionSettings', value);
        if (alive) setSettings(value as CompactionSettings);
      })
      .catch((error) => {
        if (alive) report(error);
      });
    return () => {
      alive = false;
    };
  }, [api, report]);
  async function save(change: Partial<CompactionSettingsUpdate>) {
    if (!settings) return;
    const update: CompactionSettingsUpdate = {
      expectedVersion: settings.version,
      models: settings.models,
      idleCompaction: settings.idleCompaction,
      ...(settings.autoCompactWindow !== undefined ? { autoCompactWindow: settings.autoCompactWindow } : {}),
      ...change,
    };
    if ('autoCompactWindow' in change && change.autoCompactWindow === undefined) delete update.autoCompactWindow;
    setBusy(true);
    try {
      const value = await api.request(route('publishCompactionSettings'), update);
      validate('CompactionSettings', value);
      setSettings(value as CompactionSettings);
      saved();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return { settings, busy, save };
}
