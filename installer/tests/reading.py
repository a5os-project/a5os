"""Read the text on a guest's screen."""
from pathlib import Path
import subprocess
import tempfile
import time

from PIL import Image, ImageOps


def recognize(path, mode):
    return subprocess.run(['tesseract', path, 'stdout', '--psm', mode],
                          capture_output=True, text=True, timeout=40).stdout


def read_screen(path):
    """Recognize text as it is, then dim text such as an empty password field."""
    with tempfile.TemporaryDirectory() as temp, Image.open(path) as image:
        large = image.convert('L').resize((image.width * 2, image.height * 2), Image.Resampling.LANCZOS)
        copy = Path(temp) / 'large.png'
        ImageOps.invert(large).point(lambda level: 0 if level < 130 else 255).save(copy)
        return recognize(path, '6') + '\n' + recognize(copy, '12')


def readable(vm_class):
    """Give the shared VM driver this reader."""
    class Guest(vm_class):
        extra = ()

        def __init__(self, *args, **options):
            start = subprocess.Popen

            def popen(command, **settings):
                # The plain firmware cannot write to protected flash and would
                # forget its variables. This build has Secure Boot off as well.
                command = [part.replace('/OVMF_CODE_4M.fd', '/OVMF_CODE_4M.secboot.fd') for part in command]
                return start([*command, *self.extra], **settings)
            subprocess.Popen = popen
            try:
                super().__init__(*args, **options)
            finally:
                subprocess.Popen = start

        def text(self):
            return read_screen(self.shot())

        def __exit__(self, *problem):
            super().__exit__(*problem)
            # The guest is gone. Python would complain about its pipe much later.
            try:
                self.p.stdin.close()
            except BrokenPipeError:
                pass

        def shut_down(self):
            """Stop cleanly. A signed-in desktop may ask first or ignore the button."""
            if self.ser:
                self.ser.sendall(b'systemctl poweroff\n')
            else:
                self.qmp('system_powerdown')
                time.sleep(3)
                try:
                    self.key('ret')
                except (BrokenPipeError, RuntimeError):
                    pass  # It stopped without asking.
            try:
                self.p.wait(timeout=60)
            except subprocess.TimeoutExpired:
                if self.ser:
                    raise
                # Nothing after this depends on a clean stop.
                self.qmp('quit')
                self.p.wait(timeout=20)
    return Guest
