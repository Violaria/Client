import type { Data } from './editor.ts';

/** The capability a mailbox serves. */
export const MAIL = 'Mail.Box';
/** The tools a recipe uses its mailbox with. */
export const MAIL_TOOLS = ['MailSearch', 'MailRead', 'MailSend'] as const;
/** The mail tools that ask for approval: sending reaches people outside the Session. */
export const MAIL_APPROVED = ['MailSend'] as const;
/** The setting every mailbox needs to answer within a conversation, in seconds and bytes. */
export const mailLimits = { TimeoutSeconds: 60, MaxOutputBytes: 2 ** 24 };
export const isMailbox = (binding: Data) =>
  typeof binding.Capability === 'object' && binding.Capability !== null && (binding.Capability as Data).Id === MAIL;

/** The mail capability, as the first mailbox of a Host publishes it. One input names one operation. */
export const mailCapability: Data = {
  Id: MAIL,
  Version: '1.0.0',
  Streaming: false,
  SideEffect: 'None',
  InputSchema: { type: 'object', minProperties: 1, maxProperties: 1 },
  OutputSchema: { type: 'object' },
  ParametersSchema: {
    type: 'object',
    properties: {
      Identity: { type: 'string', minLength: 3, maxLength: 320 },
      Mailboxes: {
        type: 'array',
        items: { type: 'string', minLength: 1, maxLength: 256 },
        minItems: 1,
        maxItems: 64,
      },
      Description: { type: 'string', minLength: 1, maxLength: 1024 },
    },
    additionalProperties: false,
  },
};
