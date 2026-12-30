"""Check the real installed Shell interfaces without starting a session."""
from pathlib import Path
import re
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

    def test_suspend_always_locks(self):
        # Debian ties this to the switch for locking after the screen blanks.
        shield = session["overlays"]()["ui/screenShield.js"]
        sleep = shield[shield.index("    _prepareForSleep("):shield.index("    _onStatusChanged(")]
        self.assertIn("            this._dialog?.cancel();\n            this.lock(true);\n        } else {", sleep)
        self.assertNotIn("LOCK_ENABLED_KEY", sleep)
        inhibit = shield[shield.index("    async _syncInhibitor("):shield.index("    _prepareForSleep(")]
        self.assertIn("const lockEnabled = true;", inhibit)
        self.assertIn("lockEnabled && !lockLocked", inhibit)

    def test_only_an_administrator_disables_locking(self):
        overlays = session["overlays"]()
        # tests/lock and the guest exercise the behavior. Here, no other reader of
        # the key may remain, in these modules or anywhere else in Shell.
        shield, actions = overlays["ui/screenShield.js"], overlays["misc/systemActions.js"]
        self.assertEqual(shield.count("get_boolean(DISABLE_LOCK_KEY)"), 1)
        self.assertIn("get_boolean(DISABLE_LOCK_KEY) &&\n            !this._lockSettings.is_writable(DISABLE_LOCK_KEY);", shield)
        self.assertEqual(actions.count("get_boolean(DISABLE_LOCK_SCREEN_KEY)"), 1)
        self.assertIn("get_boolean(DISABLE_LOCK_SCREEN_KEY) ||\n"
                      "            this._lockdownSettings.is_writable(DISABLE_LOCK_SCREEN_KEY);", actions)
        shell = session["SHELL"]
        gresource = ["/usr/bin/gresource", "--section", "shell_js_resources"]
        readers = {path.removeprefix("/org/gnome/shell/")
                   for path in subprocess.check_output([*gresource, "list", shell], text=True).split()
                   if b"'disable-lock-screen'" in subprocess.check_output([*gresource, "extract", shell, path])}
        self.assertEqual(readers, {"ui/screenShield.js", "misc/systemActions.js"})

    def test_nothing_contacts_gdm(self):
        shell = session["SHELL"]
        listed = subprocess.check_output(
            ["/usr/bin/gresource", "--section", "shell_js_resources", "list", shell], text=True)
        contact = re.compile(r"org\.gnome\.DisplayManager|\bGdm\.(?!get_session_ids\b)")
        found = {}
        for path in listed.split():
            name = path.removeprefix("/org/gnome/shell/")
            text = subprocess.check_output(
                ["/usr/bin/gresource", "--section", "shell_js_resources", "extract", shell, path]).decode()
            if contact.search(text):
                found[name] = text
        overlays = session["overlays"]()
        # A new user of GDM in Shell needs a review.
        self.assertEqual(set(found), {
            # Replaced below.
            "misc/loginManager.js", "misc/systemActions.js", "ui/unlockDialog.js",
            # GDM's own login screen, in a session mode that A5OS never starts.
            "gdm/loginDialog.js",
            # Prepares classes that only ShellUserVerifier uses. See below.
            "gdm/authServices.js"})
        for name, text in overlays.items():
            self.assertNotRegex(text, contact, name)
        # PamPrompt overrides the only method that creates a ShellUserVerifier.
        users = [name for name in listed.split() if b"new UserVerifier.ShellUserVerifier(" in subprocess.check_output(
            ["/usr/bin/gresource", "--section", "shell_js_resources", "extract", shell, name])]
        self.assertEqual(users, ["/org/gnome/shell/gdm/authPrompt.js"])
        unlock = Path("packaging/unlock.js").read_text()
        self.assertIn("    _createUserVerifier() {\n        return new PamVerifier(this);\n    }", unlock)
        self.assertNotRegex(unlock, contact)
        self.assertIn("new PamPrompt(null, ", overlays["ui/unlockDialog.js"])
        self.assertNotIn("new AuthPrompt.AuthPrompt(", overlays["ui/unlockDialog.js"])

    def test_startup_without_overview(self):
        stock = session["source"]("ui/layout.js", digest=session["REVIEWED"]["layout"]["resource"])
        lines = session["layout"]().splitlines()
        # Exactly the two conditions change. Everything else is GNOME's.
        self.assertEqual([line for line in lines if "startsInOverview()" in line], [
            "            if (!startsInOverview()) {", "        if (startsInOverview()) {", "function startsInOverview() {"])
        original = "\n".join(lines[1:-4]).replace("startsInOverview()", "Main.sessionMode.hasOverview") + "\n"
        self.assertEqual(original, stock)
        for name in ("background.js", "dateMenu.js", "layout.js"):
            self.assertNotIn("ui/" + name, session["REVIEWED"]["resources"])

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
