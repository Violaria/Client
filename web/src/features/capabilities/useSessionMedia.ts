import { useState } from 'react';
import type { MediaArtifactPage } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { ownedBySession, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

export function useSessionMedia(api: Api, session: string, report: (error: unknown) => void) {
  const [page, setPage] = useState<MediaArtifactPage | null>(null);
  const [busy, setBusy] = useState(false);

  async function load(before?: string) {
    const query = before ? { Before: before } : undefined;
    const response = await api.request(route('ListSessionMedia', { SessionId: session }, query));
    validate('MediaArtifactPage', response);
    const next = response as MediaArtifactPage;
    const items = next.Items.filter((ref) => ownedBySession(ref, session));
    setPage((previous) => ({
      ...next,
      Items: before && previous ? [...previous.Items, ...items] : items,
    }));
  }

  async function update(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    try {
      await action();
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }

  return {
    page,
    busy,
    load: (before?: string) => update(() => load(before)),
    upload: (file: File) =>
      update(async () => {
        await api.importMedia(session, file);
        await load();
      }),
  };
}
