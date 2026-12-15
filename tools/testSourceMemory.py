#!/usr/bin/env python3
"""Real CLI/HTTP memory federation and optional offline browser acceptance.
All archives, Sessions, model requests and files belong to temporary Hosts.
"""

import argparse, hashlib, http.server, json, os, socket, subprocess, tempfile, threading, time, urllib.request, uuid
from pathlib import Path
import serverKey

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--serverBinary', type=Path, required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--browser', action='store_true')
a = p.parse_args()
a.evidence.mkdir(parents=True, exist_ok=True)
loopback = urllib.request.build_opener(urllib.request.ProxyHandler({}))
requests = []


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append(body)
        stream = (
            'data: '
            + json.dumps(
                {'choices': [{'index': 0, 'delta': {'content': 'Observation accepted.'}, 'finish_reason': 'stop'}]}
            )
            + '\n\ndata: [DONE]\n\n'
        )
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        self.wfile.write(stream.encode())


model = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=model.serve_forever, daemon=True).start()
try:
    with tempfile.TemporaryDirectory(prefix='memory-hosts-', dir=a.evidence) as directory:
        root = Path(directory)
        work = root / 'work'
        work.mkdir()
        source_data = root / 'source/data'
        target_data = root / 'server-data'
        with serverKey.isolated(a.serverBinary.resolve(), root / 'source', Workspaces={'work': str(work)}) as (
            source_url,
            source_key,
        ):
            with socket.socket() as sock:
                sock.bind(('127.0.0.1', 0))
                port = sock.getsockname()[1]
            url = f'http://127.0.0.1:{port}'
            token = root / 'token'
            config = root / 'server.json'
            config.write_text(
                json.dumps(
                    {
                        'Bind': f'127.0.0.1:{port}',
                        'AllowLan': False,
                        'DataDir': str(target_data),
                        'BrowserKeyFile': str(root / 'browser.key'),
                        'AllowedOrigins': [],
                        'WebDirectory': str(ROOT / 'dist/web'),
                        'Workspaces': {'work': str(work)},
                    }
                )
            )
            config.chmod(0o600)
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'config'),
                'XDG_STATE_HOME': str(root / 'state'),
                'NO_PROXY': '127.0.0.1,localhost',
                'no_proxy': '127.0.0.1,localhost',
            }
            log = (root / 'server.log').open('w')
            serverKey.issue(a.serverBinary.resolve(), config, token)
            server = subprocess.Popen(
                [str(a.serverBinary.resolve()), 'serve', '--config', str(config)], stdout=log, stderr=log
            )
            try:
                for _ in range(200):
                    if server.poll() is not None:
                        raise AssertionError((root / 'server.log').read_text())
                    try:
                        ready = urllib.request.Request(
                            url + '/Api/V3/Health',
                            headers={'Authorization': 'Bearer ' + token.read_text(), 'Armillary-Protocol': '3.0'},
                        )
                        loopback.open(ready, timeout=1)
                        break
                    except Exception:
                        time.sleep(0.05)
                else:
                    raise AssertionError('Temporary Host did not become ready')

                def api(path, body=None, extra=None):
                    headers = {
                        'Authorization': 'Bearer ' + token.read_text(),
                        'Armillary-Protocol': '3.0',
                        **(extra or {}),
                    }
                    if body is not None:
                        headers['Content-Type'] = 'application/json'
                    request = urllib.request.Request(
                        url + path,
                        data=None if body is None else json.dumps(body, ensure_ascii=False).encode(),
                        headers=headers,
                    )
                    with loopback.open(request, timeout=20) as response:
                        return json.load(response)

                def cli(mode, *args):
                    destination = (
                        ['--server', source_url, '--key-file', str(source_key)]
                        if mode == 'local'
                        else ['--server', url, '--key-file', str(token)]
                    )
                    result = subprocess.run(
                        [str(a.binary.resolve()), *destination, '--json', *args],
                        env=env,
                        capture_output=True,
                        text=True,
                        timeout=90,
                    )
                    assert result.returncode == 0, (result.stdout, result.stderr)
                    return json.loads(result.stdout)

                def file(name, value):
                    path = root / (name + '.json')
                    path.write_text(json.dumps(value, ensure_ascii=False))
                    return str(path)

                def call(mode, operation, body):
                    return cli(mode, 'memory', 'call', operation, '--file', file('request', body))

                def publish(kind, body):
                    return api(
                        '/Api/V3/Config/' + kind[0].upper() + kind[1:], body, {'If-Match': str(body['revision'] - 1)}
                    )

                cli('local', 'session', 'list')
                left = (source_data / 'host-id').read_text()
                right = api('/Api/V3/Meta')['ServerInstanceId']

                def archive(authority, id='archive'):
                    return {
                        'id': id,
                        'revision': 1,
                        'identity': {'authority': authority, 'spaceId': id},
                        'scope': {'kind': 'project', 'key': 'acceptance'},
                        'workspaceIds': ['work'],
                        'maxSourceBytes': 8192,
                        'maxTotalBytes': 1048576,
                        'maxVersions': 1000,
                    }

                cli('local', 'config', 'publish', 'memoryArchives', '--file', file('source-archive', archive(left)))
                publish('memoryArchives', archive(right))
                publish('memoryArchives', archive(right, 'browser'))
                access = {'archive': {'id': 'archive', 'revision': 1}, 'workspaceId': 'work'}
                identity_left = call('local', 'federation/identity', access)
                identity_right = call('remote', 'federation/identity', access)
                note = work / 'original.txt'
                note.write_text('Original bilateral observation: port 63187. 原文。 Memoria integra.')
                cli(
                    'local',
                    'memory',
                    'import',
                    '--archive',
                    'archive',
                    '--workspace',
                    'work',
                    '--source',
                    'note',
                    '--key',
                    'seed',
                    '--file',
                    str(note),
                )

                def grants(mode, source_id, key, session=None):
                    grant = {
                        'operationId': 'receive-' + key,
                        'kind': 'receive',
                        'peer': identity_left,
                        'sourceSpace': archive(left)['identity'],
                        'destinationSpace': archive(right)['identity'],
                        'mode': mode,
                        'sourceIds': [source_id],
                        'maxBytes': 4096,
                        'expiresAtUnixMs': int(time.time() * 1000) + 3600000,
                        'leaseSeconds': 120,
                        'disconnect': 'error' if mode == 'transient' else 'retain',
                    }
                    if session:
                        grant.update(sessionId=session, submissionKey=key)
                    receive = call('remote', 'federation/grants/create', {**access, 'grant': grant})
                    grant.update(
                        operationId='export-' + key,
                        kind='export',
                        peer=identity_right,
                        destinationGrantId=receive['id'],
                    )
                    export = call('local', 'federation/grants/create', {**access, 'grant': grant})
                    return receive, export

                receive, export = grants('durable', 'note', 'copy')

                def relay(export, key, run=None):
                    args = [
                        'memory',
                        'relay',
                        '--from-server',
                        source_url,
                        '--from-token-file',
                        str(source_key),
                        '--from-archive',
                        'archive',
                        '--from-workspace',
                        'work',
                        '--archive',
                        'archive',
                        '--workspace',
                        'work',
                        '--grant',
                        export['id'],
                        '--key',
                        key,
                    ]
                    if run:
                        args += ['--run-file', file('run-request', run), '--detach']
                    return cli('remote', *args)

                copied = relay(export, 'copy-once')
                assert copied == relay(export, 'copy-once')
                read = call('remote', 'sources/read', {**access, 'source': copied['items'][0]['source']})
                assert read['document']['content'] == note.read_text()
                cli(
                    'local',
                    'memory',
                    'delete',
                    '--archive',
                    'archive',
                    '--workspace',
                    'work',
                    '--source',
                    'note',
                    '--expected',
                    '1',
                    '--key',
                    'delete-source',
                )
                deleted = relay(export, 'withdraw-source')
                assert deleted['items'][0]['state'] == 'deleted'
                assert 'document' not in call(
                    'remote', 'sources/read', {**access, 'source': copied['items'][0]['source']}
                )
                publish(
                    'instances',
                    {
                        'id': 'local-model',
                        'revision': 1,
                        'driver': 'vLLM',
                        'endpoint': f'http://127.0.0.1:{model.server_port}',
                        'resourceGroup': 'fixture',
                        'maxConcurrency': 1,
                        'parameters': {'contextMeter': 'utf8Estimate'},
                    },
                )
                publish(
                    'bindings',
                    {
                        'id': 'brain',
                        'revision': 1,
                        'instance': {'id': 'local-model', 'revision': 1},
                        'providerModel': 'fixture',
                        'contextTokens': 32768,
                        'maxOutputTokens': 256,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                publish(
                    'recipes',
                    {
                        'id': 'contribution',
                        'revision': 1,
                        'modelBinding': {'id': 'brain', 'revision': 1},
                        'prompts': {'system': {'mode': 'none'}, 'sourceMemory': {'mode': 'none'}},
                        'permissions': {'allowedTools': [], 'requireApproval': []},
                        'budget': {'maxTurns': 2, 'maxOutputTokens': 1024, 'timeoutSeconds': 30},
                        'sourceMemory': {
                            'bindings': {},
                            'contributions': {'maxBytes': 4096, 'maxSources': 4, 'onUnavailable': 'error'},
                            'context': {
                                'maxBytes': 8192,
                                'historyMode': 'full',
                                'keepRecentRounds': 1,
                                'preserveInitialUser': True,
                                'pinnedMessageIds': [],
                            },
                        },
                    },
                )
                session = api('/Api/V3/Sessions', {'Recipe': {'Id': 'contribution'}, 'WorkspaceId': 'work'})['id']
                transient = 'Transient-only original: 782419. Never archive this incoming text.'
                note.write_text(transient)
                cli(
                    'local',
                    'memory',
                    'import',
                    '--archive',
                    'archive',
                    '--workspace',
                    'work',
                    '--source',
                    'temporary',
                    '--key',
                    'transient-seed',
                    '--file',
                    str(note),
                )
                _, temporary = grants('transient', 'temporary', 'approved-run', session)
                run = relay(temporary, 'transient-packet', {'input': 'Use the explicitly supplied observation.'})
                for _ in range(200):
                    snapshot = api('/Api/V3/Sessions/' + session)
                    if snapshot['Runs'][-1]['State'] in ['Completed', 'Failed', 'Interrupted']:
                        break
                    time.sleep(0.05)
                assert snapshot['Runs'][-1]['State'] == 'Completed', snapshot['Runs']
                assert len(requests) == 1 and transient in json.dumps(requests[0], ensure_ascii=False)
                assert transient not in json.dumps(snapshot, ensure_ascii=False)
                assert snapshot['SourceMemoryContext']['Contributions'][0]['GrantId']
                target_sources = call('remote', 'sources/list', {**access, 'page': {'limit': 100}})
                assert all(s['source']['sourceId'] != 'temporary' for s in target_sources['items'])
                if a.browser:
                    subprocess.run(
                        ['node', '--experimental-strip-types', str(ROOT / 'tools/testSourceMemoryBrowser.mjs')],
                        env={
                            **env,
                            'MEMORY_TEST_URL': url,
                            'MEMORY_TEST_TOKEN': str(token),
                            'MEMORY_TEST_SESSION': session,
                            'MEMORY_TEST_EVIDENCE': str(a.evidence.resolve()),
                        },
                        check=True,
                    )
                report = {
                    'durableCliRelay': True,
                    'identicalReceiptRetry': True,
                    'sourceDeletionPropagated': True,
                    'transientRunRelay': True,
                    'realModelRequestProjection': True,
                    'noIncomingOriginalInSnapshot': True,
                    'noTransientArchiveSource': True,
                    'protocolVersion': '3.0',
                    'cliSha256': hashlib.sha256(a.binary.read_bytes()).hexdigest(),
                    'serverSha256': hashlib.sha256(a.serverBinary.read_bytes()).hexdigest(),
                }
                (a.evidence / 'source-memory-cli-http.json').write_text(json.dumps(report, indent=2) + '\n')
                print(json.dumps(report))
            finally:
                server.terminate()
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
                log.close()
finally:
    model.shutdown()
    model.server_close()
