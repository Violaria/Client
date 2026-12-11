// Lets an Armillary conversation on this machine see what is open in the editor. The extension
// answers on a local port, to whoever can read the file that names the port and its token.
'use strict';
const vscode = require('vscode');
const crypto = require('node:crypto');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');

const BODY = 64 * 1024;
const PROBLEMS = 200;
const SEVERITIES = ['Error', 'Warning', 'Information', 'Hint'];

function directory() {
  const home = os.homedir();
  const state =
    process.env.XDG_STATE_HOME ||
    (process.platform === 'win32'
      ? process.env.LOCALAPPDATA || path.join(home, 'AppData', 'Local')
      : path.join(home, '.local', 'state'));
  return path.join(state, 'armillary', 'editors');
}
function state() {
  const editor = vscode.window.activeTextEditor;
  if (!editor || editor.document.uri.scheme !== 'file') return {};
  const { document, selection } = editor;
  return {
    File: document.uri.fsPath,
    Selection: {
      Start: selection.start.line + 1,
      End: selection.end.line + 1,
      Text: document.getText(selection),
    },
  };
}
function diagnostics(file) {
  const problems = [];
  for (const [uri, marks] of vscode.languages.getDiagnostics()) {
    if (uri.scheme !== 'file' || (file && path.resolve(file) !== uri.fsPath)) continue;
    for (const mark of marks) {
      problems.push({
        File: uri.fsPath,
        Line: mark.range.start.line + 1,
        Severity: SEVERITIES[mark.severity],
        Message: mark.message,
        Source: mark.source,
      });
    }
  }
  return { Problems: problems.slice(0, PROBLEMS), Truncated: problems.length > PROBLEMS };
}
async function open({ File: file, Line: line }) {
  const editor = await vscode.window.showTextDocument(vscode.Uri.file(file));
  if (line) {
    const place = new vscode.Position(Math.max(0, line - 1), 0);
    editor.selection = new vscode.Selection(place, place);
    editor.revealRange(new vscode.Range(place, place), vscode.TextEditorRevealType.InCenter);
  }
  return { Opened: file };
}
async function body(request) {
  let text = '';
  for await (const chunk of request) {
    text += chunk;
    if (text.length > BODY) throw new Error('The request is too long');
  }
  return text ? JSON.parse(text) : {};
}

exports.activate = (context) => {
  const token = crypto.randomBytes(32).toString('hex');
  const server = http.createServer(async (request, response) => {
    const reply = (status, value) => {
      response.writeHead(status, { 'Content-Type': 'application/json' });
      response.end(JSON.stringify(value));
    };
    if (request.headers.authorization !== `Bearer ${token}`) return reply(401, {});
    try {
      switch (`${request.method} ${request.url}`) {
        case 'GET /State':
          return reply(200, state());
        case 'POST /Diagnostics':
          return reply(200, diagnostics((await body(request)).File));
        case 'POST /Open':
          return reply(200, await open(await body(request)));
        default:
          return reply(404, {});
      }
    } catch (error) {
      reply(400, { Error: String(error) });
    }
  });
  let file;
  const announce = () => {
    if (!file) return;
    const about = {
      Editor: vscode.env.appName,
      Port: server.address().port,
      Token: token,
      Folders: (vscode.workspace.workspaceFolders || []).map((folder) => folder.uri.fsPath),
    };
    fs.writeFileSync(file, JSON.stringify(about), { mode: 0o600 });
  };
  server.listen(0, '127.0.0.1', () => {
    fs.mkdirSync(directory(), { recursive: true, mode: 0o700 });
    file = path.join(directory(), `${server.address().port}.json`);
    announce();
  });
  context.subscriptions.push(vscode.workspace.onDidChangeWorkspaceFolders(announce), {
    dispose() {
      server.close();
      if (file) fs.rmSync(file, { force: true });
    },
  });
};
