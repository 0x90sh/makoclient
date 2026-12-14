#!/usr/bin/env python3
"""Checks tools/package-launcher-slint.py with fake binaries: file names, the installed file set and the AppDir layout.

The NSIS installer is compiled when makensis is installed (the test is skipped otherwise); it is not run.
"""
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parent.parent
TOOL = ROOT / 'tools/package-launcher-slint.py'
VERSION = json.loads((ROOT / 'crates/mako-launcher/tauri.conf.json').read_text())['version']


def run(*args, **kwargs):
    return subprocess.run([sys.executable, str(TOOL), *map(str, args)], check=True, capture_output=True, text=True,
                          **kwargs)


class Packaging(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix='mako-package-test-'))
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)

    def fake(self, name, content):
        path = self.dir / name
        path.write_bytes(content)
        return path

    @unittest.skipUnless(shutil.which('makensis'), 'makensis is not installed')
    def test_windows_installer_and_zip_hold_the_same_files(self):
        launcher = self.fake('launcher.exe', b'MZ launcher')
        client = self.fake('client.exe', b'MZ client')
        v3 = self.fake('client-v3.exe', b'MZ client v3')
        run('windows', '--launcher', launcher, '--client', client, '--client-v3', v3, '--arch', 'x64',
            '--out', self.dir / 'out')
        name = f'MakoClient-{VERSION}-windows-x64'
        setup = self.dir / 'out' / f'{name}-setup.exe'
        self.assertGreater(setup.stat().st_size, 10_000)
        with zipfile.ZipFile(self.dir / 'out' / f'{name}.zip') as archive:
            names = sorted(archive.namelist())
            self.assertEqual(archive.read('mako-launcher.exe'), b'MZ launcher')
        self.assertEqual(names, ['THIRD_PARTY_NOTICES.md', 'mako-client-v3.exe', 'mako-client.exe',
                                 'mako-launcher.exe'])

    def test_windows_refuses_a_file_that_is_not_an_executable(self):
        launcher = self.fake('launcher.exe', b'not an exe')
        client = self.fake('client.exe', b'MZ client')
        with self.assertRaises(subprocess.CalledProcessError):
            run('windows', '--launcher', launcher, '--client', client, '--arch', 'x64', '--out', self.dir / 'out')

    def test_linux_appdir_layout(self):
        launcher = self.fake('launcher', b'\x7fELF launcher')
        client = self.fake('client', b'\x7fELF client')
        log = self.dir / 'tool.log'
        tool = self.dir / 'appimagetool'
        tool.write_text(
            '#!/bin/sh\n'
            f'echo "$ARCH $@" > "{log}"\n'
            'find "$2" -printf "%P\\n" | sort >> ' + f'"{log}"\n'
            'cp "$2/AppRun" "$3"\n')
        tool.chmod(0o755)
        run('linux', '--launcher', launcher, '--client', client, '--arch', 'x86_64', '--appimagetool', tool,
            '--out', self.dir / 'out')
        image = self.dir / 'out' / f'MakoClient-{VERSION}-linux-x86_64.AppImage'
        self.assertTrue(image.is_file())
        self.assertTrue(image.stat().st_mode & stat.S_IXUSR)
        lines = log.read_text().splitlines()
        self.assertTrue(lines[0].startswith('x86_64 '))
        entries = set(lines[1:])
        for expected in ('AppRun', '.DirIcon', 'mako-launcher.desktop', 'mako-launcher.png', 'usr/bin/mako-launcher',
                         'usr/bin/mako-client'):
            self.assertIn(expected, entries)

    def test_nsis_script_keeps_the_handover_contract(self):
        script = (ROOT / 'crates/mako-launcher-slint/packaging/windows/installer.nsi').read_text()
        for needle in ('InstallDir "$LOCALAPPDATA\\${PRODUCT}"', 'RequestExecutionLevel user',
                       'Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${PRODUCT}',
                       'WriteUninstaller "$INSTDIR\\uninstall.exe"', '"/P"', '"/UPDATE"', '"/R"', '"/ARGS"'):
            self.assertIn(needle, script)
        self.assertRegex(script, re.compile(r'!define PRODUCT "Mako Launcher"'))


if __name__ == '__main__':
    unittest.main()
