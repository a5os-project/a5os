#!/usr/bin/python3 -I
"""Check disk.py on small images. No virtual machine and no real disk."""
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import unittest

disk = runpy.run_path(str(Path(__file__).with_name('disk.py')))
MIB = 1 << 20
TABLE = ('label: gpt\nunit: sectors\n'
         'start=2048, size=81920, type=U, name=esp\nstart=83968, size=81920, type=L, name=ubuntu\n')
ROOT = 83968 * 512


def run(*args, **kwargs):
    subprocess.run(args, check=True, capture_output=True, **kwargs)


class Untouched(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.image = self.dir / 'disk.raw'
        with self.image.open('wb') as stream:
            stream.truncate(160 * MIB)
        run('sfdisk', self.image, input=TABLE.encode())
        esp = f'{self.image}@@{MIB}'
        run('mformat', '-i', esp, '-T', '81920', '-F', '::')
        run('mmd', '-i', esp, '::/EFI', '::/EFI/ubuntu', '::/EFI/BOOT')
        for name in ('ubuntu/grubx64.efi', 'BOOT/BOOTX64.EFI'):
            self.put(name, 'old ' + name)
        files = self.dir / 'files'
        files.mkdir()
        (files / 'home').write_text('user data')
        run('mkfs.ext4', '-q', '-F', '-E', f'offset={ROOT}', '-d', files, self.image, '40M')
        self.before = disk['snapshot'](self.image)

    def put(self, name, text):
        source = self.dir / 'payload'
        source.write_text(text)
        run('mcopy', '-o', '-i', f'{self.image}@@{MIB}', source, f'::/EFI/{name}')

    def install(self, start=165888, size=81920):
        run('sfdisk', '--append', '--no-reread', self.image, input=f'start={start}, size={size}, type=L\n'.encode())

    def problems(self):
        return disk['changes'](self.before, disk['snapshot'](self.image))

    def test_an_installation_in_free_space_is_accepted(self):
        self.assertEqual(self.problems(), [])
        self.install()
        with self.image.open('r+b') as stream:
            stream.seek(165888 * 512)
            stream.write(b'new system' * 4096)
        run('mmd', '-i', f'{self.image}@@{MIB}', '::/EFI/debian')
        self.put('debian/grubx64.efi', 'new loader')
        self.assertEqual(self.problems(), [])

    def test_a_copied_image_with_other_holes_is_the_same_content(self):
        for sparse in ('never', 'always'):
            copy = self.dir / f'copy-{sparse}'
            run('cp', f'--sparse={sparse}', self.image, copy)
            self.assertEqual(disk['changes'](self.before, disk['snapshot'](copy)), [])

    def test_one_changed_byte_in_the_old_system_is_found(self):
        for offset in (ROOT, ROOT + 20 * MIB + 123, ROOT + 40 * MIB - 1):
            with self.image.open('r+b') as stream:
                stream.seek(offset)
                original = stream.read(1)
                stream.seek(offset)
                stream.write(bytes([original[0] ^ 1]))
            self.assertEqual(self.problems(), ['Partition 2 has a different content'])
            with self.image.open('r+b') as stream:
                stream.seek(offset)
                stream.write(original)
        self.assertEqual(self.problems(), [])

    def test_other_boot_files_are_protected(self):
        self.put('BOOT/BOOTX64.EFI', 'replaced')
        self.put('ubuntu/extra.cfg', 'added')
        run('mdel', '-i', f'{self.image}@@{MIB}', '::/EFI/ubuntu/grubx64.efi')
        self.assertEqual([p.split()[3] for p in self.problems()],
                         ['EFI/BOOT/BOOTX64.EFI', 'EFI/ubuntu/extra.cfg', 'EFI/ubuntu/grubx64.efi'])

    def test_partition_table_changes_are_found(self):
        original = self.dir / 'original'
        shutil.copyfile(self.image, original)
        for args, expected in (
                (('--part-uuid', '2', '11111111-2222-3333-4444-555555555555'), 'is gone'),
                (('--part-label', '2', 'other'), 'different name'),
                (('--part-type', '2', ESP_TYPE), 'different type'),
                (('--disk-id', '99999999-2222-3333-4444-555555555555'), 'disk identifier')):
            shutil.copyfile(original, self.image)
            run('sfdisk', '--no-reread', args[0], self.image, *args[1:])
            self.assertTrue(any(expected in p for p in self.problems()), args)

    def test_a_shrunk_partition_and_an_overlap_are_found(self):
        after = disk['snapshot'](self.image)
        after['partitions'][1]['size'] -= MIB
        after['partitions'].append({**after['partitions'][1], 'uuid': 'new', 'number': 3,
                                    'start': ROOT + 30 * MIB, 'size': 20 * MIB})
        found = disk['changes'](self.before, after)
        self.assertIn('Partition 2 has a different size', found)
        self.assertIn('New partition 3 overlaps partition 2', found)


ESP_TYPE = '0FC63DAF-8483-4772-8E79-3D69D8477DE5'.replace('0FC63DAF', '0FC63DAE')

if __name__ == '__main__':
    unittest.main()
