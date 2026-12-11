import type { HookDefinition } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { IconName } from '../../app/Menu.tsx';

type Template = Pick<HookDefinition, 'Event' | 'Script' | 'ReadsWorkspace' | 'TimeoutSeconds'> & {
  key: 'hookTemplateDanger' | 'hookTemplateSecret' | 'hookTemplateSyntax' | 'hookTemplateReview';
  icon: IconName;
  Tools?: string[];
};

/** A hook in Python that begins by reading its document. */
const python = (imports: string, body: string): HookDefinition['Script'] => ({
  Language: 'Python',
  Source: `import ${imports}\n\nhook = json.load(sys.stdin)\n${body.trim()}\n`,
});
/** The line that answers with `message`. A JSON string is a Python string. */
const answer = (decision: string, message: string) =>
  `print(json.dumps({"Decision": "${decision}", "Message": ${message}}))`;

/** Hooks a person can start from. */
export const templates = (t: Translate): Template[] => [
  {
    key: 'hookTemplateDanger',
    icon: 'shield',
    Event: 'PreToolUse',
    Tools: ['Exec'],
    ReadsWorkspace: false,
    TimeoutSeconds: 5,
    Script: python(
      'json, re, sys',
      String.raw`
call = hook["Call"]["Arguments"]
line = call.get("Command") or " ".join([call.get("Program", ""), *call.get("Arguments", [])])
dangerous = [
    r"\brm\s+(-\w+\s+)*-\w*r\w*\s+(-\w+\s+)*(/|~|\*|\.\.)",
    r"\b(mkfs|fdisk|shutdown|reboot)\b",
    r"\bdd\b.*\bof=/dev/",
    r"\bgit\s+push\b.*(--force\b|\s-f\b)",
    r"\bgit\s+reset\s+--hard\b",
    r"\b(Remove-Item|ri|rd|rmdir|del)\b.*(-Recurse|/s)\b.*[A-Za-z]:\\\s*$",
    r"\bFormat-Volume\b",
]
if any(re.search(pattern, line, re.I) for pattern in dangerous):
    ${answer('Deny', JSON.stringify(t('hookMessageDanger')))}`,
    ),
  },
  {
    key: 'hookTemplateSecret',
    icon: 'file',
    Event: 'PreToolUse',
    Tools: ['Write', 'Edit'],
    ReadsWorkspace: false,
    TimeoutSeconds: 5,
    Script: python(
      'fnmatch, json, sys',
      `
path = hook["Call"]["Arguments"]["Path"].replace("\\\\", "/")
guarded = [".env", ".env.*", "*.key", "*.pem", "credentials*", "id_rsa*"]
if any(fnmatch.fnmatch(path.split("/")[-1], pattern) for pattern in guarded):
    ${answer('Ask', JSON.stringify(t('hookMessageSecret')))}`,
    ),
  },
  {
    key: 'hookTemplateSyntax',
    icon: 'code',
    Event: 'PostToolUse',
    Tools: ['Write', 'Edit'],
    ReadsWorkspace: true,
    TimeoutSeconds: 10,
    Script: python(
      'ast, json, pathlib, sys',
      `
call = hook["Call"]["Arguments"]
path = call["Path"]
if hook["Result"]["IsError"]:
    sys.exit()
if hook.get("Workspace"):
    text = pathlib.Path(hook["Workspace"], path).read_text(errors="replace")
else:
    # The folder is on another computer: only a whole file can be checked.
    text = call.get("Content")
if text is None:
    sys.exit()
try:
    if path.endswith(".py"):
        ast.parse(text)
    elif path.endswith(".json"):
        json.loads(text)
except (SyntaxError, ValueError) as error:
    ${answer('Feedback', 'f"{path}: {error}"')}`,
    ),
  },
  {
    key: 'hookTemplateReview',
    icon: 'eye',
    Event: 'Stop',
    ReadsWorkspace: false,
    TimeoutSeconds: 5,
    Script: python(
      'json, sys',
      `
if hook["Continuations"] == 0:
    ${answer('Continue', JSON.stringify(t('hookMessageReview')))}`,
    ),
  },
];
