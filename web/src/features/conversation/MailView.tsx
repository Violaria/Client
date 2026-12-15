import type { MailAddress, MailSendPreview } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { formatDate } from '../../l10n.ts';

/** The labels of the heads of a message. */
type Head = 'mailFrom' | 'mailTo' | 'mailCc' | 'mailReceived' | 'mailSubject';

interface Summary {
  Id: string;
  From: MailAddress[];
  Subject: string;
  ReceivedAt: string;
  Unread: boolean;
  Preview: string;
  Attachments: number;
}
interface Attachment {
  Name: string;
  Type: string;
  Size: number;
}
/** What a mail tool returned: messages found, a message read or a message sent. */
export type MailResult =
  | { kind: 'search'; mailbox: string; messages: Summary[] }
  | {
      kind: 'read';
      mailbox: string;
      from: MailAddress[];
      to: MailAddress[];
      cc: MailAddress[];
      subject: string;
      receivedAt: string;
      text: string;
      truncated: boolean;
      attachments: Attachment[];
    }
  | { kind: 'sent'; mailbox: string; from: MailAddress; to: MailAddress[]; cc: MailAddress[]; subject: string };

const addresses = (value: unknown): MailAddress[] =>
  Array.isArray(value)
    ? value.filter(
        (item): item is MailAddress =>
          typeof item === 'object' && item !== null && typeof (item as MailAddress).Email === 'string',
      )
    : [];
/** The result of a mail tool; undefined for any other result. */
export function mailOf(content: unknown): MailResult | undefined {
  if (typeof content !== 'object' || content === null) return undefined;
  const value = content as Record<string, unknown>;
  if (typeof value.Mailbox !== 'string') return undefined;
  const text = (key: string) => (typeof value[key] === 'string' ? (value[key] as string) : '');
  if (Array.isArray(value.Messages))
    return { kind: 'search', mailbox: value.Mailbox, messages: value.Messages as Summary[] };
  if (typeof value.Text === 'string')
    return {
      kind: 'read',
      mailbox: value.Mailbox,
      from: addresses(value.From),
      to: addresses(value.To),
      cc: addresses(value.Cc),
      subject: text('Subject'),
      receivedAt: text('ReceivedAt'),
      text: value.Text,
      truncated: value.Truncated === true,
      attachments: Array.isArray(value.Attachments) ? (value.Attachments as Attachment[]) : [],
    };
  if (typeof value.MessageId === 'string' && typeof value.From === 'object' && value.From !== null)
    return {
      kind: 'sent',
      mailbox: value.Mailbox,
      from: value.From as MailAddress,
      to: addresses(value.To),
      cc: addresses(value.Cc),
      subject: text('Subject'),
    };
  return undefined;
}
export const addressText = (address: MailAddress) =>
  address.Name ? `${address.Name} <${address.Email}>` : address.Email;
const named = (list: MailAddress[]) => list.map((address) => address.Name ?? address.Email).join(', ');
const when = (time: string) => {
  const ms = Date.parse(time);
  return Number.isNaN(ms) ? time : formatDate(ms);
};
const size = (bytes: number) =>
  bytes < 1024
    ? `${bytes} B`
    : bytes < 2 ** 20
      ? `${(bytes / 1024).toFixed(0)} KiB`
      : `${(bytes / 2 ** 20).toFixed(1)} MiB`;

function Heads({ t, rows }: { t: Translate; rows: [Head, string][] }) {
  return (
    <dl className="mail-heads">
      {rows
        .filter(([, value]) => value)
        .map(([label, value]) => (
          <div key={label}>
            <dt>{t(label)}</dt>
            <dd>{value}</dd>
          </div>
        ))}
    </dl>
  );
}

export function MailView({ result, t }: { result: MailResult; t: Translate }) {
  if (result.kind === 'search')
    return (
      <section className="passages mail-list">
        <p className="muted">{t('mailFound', { Mailbox: result.mailbox, Count: result.messages.length })}</p>
        <ol>
          {result.messages.map((message) => (
            <li key={message.Id} className={message.Unread ? 'unread' : undefined}>
              <details>
                <summary>
                  <span className="mail-from">{named(message.From)}</span>
                  <span className="passage-title">{message.Subject || '—'}</span>
                  {message.Attachments > 0 && <span className="passage-location">📎 {message.Attachments}</span>}
                  <time className="passage-score">{when(message.ReceivedAt)}</time>
                </summary>
                <pre>{message.Preview}</pre>
              </details>
            </li>
          ))}
        </ol>
      </section>
    );
  if (result.kind === 'read')
    return (
      <section className="passages mail-message">
        <h4>{result.subject || '—'}</h4>
        <Heads
          t={t}
          rows={[
            ['mailFrom', result.from.map(addressText).join(', ')],
            ['mailTo', result.to.map(addressText).join(', ')],
            ['mailCc', result.cc.map(addressText).join(', ')],
            ['mailReceived', when(result.receivedAt)],
          ]}
        />
        <pre>{result.text}</pre>
        {result.truncated && <p className="muted">{t('mailTruncated')}</p>}
        {result.attachments.length > 0 && (
          <ul className="mail-attachments">
            {result.attachments.map((item, index) => (
              <li key={index}>
                📎 {item.Name || item.Type} <small>{size(item.Size)}</small>
              </li>
            ))}
          </ul>
        )}
      </section>
    );
  return (
    <section className="passages mail-message">
      <p className="muted">{t('mailSent', { Mailbox: result.mailbox })}</p>
      <Heads
        t={t}
        rows={[
          ['mailFrom', addressText(result.from)],
          ['mailTo', result.to.map(addressText).join(', ')],
          ['mailCc', result.cc.map(addressText).join(', ')],
          ['mailSubject', result.subject],
        ]}
      />
    </section>
  );
}

/** The message a MailSend call asks to send. */
export function MailPreviewView({ mail, t, sent = false }: { mail: MailSendPreview; t: Translate; sent?: boolean }) {
  return (
    <section className="job-preview mail-message">
      <h4>{t(sent ? 'mailSent' : 'mailSendPreview', { Mailbox: mail.Mailbox })}</h4>
      <Heads
        t={t}
        rows={[
          ['mailFrom', addressText(mail.From)],
          ['mailTo', mail.To.map(addressText).join(', ')],
          ['mailCc', mail.Cc.map(addressText).join(', ')],
          ['mailSubject', mail.Subject],
        ]}
      />
      <pre>{mail.Body}</pre>
      {mail.Truncated && <p className="muted">{t('mailTruncated')}</p>}
    </section>
  );
}
