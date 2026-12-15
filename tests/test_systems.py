import unittest

from picturedisc import systems


class SystemsTest(unittest.TestCase):
    def test_excluded_systems_have_no_core(self):
        self.assertFalse(set(systems.EXCLUDED) & set(systems.SYSTEMS))
        for s in systems.SYSTEMS.values():
            self.assertNotIn(s.id, systems.EXCLUDED)

    def test_ids_are_short_and_plain(self):
        for sid in list(systems.SYSTEMS) + list(systems.EXCLUDED):
            self.assertRegex(sid, r"^[a-z0-9]{2,8}$")

    def test_each_extension_names_one_system(self):
        seen = {}
        for s in systems.SYSTEMS.values():
            for e in s.extensions:
                self.assertTrue(e.startswith(".") and e == e.lower(), e)
                self.assertNotIn(e, seen, f"{e} in {seen.get(e)} and {s.id}")
                seen[e] = s.id

    def test_pinned_options(self):
        nes = systems.SYSTEMS["nes"]
        self.assertEqual(nes.core, "fceumm")
        self.assertEqual((nes.options["fceumm_overscan_v_top"], nes.options["fceumm_overscan_v_bottom"]),
                         ("0", "0"))
        for sid in ("gb", "gbc"):
            s = systems.SYSTEMS[sid]
            self.assertEqual(s.core, "gambatte")
            self.assertEqual(s.options["gambatte_gb_colorization"], "disabled")
            self.assertEqual(s.options["gambatte_gb_hwmode"], "Auto")
            self.assertEqual(s.options["gambatte_gb_bootloader"], "disabled")
        self.assertTrue(systems.SYSTEMS["gb"].greys)
        self.assertFalse(systems.SYSTEMS["gbc"].greys)

    def test_by_extension(self):
        self.assertEqual(systems.by_extension("Thwaite.NES").id, "nes")
        self.assertEqual(systems.by_extension("x.gbc").id, "gbc")
        self.assertIsNone(systems.by_extension("readme.txt"))
        self.assertIsNone(systems.by_extension("noext"))


if __name__ == "__main__":
    unittest.main()
