import { useState } from 'react';
import type { ArtifactRef } from '@armillary/protocol';
import type { Api } from '../../api.ts';
export function useArtifacts(api: Api, session: string, report: (error: unknown) => void) {
  const [busy, setBusy] = useState(false);
  async function download(ref: ArtifactRef) {
    if (busy) return;
    setBusy(true);
    try {
      const blob = await api.artifact(session, ref),
        url = URL.createObjectURL(blob),
        a = document.createElement('a');
      a.href = url;
      const extensions: Record<string, string> = {
        'application/json': '.json',
        'image/png': '.png',
        'image/jpeg': '.jpg',
        'audio/wav': '.wav',
        'audio/mpeg': '.mp3',
        'video/mp4': '.mp4',
      };
      a.download = `${ref.Id}${extensions[ref.MediaType] ?? '.bin'}`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return { busy, download };
}
