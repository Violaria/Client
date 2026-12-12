"""Check that dependency aliases and target-specific edges cannot bypass client layering."""

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

root = Path(__file__).resolve().parents[1]


class ClientBoundaries(unittest.TestCase):
    def setUp(self):
        area = tempfile.TemporaryDirectory()
        self.addCleanup(area.cleanup)
        self.tree = Path(area.name)
        for name in [
            'Cargo.toml',
            'Cargo.lock',
            'core/Cargo.toml',
            'orchestration/Cargo.toml',
            'cli/Cargo.toml',
            'tools/checkBoundaries.py',
        ]:
            target = self.tree / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(root / name, target)

    def append(self, path, declaration):
        with (self.tree / path).open('a') as file:
            file.write('\n' + declaration + '\n')

    def rejects(self, reason):
        result = subprocess.run(
            [sys.executable, self.tree / 'tools/checkBoundaries.py'], text=True, capture_output=True
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(reason, result.stderr)

    def test_target_alias(self):
        self.append(
            'orchestration/Cargo.toml',
            """[target.'cfg(windows)'.dependencies]
hidden={package="ratatui",version="1"}""",
        )
        self.rejects('Forbidden orchestration dependency: ratatui')

    def test_workspace_alias(self):
        self.append('Cargo.toml', '[workspace.dependencies]\nui={package="eframe",version="1"}')
        self.append('orchestration/Cargo.toml', '[build-dependencies]\nui.workspace=true')
        self.rejects('Forbidden orchestration dependency: eframe')

    def test_core_cannot_call_orchestration(self):
        self.append(
            'core/Cargo.toml',
            '[dev-dependencies]\nreverse={package="ArmillaryClientOrchestration",path="../orchestration"}',
        )
        self.rejects('Forbidden dependency: core -> ArmillaryClientOrchestration')

    def test_transitive_ui(self):
        lock = self.tree / 'Cargo.lock'
        text = lock.read_text()
        start = text.index('dependencies = [', text.index('name = "ArmillaryClientOrchestration"')) + len(
            'dependencies = ['
        )
        lock.write_text(text[:start] + '"intermediate",' + text[start:])
        self.append('Cargo.lock', '[[package]]\nname="intermediate"\nversion="1.0.0"\ndependencies=["crossterm"]')
        self.rejects('Forbidden dependency in ArmillaryClientOrchestration: crossterm')


if __name__ == '__main__':
    unittest.main()
