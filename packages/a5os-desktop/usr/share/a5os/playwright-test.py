"""Run a trusted page test with a disposable Chromium Flatpak profile.

Usage: playwright-test.py LIBRARY TEST.py
"""
from pathlib import Path
import os
import runpy
import sys
import tempfile

sys.path.insert(0, sys.argv[1])
from playwright.sync_api import sync_playwright  # noqa: E402


def main(script):
    test = runpy.run_path(script).get('test')
    if not callable(test):
        raise SystemExit('Define test(page) in the supplied Python file.')
    profiles = Path(os.environ['A5OS_PROFILES'])
    with tempfile.TemporaryDirectory(dir=profiles) as profile, sync_playwright() as pw:
        context = pw.chromium.launch_persistent_context(
            profile, executable_path=os.environ['A5OS_CHROMIUM'], chromium_sandbox=True,
            headless=True, viewport={'width': 1600, 'height': 900},
        )
        try:
            test(context.pages[0] if context.pages else context.new_page())
        finally:
            context.close()


if __name__ == '__main__':
    main(sys.argv[2])
