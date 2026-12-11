import type {
  ResearchCallReceipt,
  ResearchPageEvidence,
  ResearchSearchEvidence,
  ResearchCollectRequest,
  ResearchCollectReceipt,
  VersionRef,
  MemoryArchiveDefinition,
} from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import type { Kind } from '../configuration/editor.ts';
import type { StoragePort } from '../../app/state.ts';
import { Failure, ownedBySession, validate } from '../../protocol.ts';
import { randomId } from '../../id.ts';
import { equal } from '../configuration/editor.ts';

export type Evidence =
  { kind: 'page'; value: ResearchPageEvidence } | { kind: 'search'; value: ResearchSearchEvidence };
export function sourceUrl(value: string): string | undefined {
  try {
    const url = new URL(value);
    if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch {
    /* Display an invalid URL as text. */
  }
}
export async function readEvidence(api: Api, session: string, receipt: ResearchCallReceipt): Promise<Evidence> {
  validate('ResearchCallReceipt', receipt);
  if (receipt.Preview.Kind !== 'Research' || !ownedBySession(receipt.Evidence, session))
    throw new Failure('Research.EvidenceInvalid', 'Evidence has a different owner or preview');
  const value: unknown = JSON.parse(await (await api.artifact(session, receipt.Evidence)).text());
  const kind = receipt.Preview.Research.Action.Kind === 'Fetch' ? 'page' : 'search';
  validate(kind === 'page' ? 'ResearchPageEvidence' : 'ResearchSearchEvidence', value);
  const evidence = value as ResearchPageEvidence | ResearchSearchEvidence;
  const artifacts =
    'Raw' in evidence ? [evidence.Raw, ...(evidence.TextArtifact ? [evidence.TextArtifact] : [])] : [evidence.Native];
  if (
    evidence.SessionId !== session ||
    evidence.Id !== receipt.RequestId ||
    artifacts.some((ref) => !ownedBySession(ref, session))
  )
    throw new Failure('Research.EvidenceInvalid', 'Evidence does not match the confirmed receipt');
  return kind === 'page'
    ? { kind, value: evidence as ResearchPageEvidence }
    : { kind, value: evidence as ResearchSearchEvidence };
}
export async function archives(api: Api): Promise<MemoryArchiveDefinition[]> {
  const value = await api.request(route('ListConfig', { Kind: 'MemoryArchives' satisfies Kind }));
  if (!Array.isArray(value)) throw new Failure('Protocol.Invalid', 'Invalid archive catalog');
  value.forEach((v) => validate('MemoryArchiveDefinition', v));
  const items = value as MemoryArchiveDefinition[];
  if (items.some((v) => v.Identity.Authority !== api.hostId))
    throw new Failure('Protocol.Identity', 'Archive belongs to another Host');
  return items;
}
export function collectionReceipt(
  input: ResearchCollectRequest,
  value: unknown,
  authority: string,
): ResearchCollectReceipt {
  validate('ResearchCollectReceipt', value);
  const receipt = value as ResearchCollectReceipt;
  if (
    receipt.OperationId !== input.OperationId ||
    receipt.SessionId !== input.SessionId ||
    receipt.EvidenceArtifactId !== input.EvidenceArtifactId ||
    receipt.Source.Space.Authority !== authority
  )
    throw new Failure('Research.ReceiptMismatch', 'Collection receipt belongs to another operation or Host');
  return receipt;
}
export async function collect(api: Api, input: ResearchCollectRequest): Promise<ResearchCollectReceipt> {
  if (!supports(api, 'ResearchCollection'))
    throw new Failure('Research.Unsupported', 'Host does not provide selected page collection', true);
  validate('ResearchCollectRequest', input);
  return collectionReceipt(input, await api.request(route('CollectResearchPage'), input), api.hostId);
}
type Saved = { input: ResearchCollectRequest; receipt?: ResearchCollectReceipt; attempts: number };
/** Persist intent before sending. Lost acknowledgements and reloads retry the
 * same page, archive revision and operation ID; no new network fetch occurs. */
export class Collection {
  private storage: StoragePort;
  private api: Api;
  readonly session: string;
  readonly evidence: string;
  private key: string;
  busy = false;
  constructor(storage: StoragePort, api: Api, session: string, evidence: string) {
    this.storage = storage;
    this.api = api;
    this.session = session;
    this.evidence = evidence;
    this.key = `Armillary.research-collection.${JSON.stringify([api.hostId, session, evidence])}`;
  }
  saved(): Saved | null {
    let value: Saved | null;
    try {
      const raw = this.storage.getItem(this.key);
      value = raw === null ? null : JSON.parse(raw);
    } catch {
      throw new Failure('Submission.Storage', 'Research collection state is unreadable');
    }
    if (!value) return null;
    validate('ResearchCollectRequest', value.input);
    if (
      value.input.SessionId !== this.session ||
      value.input.EvidenceArtifactId !== this.evidence ||
      !Number.isSafeInteger(value.attempts) ||
      value.attempts < 1
    )
      throw new Failure('Submission.Storage', 'Invalid research collection intent');
    if (value.receipt) collectionReceipt(value.input, value.receipt, this.api.hostId);
    return value;
  }
  private save(value: Saved | null) {
    try {
      if (value) this.storage.setItem(this.key, JSON.stringify(value));
      else this.storage.removeItem(this.key);
    } catch {
      throw new Failure('Submission.Storage', 'Research collection state could not be saved');
    }
  }
  async send(archive?: VersionRef): Promise<ResearchCollectReceipt> {
    if (this.busy) throw new Failure('Submission.Pending', 'A research collection request is in flight');
    this.busy = true;
    try {
      let pending = this.saved();
      if (pending && archive && !equal(pending.input.Archive, archive))
        throw new Failure('Submission.Pending', 'Retry the original collection before selecting another archive');
      if (pending?.receipt) return pending.receipt;
      if (!pending) {
        if (!archive) throw new Failure('Submission.Empty', 'Select an archive');
        pending = {
          input: {
            OperationId: randomId(),
            SessionId: this.session,
            EvidenceArtifactId: this.evidence,
            Archive: structuredClone(archive),
          },
          attempts: 0,
        };
      }
      pending.attempts++;
      validate('ResearchCollectRequest', pending.input);
      this.save(pending);
      let receipt: ResearchCollectReceipt;
      try {
        receipt = await collect(this.api, pending.input);
      } catch (error) {
        if (error instanceof Failure && error.rejected && pending.attempts === 1) this.save(null);
        throw error;
      }
      this.save({ ...pending, receipt });
      return receipt;
    } finally {
      this.busy = false;
    }
  }
}
