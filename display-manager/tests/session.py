"""Check the real installed Shell interfaces without starting a session."""
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch

session = runpy.run_path("packaging/session")


class SessionTest(unittest.TestCase):
    def test_native_lock_integration(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            session["prepare"](directory)
            dialog = (directory / "ui/unlockDialog.js").read_text()
            self.assertIn("new PamPrompt(null, AuthPrompt.AuthPromptMode.UNLOCK_ONLY)", dialog)
            self.assertNotIn("new Gdm.Client()", dialog)
            self.assertNotIn("new Clock()", dialog)
            self.assertNotIn("this._showClock(", dialog)
            self.assertNotIn("new SwipeTracker.SwipeTracker", dialog)
            self.assertIn("new Background.BackgroundManager", dialog)
            self.assertNotIn("new Shell.BlurEffect", dialog)
            self.assertIn("this._otherUserButton.visible = false;", dialog)
            self.assertIn("const allowSwitch = false;", (directory / "misc/systemActions.js").read_text())
            self.assertNotIn("org.gnome.DisplayManager", (directory / "misc/loginManager.js").read_text())

    def test_wallpaper_sizes(self):
        imports = "import Gio from 'gi://Gio';\nimport GDesktopEnums from 'gi://GDesktopEnums';\n"
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / "wallpaper.js"
            script.write_text(imports + Path("packaging/wallpaper.js").read_text() +
                              Path("tests/wallpaper.js").read_text())
            subprocess.run(["/usr/bin/gjs", "-m", script], check=True, env={"HOME": tmp})

    def test_verifier(self):
        module = Path("packaging/unlock.js").read_text()
        verifier = module[module.index("const serviceName"):module.index("export const PamPrompt")]
        mock = """
class EventEmitter {
    emit(name, args) {
        if (name === 'ask-question') {
            assert(args.secret);
            this.reply = args.answerHandler;
        }
    }
}
"""
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / "verifier.js"
            script.write_text(mock + verifier + Path("tests/verifier.js").read_text())
            subprocess.run(["/usr/bin/gjs", "-m", script], check=True, env={"HOME": tmp})

    def test_check_does_not_start_a_session(self):
        subprocess.run(["packaging/session", "--check"], check=True, env={})

    def test_unreviewed_overlay_is_rejected(self):
        with patch.dict(session["REVIEWED"], {"overlays": {}}):
            with self.assertRaises(SystemExit):
                session["overlays"]()

    def test_unknown_shell_is_rejected(self):
        with patch("subprocess.check_output", return_value=b"changed"):
            with self.assertRaises(SystemExit):
                session["source"]("ui/unlockDialog.js")


if __name__ == "__main__":
    unittest.main()
