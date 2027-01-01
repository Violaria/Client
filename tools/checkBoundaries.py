#!/usr/bin/env python3
from pathlib import Path
import hashlib
import json
import re
import tomllib

root = Path(__file__).resolve().parents[1]
Allowed = {
    'ArmillaryClientCore',
    'ArmillaryCli',
    'ArmillaryHid',
    'ArmillaryClientOrchestration',
    'ArmillaryProtocol',
    'ArmillaryKernel',
}
Workspace = tomllib.loads((root / 'Cargo.toml').read_text())['workspace']
Ui = {
    'ArmillaryCli',
    'ratatui',
    'crossterm',
    'clap',
    'qmetaobject',
    'cxx-qt',
    'qt_core',
    'qt_widgets',
    'slint',
    'iced',
    'gtk',
    'gtk4',
    'egui',
    'eframe',
    'winit',
    'fltk',
    'tauri',
    'tui',
    'termion',
}
Shared = {'ArmillaryClientCore', 'ArmillaryClientOrchestration'}
Libraries = {'ArmillaryClientCore', 'ArmillaryProtocol', 'serde', 'serde_json', 'tokio', 'uuid', 'tempfile'}
for Member in Workspace['members']:
    Manifest = tomllib.loads((root / Member / 'Cargo.toml').read_text())
    Forbidden = Ui | {'ArmillaryClientOrchestration'} if Member == 'core' else set()
    for Table in [Manifest, *Manifest.get('target', {}).values()]:
        for Kind in ['dependencies', 'build-dependencies', 'dev-dependencies']:
            for Key, Spec in Table.get(Kind, {}).items():
                Base = root / Member
                if isinstance(Spec, dict) and Spec.get('workspace'):
                    Base = root
                    Spec = Workspace['dependencies'][Key]
                Name = Spec.get('package', Key) if isinstance(Spec, dict) else Key
                if Member == 'orchestration' and Name not in Libraries:
                    raise SystemExit(f'Forbidden orchestration dependency: {Name}')
                if Name in Forbidden or (Name.startswith('Armillar') and Name not in Allowed):
                    raise SystemExit(f'Forbidden dependency: {Member} -> {Name}')
                if isinstance(Spec, dict) and 'path' in Spec:
                    if not (Base / Spec['path']).resolve().is_relative_to(root):
                        raise SystemExit(f'External source path: {Name}')
Graph = {}
for Package in tomllib.loads((root / 'Cargo.lock').read_text())['package']:
    Name = Package['name']
    Graph.setdefault(Name, set()).update(Dep.split()[0] for Dep in Package.get('dependencies', []))
    if Name.startswith('Armillar') and Name not in Allowed:
        raise SystemExit(f'Forbidden client dependency: {Name}')
for Library in Shared:
    Seen = set()
    Pending = [Library]
    while Pending:
        Name = Pending.pop()
        if Name in Seen:
            continue
        Seen.add(Name)
        if Name in Ui or (Library == 'ArmillaryClientCore' and Name == 'ArmillaryClientOrchestration'):
            raise SystemExit(f'Forbidden dependency in {Library}: {Name}')
        Pending.extend(Graph[Name])
for directory in ['cli/src', 'core/src', 'orchestration/src', 'web/src']:
    for path in (root / directory).rglob('*'):
        if path.is_file() and path.suffix in {'.rs', '.ts', '.tsx', '.js'}:
            text = path.read_text()
            if '../Server' in text or '/crates/core' in text:
                raise SystemExit(f'Server source dependency: {path}')
for package in (root / 'vendor').iterdir():
    provenance = json.loads((package / 'provenance.json').read_text())
    actual = {
        str(p.relative_to(package)) for p in package.rglob('*') if p.is_file() and p != package / 'provenance.json'
    }
    expected = set(provenance['files'])
    if actual != expected:
        raise SystemExit(f'Unexpected artifact files: {package.name}')
    for name, expected in provenance['files'].items():
        if hashlib.sha256((package / name).read_bytes()).hexdigest() != expected:
            raise SystemExit(f'Protocol artifact drift: {package.name}/{name}')
revisions = {
    json.loads(p.read_text())['revision'] for p in (root / 'vendor').glob('armillaryProtocol*/provenance.json')
}
if len(revisions) != 1:
    raise SystemExit('Rust and JavaScript Protocol revisions disagree')
kernel = json.loads((root / 'vendor/armillaryKernel/provenance.json').read_text())
if kernel['protocolRevision'] not in revisions:
    raise SystemExit('Kernel and Client Protocol revisions differ')
for Directory in ['cli/src', 'core/src', 'orchestration/src']:
    for PathName in (root / Directory).rglob('*.rs'):
        if any(
            Name in PathName.read_text()
            for Name in [
                'ArmillaryServerCore::',
                'ArmillaryServerPorts::',
                'ArmillaryHost::',
                'ArmillaryStore::',
                'ArmillaryDrivers::',
                'ArmillaryCore::',
            ]
        ):
            raise SystemExit(f'Client bypasses the application port: {PathName}')
for path in [*(root / 'cli/src').rglob('*.rs'), *(root / 'orchestration/src').rglob('*.rs')]:
    if path.name.endswith('Tests.rs'):
        continue
    product = path.read_text().split('#[cfg(test)]')[0]
    if re.search(r'\b(?:std::os::|process::(?:\{[^}]*\b)?Command\b|tokio::signal::unix)', product):
        raise SystemExit(f'Interface or orchestration bypasses the Client Core platform adapter: {path}')
print('Client boundaries and Protocol/Kernel provenance passed.')

for path in [root / 'web/src/app/App.tsx', *(root / 'web/src/features').rglob('*.tsx')]:
    if '.request(' in path.read_text() or 'fetch(' in path.read_text():
        raise SystemExit(f'View bypasses its controller: {path}')
for path in [root / 'cli/src/main.rs', root / 'web/src/main.tsx']:
    if len(path.read_text().splitlines()) > 25:
        raise SystemExit(f'Entrypoint contains application behavior: {path}')
for name in ['Editor.rs', 'Keys.rs', 'Store.rs', 'View.rs']:
    path = root / 'cli/src/Terminal' / name
    product = path.read_text().split('#[cfg(test)]')[0]
    if '.request(' in product or 'Ports::' in product:
        raise SystemExit(f'Terminal view/input bypasses its controller: {path}')
