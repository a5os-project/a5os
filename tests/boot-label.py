"""Check the firmware label helper against synthetic UEFI variables."""
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch
import uuid

helper = runpy.run_path(sys.argv.pop(1))
option, main = helper['option'], helper['main']
PARTITION = uuid.uuid4()


def entry(label, path='\\EFI\\debian\\shimx64.efi', extra=b''):
    # Active GPT hard drive entry, as written by grub-install through efivar.
    node = bytes.fromhex('04012a00 01000000 0008000000000000 0098210000000000')
    file = (path + '\0').encode('utf-16-le')
    tail = (node + PARTITION.bytes_le + b'\x02\x02' + b'\x04\x04'
            + (len(file) + 4).to_bytes(2, 'little') + file + bytes.fromhex('7fff0400'))
    return (bytes.fromhex('07000000 01000000') + len(tail).to_bytes(2, 'little')
            + (label + '\0').encode('utf-16-le') + tail + extra)


class Variable:
    """efivarfs replaces the whole variable with each write."""
    def __init__(self, path):
        self.path = path

    def __enter__(self):
        return self

    def __exit__(self, *_):
        pass

    def write(self, data):
        self.path.write_bytes(data)
        return len(data)


class BootLabel(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.efi, self.esp = self.root / 'efivars', self.root / 'esp'
        self.efi.mkdir()
        loader = self.esp / 'EFI/debian'
        loader.mkdir(parents=True)
        (loader / 'shimx64.efi').touch()
        (loader / 'grub.cfg').write_text('search.fs_uuid 1234-boot root\n')
        self.variable = self.efi / f'Boot0003-{helper["GUID"]}'
        self.variable.write_bytes(entry('debian'))
        (self.efi / f'BootCurrent-{helper["GUID"]}').write_bytes(bytes.fromhex('06000000 0300'))
        self.answers = {'PARTUUID': f'{PARTITION}\n', 'UUID': '1234-boot\n'}
        self.enterContext(patch('subprocess.check_output', side_effect=lambda args, **_: self.answers[args[3]]))
        self.enterContext(patch('builtins.print'))
        # The tests can run in a container, which the helper normally refuses.
        exists = Path.exists
        self.enterContext(patch.object(
            Path, 'exists', lambda path: str(path) != '/run/.containerenv' and exists(path)))
        self.enterContext(patch.dict(main.__globals__, EFI=self.efi, ESP=self.esp))

    def test_only_the_label_changes(self):
        self.assertEqual(option(entry('debian'), PARTITION, 'debian', 'A5OS'), entry('A5OS'))
        self.assertEqual(option(entry('A5OS'), PARTITION, 'A5OS', 'debian'), entry('debian'))
        self.assertIsNone(option(entry('debian'), uuid.uuid4(), 'debian', 'A5OS'))
        for data in (entry('A5OS'), entry('debian')[:-2], entry('debian', extra=b'extra'),
                     entry('debian', '\\EFI\\ubuntu\\shimx64.efi'), entry('debian', '\\EFI\\debian\\grubx64.efi')):
            self.assertIsNone(option(data, PARTITION, 'debian', 'A5OS'))

    def test_plan_apply_and_restore(self):
        main('plan')
        self.assertEqual(self.variable.read_bytes(), entry('debian'))
        opened = Path.open

        def efivarfs(path, mode='r', *args, **kwargs):
            return Variable(path) if mode == 'r+b' else opened(path, mode, *args, **kwargs)

        with patch.object(Path, 'open', efivarfs):
            for _ in range(2):
                main('apply')
                self.assertEqual(self.variable.read_bytes(), entry('A5OS'))
            main('restore')
        self.assertEqual(self.variable.read_bytes(), entry('debian'))

    def test_other_installations_are_left_alone(self):
        for change in ({'UUID': 'another-boot\n'}, {'PARTUUID': f'{uuid.uuid4()}\n'}, {'PARTUUID': '\n'}):
            with self.subTest(change=change), patch.dict(self.answers, change):
                main('apply')
                self.assertEqual(self.variable.read_bytes(), entry('debian'))
        for path in (self.esp / 'EFI/debian/grub.cfg', self.esp / 'EFI/debian/shimx64.efi',
                     self.efi / f'BootCurrent-{helper["GUID"]}'):
            path.unlink()
            main('apply')
            self.assertEqual(self.variable.read_bytes(), entry('debian'))


if __name__ == '__main__':
    unittest.main()
