"""Check the refresh rate choice and the message with fixture monitors."""
import runpy
import sys
import unittest

notice = runpy.run_path(sys.argv.pop(1))


def mode(rate, width=3440, height=1440, current=False, **properties):
    extra = {name.replace('_', '-'): value for name, value in properties.items()}
    return (f'{width}x{height}@{rate}', width, height, float(rate), 1.0, [1.0], {**extra, **({'is-current': True} if current else {})})


# The first test computer: 3440 × 1440 at up to 240 Hz.
RATES = (240, 180, 144, 120, 100, 60)


class Notice(unittest.TestCase):
    def state(self, monitors, properties=None):
        calls = []
        layout = [(0, 0, 1.0, 0, index == 0, [(name, 'V', 'P', 'S')], {}) for index, (name, _) in enumerate(monitors)]

        def call(method, arguments):
            if method == 'GetCurrentState':
                return 7, [((name, 'V', 'P', 'S'), modes, {}) for name, modes in monitors], layout, properties or {}
            calls.append(arguments.unpack())
            return ()

        return notice['lower_refresh_rate'](call), calls

    def test_a_rate_that_needs_compression_is_lowered(self):
        chosen, calls = self.state([('DP-1', [mode(rate, current=rate == 240) for rate in RATES])],
                                   {'supports-changing-layout-mode': True, 'layout-mode': 1})
        self.assertEqual(chosen[3], 180)
        serial, method, logical, properties = calls[0]
        self.assertEqual((serial, method), (7, 1))  # 1 is temporary. The saved setting stays.
        self.assertEqual(logical, [(0, 0, 1.0, 0, True, [('DP-1', '3440x1440@180', {})])])
        self.assertEqual(properties, {'layout-mode': 1})

    def test_rates_that_fit_stay(self):
        for rate in RATES[1:]:
            self.assertEqual(self.state([('DP-1', [mode(r, current=r == rate) for r in RATES])]), (None, []))
        for size in ((3840, 2160, 60), (2560, 1440, 240), (1920, 1080, 360)):
            self.assertEqual(self.state([('DP-1', [mode(size[2], *size[:2], current=True)])]), (None, []))

    def test_other_monitors_keep_their_modes(self):
        chosen, calls = self.state([('HDMI-1', [mode(60, 1920, 1080, current=True)]),
                                    ('DP-2', [mode(240, current=True), mode(180, refresh_rate_mode='variable'), mode(120)])])
        self.assertEqual(chosen[3], 120)
        self.assertEqual([entry[5] for entry in calls[0][2]],
                         [[('HDMI-1', '1920x1080@60', {})], [('DP-2', '3440x1440@120', {})]])

    def test_nothing_suitable_changes_nothing(self):
        self.assertEqual(self.state([('DP-1', [mode(240, current=True)])]), (None, []))
        self.assertEqual(self.state([('DP-1', [mode(240), mode(60)])]), (None, []))  # Turned off.

    def test_messages(self):
        self.assertIsNone(notice['message'](None, None))
        for reason, expected in (('missing', 'Linux version'), ('secure-boot', 'Secure Boot'), ('failed', 'did not start')):
            title, text = notice['message'](reason, None)
            self.assertIn('open graphics driver', title)
            self.assertIn(expected, text)
        self.assertIn('180 Hz', notice['message']('failed', mode(180))[1])
        self.assertIn('180 Hz', notice['message'](None, mode(180))[1])


if __name__ == '__main__':
    unittest.main()
