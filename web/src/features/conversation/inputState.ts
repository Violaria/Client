import { randomId } from '../../id.ts';
import { clientTimeZone, inputDraft, sameSkill } from './skills.ts';
import type { SessionInput, SessionInputRequest } from '@armillary/protocol';
import { ClientState } from '../../app/state.ts';
import type { Exclusive, InputPending } from '../../app/state.ts';
import { Failure, validate } from '../../protocol.ts';

export function inputReceipt(value: unknown, session: string, id?: string): SessionInput {
  validate('SessionInput', value);
  const item = value as SessionInput;
  if (item.SessionId !== session || (id && item.Id !== id))
    throw new Failure('Protocol.Identity', 'Input belongs to another Session');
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
        (pending.Request.Input !== body.Input ||
          pending.Request.Priority !== body.Priority ||
          !sameSkill(pending.Request.Skill, body.Skill))
      )
        throw new Failure('Submission.Pending', 'Retry the original queue request');
      if (!pending) {
        if (!body) throw new Failure('Submission.Empty', 'No queued submission');
        body = { ...body, ...clientTimeZone() };
        validate('SessionInputRequest', body);
        pending = {
          SchemaVersion: 1,
          Scope: this.state.scope,
          Session: session,
          Key: randomId(),
          Request: structuredClone(body),
          Attempts: 0,
        };
      }
      pending.Attempts++;
      if (!Number.isSafeInteger(pending.Attempts)) throw new Failure('Submission.Storage', 'Attempt limit');
      this.state.saveInput(pending);
      let value: unknown;
      try {
        value = await this.request(session, pending);
      } catch (error) {
        if (error instanceof Failure && error.rejected && pending.Attempts === 1) this.state.clearInput(session);
        throw error;
      }
      const receipt = inputReceipt(value, session);
      if (
        receipt.Request.Input !== pending.Request.Input ||
        receipt.Request.Priority !== pending.Request.Priority ||
        !sameSkill(receipt.Request.Skill, pending.Request.Skill)
      )
        throw new Failure('Protocol.Identity', 'Input receipt differs from submitted text');
      if (this.state.draft(session) === inputDraft(pending.Request.Input, pending.Request.Skill))
        this.state.setDraft(session, '');
      this.state.clearInput(session);
      return receipt;
    });
  }
}

export function withdrawnHuman(value: unknown, session: string, id: string): SessionInput {
  const item = inputReceipt(value, session, id);
  if (item.Source || item.State !== 'Withdrawn')
    throw new Failure('Protocol.Invalid', 'Human withdrawal was not confirmed');
  return item;
}
