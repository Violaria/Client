import type { ApprovalView, AskUserQuestionInput, ExitPlanModeInput } from '@armillary/protocol';
import { useState } from 'react';
import type { Translate } from '../../l10n.ts';
import { Markdown } from './Markdown.tsx';

type Decide = (decision: string, answers?: string[]) => Promise<void>;

/** The requests a person answers rather than allows. */
export function personal(approval: ApprovalView): boolean {
  return approval.Call.Name === 'AskUserQuestion' || approval.Call.Name === 'ExitPlanMode';
}

/** The questions of a call, or its plan, with what answers them. */
export function Dialogue({ approval, t, decide }: { approval: ApprovalView; t: Translate; decide: Decide }) {
  const [deciding, setDeciding] = useState(false);
  const settle = (decision: string, answers?: string[]) => {
    setDeciding(true);
    void decide(decision, answers).finally(() => setDeciding(false));
  };
  return approval.Call.Name === 'ExitPlanMode' ? (
    <Plan plan={(approval.Call.Arguments as ExitPlanModeInput).Plan} t={t} deciding={deciding} settle={settle} />
  ) : (
    <Questions input={approval.Call.Arguments as AskUserQuestionInput} t={t} deciding={deciding} settle={settle} />
  );
}

type Part = { t: Translate; deciding: boolean; settle: (decision: string, answers?: string[]) => void };

function Questions({ input, t, deciding, settle }: Part & { input: AskUserQuestionInput }) {
  const [chosen, setChosen] = useState<readonly (readonly string[])[]>(() => input.Questions.map(() => []));
  const [typed, setTyped] = useState<readonly string[]>(() => input.Questions.map(() => ''));
  const answers = input.Questions.map((_, index) => typed[index]?.trim() || (chosen[index] ?? []).join(', '));
  const choose = (index: number, label: string, several: boolean) => {
    setTyped((old) => old.with(index, ''));
    setChosen((old) => {
      const now = old[index] ?? [];
      const next = now.includes(label) ? now.filter((one) => one !== label) : several ? [...now, label] : [label];
      return old.with(index, next);
    });
  };
  return (
    <form
      className="dialogue"
      onSubmit={(event) => {
        event.preventDefault();
        settle('Approve', answers);
      }}
    >
      {input.Questions.map((question, index) => (
        <fieldset key={index} disabled={deciding}>
          <legend>{question.Question}</legend>
          <div className="dialogue-options">
            {question.Options.map(({ Label: label, Description: description }) => (
              <button
                key={label}
                type="button"
                aria-pressed={chosen[index]?.includes(label) ?? false}
                onClick={() => choose(index, label, question.MultiSelect === true)}
              >
                <strong>{label}</strong>
                {description && <small>{description}</small>}
              </button>
            ))}
          </div>
          <input
            type="text"
            aria-label={t('dialogueOther')}
            placeholder={t('dialogueOther')}
            maxLength={8192}
            value={typed[index]}
            onChange={(event) => {
              const { value } = event.currentTarget;
              setTyped((old) => old.with(index, value));
              if (value) setChosen((old) => old.with(index, []));
            }}
          />
        </fieldset>
      ))}
      <div className="actions">
        <button className="primary" type="submit" disabled={deciding || answers.some((answer) => !answer)}>
          {t('dialogueSubmit')}
        </button>
        <button type="button" disabled={deciding} onClick={() => settle('Deny')}>
          {t('deny')}
        </button>
      </div>
    </form>
  );
}

function Plan({ plan, t, deciding, settle }: Part & { plan: string }) {
  const [feedback, setFeedback] = useState('');
  const changes = feedback.trim();
  return (
    <form
      className="dialogue"
      onSubmit={(event) => {
        event.preventDefault();
        settle('Approve', changes ? [changes] : undefined);
      }}
    >
      <div className="dialogue-plan">
        <Markdown text={plan} />
      </div>
      <textarea
        aria-label={t('planFeedback')}
        placeholder={t('planFeedback')}
        rows={2}
        maxLength={8192}
        disabled={deciding}
        value={feedback}
        onChange={(event) => setFeedback(event.currentTarget.value)}
      />
      <div className="actions">
        <button className="primary" type="submit" disabled={deciding}>
          {t(changes ? 'planRevise' : 'planAccept')}
        </button>
        <button type="button" disabled={deciding} onClick={() => settle('Deny')}>
          {t('deny')}
        </button>
      </div>
    </form>
  );
}
