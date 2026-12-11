import { randomId } from '../../id.ts';
import { useEffect, useState } from 'react';
import type {
  MemoryArchiveAccess,
  MemoryFederationGrantList,
  MemoryFederationIdentity,
  MemorySignedTransfer,
  MemoryTransferReceipt,
} from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { validate } from '../../protocol.ts';
import { MemoryClient, transientDelivery } from './client.ts';
import type { Operation } from './client.ts';
export type Mutate = (op: Operation, extra: Record<string, unknown>) => Promise<unknown>;
export type FederationProps = {
  client: MemoryClient;
  access: MemoryArchiveAccess;
  t: Translate;
  report: (e: unknown) => void;
  mutate: Mutate;
  disabled: boolean;
  submit: (session: string, key: string, input: string) => Promise<unknown>;
};
export function useFederation({ client, access, report, mutate, submit }: FederationProps) {
  const [grants, setGrants] = useState<MemoryFederationGrantList | null>(null),
    [identity, setIdentity] = useState<MemoryFederationIdentity | null>(null);
  const [definition, setDefinition] = useState('{}'),
    [packet, setPacket] = useState(''),
    [outgoing, setOutgoing] = useState('');
  const [accepted, setAccepted] = useState<{ session: string; key: string } | null>(null),
    [input, setInput] = useState('');
  async function refresh() {
    const [a, b] = await Promise.all([
      client.call<MemoryFederationGrantList>('Federation/Grants/List', { ...access }),
      client.call<MemoryFederationIdentity>('Federation/Identity', { ...access }),
    ]);
    setGrants(a);
    setIdentity(b);
  }
  useEffect(() => {
    let current = true;
    void Promise.all([
      client.call<MemoryFederationGrantList>('Federation/Grants/List', { ...access }),
      client.call<MemoryFederationIdentity>('Federation/Identity', { ...access }),
    ])
      .then(([g, i]) => {
        if (current) {
          setGrants(g);
          setIdentity(i);
        }
      })
      .catch(report);
    return () => {
      current = false;
    };
  }, [client, access, report]);
  async function create() {
    try {
      const grant = JSON.parse(definition);
      validate('MemoryFederationGrantRequest', grant);
      await mutate('Federation/Grants/Create', { Grant: grant });
      await refresh();
    } catch (e) {
      report(e);
    }
  }
  async function receive() {
    try {
      const decoded = JSON.parse(packet) as MemorySignedTransfer;
      validate('MemorySignedTransfer', decoded);
      const receipt = (await mutate('Federation/Receive', { Packet: decoded })) as MemoryTransferReceipt;
      setPacket('');
      if (receipt.Mode === 'Transient' && receipt.State === 'Ready') setAccepted(transientDelivery(decoded.Payload));
      await refresh();
    } catch (e) {
      report(e);
    }
  }
  async function exportPacket(id: string) {
    try {
      const result = await mutate('Federation/Export', { GrantId: id, OperationId: randomId() });
      setOutgoing(JSON.stringify(result, null, 2));
      await refresh();
    } catch (e) {
      report(e);
    }
  }
  async function revoke(id: string, revision: number) {
    try {
      await mutate('Federation/Grants/Revoke', { GrantId: id, ExpectedRevision: revision });
      await refresh();
    } catch (e) {
      report(e);
    }
  }
  async function run() {
    if (!accepted || !input.trim()) return;
    try {
      await submit(accepted.session, accepted.key, input);
      setAccepted(null);
      setInput('');
    } catch (e) {
      report(e);
    }
  }
  return {
    grants,
    identity,
    definition,
    setDefinition,
    packet,
    setPacket,
    outgoing,
    setOutgoing,
    accepted,
    setAccepted,
    input,
    setInput,
    refresh,
    create,
    receive,
    exportPacket,
    revoke,
    run,
  };
}
