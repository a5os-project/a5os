"""Check the real installed Shell interfaces without starting a session."""
import fcntl
import os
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

    def test_existing_session_is_preserved_and_stale_state_recovered(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp) / "a5os-greeter"
            directory.mkdir()
            marker = directory / "stale"
            marker.touch()
            env = directory / "shell.env"
            read = subprocess.check_output

            def check_output(argv, **kwargs):
                if argv[0] == "/usr/bin/systemctl":
                    return f"{env} (ignore_errors=yes)"
                return read(argv, **kwargs)

            def launch(argv, **kwargs):
                self.assertEqual(argv, ["/usr/bin/gnome-session", "--session=ubuntu"])
                self.assertFalse(marker.exists())
                self.assertEqual(directory.stat().st_mode & 0o777, 0o700)
                self.assertEqual(env.read_text(),
                                 "G_RESOURCE_OVERLAYS=/org/gnome/shell=/usr/lib/a5os-greeter/shell\n")
                self.assertEqual(list(directory.iterdir()), [env])
                self.assertTrue(kwargs["pass_fds"])
                return 0

            with (patch.dict(os.environ, {"XDG_RUNTIME_DIR": tmp}, clear=True),
                  patch("sys.argv", ["session"]),
                  patch.dict(session["main"].__globals__, {"check_installed": lambda: None}),
                  patch.object(Path, "is_dir", return_value=True),
                  patch("subprocess.check_output", side_effect=check_output),
                  patch("subprocess.call", side_effect=launch) as child):
                with directory.with_suffix(".lock").open("w") as guard:
                    fcntl.flock(guard, fcntl.LOCK_EX)
                    with self.assertRaises(BlockingIOError):
                        session["main"]()
                    self.assertTrue(marker.exists())
                    child.assert_not_called()
                self.assertEqual(session["main"](), 0)
                child.assert_called_once()
                self.assertFalse(directory.exists())

    def test_incomplete_or_changed_package_blocks_login(self):
        with tempfile.TemporaryDirectory() as tmp:
            lib = Path(tmp) / "a5os-greeter"
            (Path(tmp) / "pam.d").mkdir()
            for name in ("a5os-greetd", "a5os-unlock"):
                (Path(tmp) / "pam.d" / name).touch()
            session["prepare"](lib / "shell")
            (lib / "unlock.js").touch()
            (lib / "a5os-unlock").touch(mode=0o755)
            session["check_installed"](lib)
            extra = lib / "shell/ui/extra.js"
            extra.touch()
            with self.assertRaises(SystemExit):
                session["check_installed"](lib)
            extra.unlink()
            dialog = lib / "shell/ui/unlockDialog.js"
            dialog.write_text("changed")
            with self.assertRaises(SystemExit):
                session["check_installed"](lib)
            dialog.unlink()
            with self.assertRaises(SystemExit):
                session["check_installed"](lib)

    def test_unknown_shell_is_rejected(self):
        with patch("subprocess.check_output", return_value=b"changed"):
            with self.assertRaises(SystemExit):
                session["source"]("ui/unlockDialog.js")


if __name__ == "__main__":
    unittest.main()
