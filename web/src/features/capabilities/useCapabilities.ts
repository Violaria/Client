import { useEffect, useState } from 'react';
import type { SessionCapabilities } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate, Failure } from '../../protocol.ts';
export function useCapabilities(api: Api, session: string, report: (error: unknown) => void) {
  const [data, setData] = useState<SessionCapabilities | null>(null);
  useEffect(() => {
    let alive = true;
    void api
      .request(route('SessionCapabilities', { SessionId: session }))
      .then((value) => {
        if (!alive) return;
        validate('SessionCapabilities', value);
        const result = value as SessionCapabilities;
        if (result.SessionId !== session) throw new Failure('Protocol.Identity', 'Capability Session differs');
        setData(result);
      })
      .catch((error) => {
        if (alive) report(error);
      });
    return () => {
      alive = false;
    };
  }, [api, session, report]);
  return { data };
}
