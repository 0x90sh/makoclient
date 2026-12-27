#!/usr/bin/env python3
"""Checks tools/package-launcher-slint.py with fake binaries: file names, the installed file set and the AppDir layout.

The NSIS installer is compiled when makensis is installed (the test is skipped otherwise); it is not run.
"""
import importlib.util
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
from unittest import mock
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

    def test_dev_linux_image_has_its_own_name_and_desktop_entry(self):
        launcher = self.fake('launcher', b'\x7fELF launcher')
        client = self.fake('client', b'\x7fELF client')
        copy = self.dir / 'desktop-copy'
        tool = self.dir / 'appimagetool'
        tool.write_text(f'#!/bin/sh\ncp "$2/mako-launcher.desktop" "{copy}"\ncp "$2/AppRun" "$3"\n')
        tool.chmod(0o755)
        run('linux', '--launcher', launcher, '--client', client, '--arch', 'x86_64', '--appimagetool', tool,
            '--dev', '--out', self.dir / 'out')
        self.assertTrue((self.dir / 'out' / f'MakoClient-Dev-{VERSION}-linux-x86_64.AppImage').is_file())
        self.assertFalse((self.dir / 'out' / f'MakoClient-{VERSION}-linux-x86_64.AppImage').exists())
        lines = copy.read_text().splitlines()
        self.assertIn('Name=Mako Launcher Dev', lines)
        self.assertIn('Exec=mako-launcher', lines)

    def test_dev_refuses_release(self):
        launcher = self.fake('launcher', b'\x7fELF launcher')
        client = self.fake('client', b'\x7fELF client')
        for command in ('windows', 'linux'):
            with self.assertRaises(subprocess.CalledProcessError) as raised:
                run(command, '--launcher', launcher, '--client', client, '--dev', '--release',
                    '--out', self.dir / 'out')
            self.assertIn('never published', raised.exception.stderr)

    @unittest.skipUnless(shutil.which('makensis'), 'makensis is not installed')
    def test_dev_windows_installer_and_zip_have_dev_names(self):
        launcher = self.fake('launcher.exe', b'MZ launcher')
        client = self.fake('client.exe', b'MZ client')
        run('windows', '--launcher', launcher, '--client', client, '--arch', 'x64', '--dev',
            '--out', self.dir / 'out')
        name = f'MakoClient-Dev-{VERSION}-windows-x64'
        self.assertGreater((self.dir / 'out' / f'{name}-setup.exe').stat().st_size, 10_000)
        self.assertTrue((self.dir / 'out' / f'{name}.zip').is_file())

    def test_dev_installer_never_touches_the_normal_install(self):
        script = (ROOT / 'crates/mako-launcher-slint/packaging/windows/installer.nsi').read_text()
        self.assertIn('!ifndef DEV\n; Removes the per-user', script)
        self.assertIn('!ifndef DEV\n  Call RemoveOldInstall\n!endif', script)
        self.assertEqual(script.count('taskkill'), 2)
        self.assertIn('!ifndef DEV\n  ${If} $UpdateMode = 1\n    nsExec::Exec \'taskkill', script)
        self.assertIn('!ifndef DEV\n  nsExec::Exec \'taskkill', script)

    def test_only_signing_sees_the_signing_key(self):
        spec = importlib.util.spec_from_file_location('package_launcher_slint', TOOL)
        tool = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(tool)
        artifact = self.fake('setup.exe', b'MZ')
        self.fake('setup.exe.sig', b'signature')
        variables = {'TAURI_SIGNING_PRIVATE_KEY': 'made-up', 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD': 'made-up'}
        with mock.patch.dict(os.environ, variables), mock.patch.object(tool.subprocess, 'run') as started:
            tool.run(['cargo', 'build'], cwd=ROOT)
            build = started.call_args.kwargs['env']
            tool.sign(artifact, VERSION)
            sign = started.call_args.kwargs['env']
        self.assertFalse([name for name in build if name.startswith('TAURI_SIGNING')])
        self.assertEqual(build.get('PATH'), os.environ.get('PATH'))
        self.assertEqual({name: sign[name] for name in variables}, variables)

    def test_nsis_script_keeps_the_handover_contract(self):
        script = (ROOT / 'crates/mako-launcher-slint/packaging/windows/installer.nsi').read_text()
        for needle in ('InstallDir "$LOCALAPPDATA\\${PRODUCT}"', 'RequestExecutionLevel user',
                       'Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${PRODUCT}',
                       'WriteUninstaller "$INSTDIR\\uninstall.exe"', '"/P"', '"/UPDATE"', '"/R"', '"/ARGS"'):
            self.assertIn(needle, script)
        self.assertRegex(script, re.compile(r'!define PRODUCT "Mako Launcher"'))


if __name__ == '__main__':
    unittest.main()
