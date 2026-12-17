"""The C64 through VICE: the frontend answers VICE needs, and its files. No core is loaded."""

import ctypes
import unittest

from picturedisc import core, systems


class EnvironmentTest(unittest.TestCase):
    """VICE asks for a log, perf counters and an assets folder during retro_init and
    crashed when refused (2026-12-15). The answers are tried on a Core built without a core."""

    def setUp(self):
        self.c = core.Core.__new__(core.Core)
        self.c.refused = set()
        self.c._directory = ctypes.create_string_buffer(b"/tmp/somewhere")
        self.c._log = core.LogFn(lambda level, fmt: None)
        self.c._perf = (core.PerfTimeFn(lambda: 0), core.PerfCountFn(lambda: 0), core.PerfCountFn(lambda: 0),
                        core.PerfCounterFn(lambda c: None), core.PerfCounterFn(lambda c: None),
                        core.PerfCounterFn(lambda c: None), core.PerfLogFn(lambda: None))

    def test_assets_directory_is_the_system_directory(self):
        out = ctypes.c_char_p()
        self.assertTrue(self.c._environment(core.ENV_GET_CORE_ASSETS_DIRECTORY, ctypes.addressof(out)))
        self.assertEqual(out.value, b"/tmp/somewhere")

    def test_log_interface(self):
        out = ctypes.c_void_p()
        self.assertTrue(self.c._environment(core.ENV_GET_LOG_INTERFACE, ctypes.addressof(out)))
        self.assertTrue(out.value)
        core.LogFn(out.value)(1, b"hello %s")  # callable, and says nothing

    def test_perf_interface_measures_nothing(self):
        perf = core.PerfCallback()
        self.assertTrue(self.c._environment(core.ENV_GET_PERF_INTERFACE, ctypes.addressof(perf)))
        self.assertEqual(perf.get_time_usec(), 0)
        self.assertEqual(perf.get_perf_counter(), 0)
        perf.perf_register(None)
        perf.perf_log()


class C64Test(unittest.TestCase):
    def test_c64_files(self):
        for name in ("Zone7.prg", "game.t64", "disk.d64", "cart.crt", "tape.tap", "file.p00"):
            self.assertEqual(systems.by_extension(name).id, "c64", name)
        self.assertEqual(systems.SYSTEMS["c64"].core, "vice_x64sc")

    def test_vice_leaves_nothing_to_chance(self):
        """Random RAM bits, a random autostart delay and a wobbling drive made one dump run
        differently each time (HesGames' loads hung in 2 captures of 4): VICE reads its
        vicerc from the core's folder, which the capture writes."""
        c64 = systems.SYSTEMS["c64"]
        self.assertEqual(c64.options["vice_read_vicerc"], "enabled")
        rc = c64.files["vicerc"]
        self.assertTrue(rc.startswith("[C64SC]\n"))
        # x64, the alternate, reads the [C64] section: the same lines there.
        sections = {}
        for line in rc.splitlines():
            if line.startswith("["):
                at = sections.setdefault(line, [])
            elif line:
                at.append(line)
        self.assertEqual(set(sections), {"[C64SC]", "[C64]"})
        self.assertEqual(sections["[C64SC]"], sections["[C64]"])
        for line in ("RAMInitRandomChance=0", "AutostartDelayRandom=0", "Drive8WobbleFrequency=0",
                     "Drive8WobbleAmplitude=0"):
            self.assertIn(line, sections["[C64]"])

    def test_x64_is_an_alternate_with_x64scs_pictures(self):
        """x64, VICE's fast C64, runs a dump only when named. Its default draws 16-bit colour:
        pinned, both cores draw 24-bit. ReSID's sampling isn't pinned: x64sc's resampling
        is its default, and the fast way changed some games' frames (docs/c64.md, "Speed")."""
        c64 = systems.SYSTEMS["c64"]
        self.assertEqual(c64.alternates, ("vice_x64",))
        self.assertEqual(systems.core_for(c64), "vice_x64sc")
        self.assertEqual(systems.core_for(c64, "vice_x64"), "vice_x64")
        self.assertEqual(systems.core_for(systems.SYSTEMS["nes"], "vice_x64"), "fceumm")
        self.assertEqual(c64.options["vice_gfx_colors"], "24bit")
        self.assertNotIn("vice_resid_sampling", c64.options)

    def test_runs_repeat(self):
        # VICE seeds its random numbers (autostart's delay, every key's) from time(): pinned.
        # Its states don't hold them, so a walk or script is run twice (run.again).
        c64 = systems.SYSTEMS["c64"]
        self.assertTrue(c64.clock)
        self.assertTrue(c64.twice)

    def test_its_border_is_read_for_raster_bars(self):
        self.assertEqual(systems.SYSTEMS["c64"].border, 32)   # VICE's, left and right of the screen


if __name__ == "__main__":
    unittest.main()
