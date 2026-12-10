import { randomId } from '../../id.ts';
import { inputDraft, sameSkill } from './skills.ts';
import type { SessionInput, SessionInputRequest } from '@armillary/protocol';
import { ClientState } from '../../app/state.ts';
import type { Exclusive, InputPending } from '../../app/state.ts';
import { Failure, validate } from '../../protocol.ts';

export function inputReceipt(value: unknown, session: string, id?: string): SessionInput {
  validate('SessionInput', value);
  const item = value as SessionInput;
  if (item.sessionId !== session || (id && item.id !== id))
    throw new Failure('protocol.identity', 'Input belongs to another Session');
  return item;
}
export class InputSubmissions {
  private state: ClientState;
  private exclusive: Exclusive;
  private request: (session: string, pending: InputPending) => Promise<unknown>;
  constructor(
    state: ClientState,
    exclusive: Exclusive,
    request: (session: string, pending: InputPending) => Promise<unknown>,
  ) {
    this.state = state;
    this.exclusive = exclusive;
    this.request = request;
  }
  async send(session: string, body?: SessionInputRequest): Promise<SessionInput> {
    return this.exclusive(this.state.key('input-send-lock', session), async () => {
      let pending = this.state.inputPending(session);
      if (
        pending &&
        body &&
        (pending.request.input !== body.input ||
          pending.request.priority !== body.priority ||
          !sameSkill(pending.request.skill, body.skill))
      )
        throw new Failure('submission.pending', 'Retry the original queue request');
      if (!pending) {
        if (!body) throw new Failure('submission.empty', 'No queued submission');
        validate('SessionInputRequest', body);
        pending = {
          schemaVersion: 1,
          scope: this.state.scope,
          session,
          key: randomId(),
          request: structuredClone(body),
          attempts: 0,
        };
      }
      pending.attempts++;
      if (!Number.isSafeInteger(pending.attempts)) throw new Failure('submission.storage', 'Attempt limit');
      this.state.saveInput(pending);
      let value: unknown;
      try {
        value = await this.request(session, pending);
      } catch (error) {
        if (error instanceof Failure && error.rejected && pending.attempts === 1) this.state.clearInput(session);
        throw error;
      }
      const receipt = inputReceipt(value, session);
      if (
        receipt.request.input !== pending.request.input ||
        receipt.request.priority !== pending.request.priority ||
        !sameSkill(receipt.request.skill, pending.request.skill)
      )
        throw new Failure('protocol.identity', 'Input receipt differs from submitted text');
      if (this.state.draft(session) === inputDraft(pending.request.input, pending.request.skill))
        this.state.setDraft(session, '');
      this.state.clearInput(session);
      return receipt;
    });
  }
}

export function withdrawnHuman(value: unknown, session: string, id: string): SessionInput {
  const item = inputReceipt(value, session, id);
  if (item.source || item.state !== 'withdrawn')
    throw new Failure('protocol.invalid', 'Human withdrawal was not confirmed');
  return item;
}
