"""Hand-written scripts; no core is loaded."""

import json
import tempfile
import unittest

from picturedisc import core, run


def script_file(data) -> str:
    f = tempfile.NamedTemporaryFile("w", suffix=".json", delete=False)
    json.dump(data, f)
    f.close()
    return f.name


class ScriptTest(unittest.TestCase):
    def test_reads_options_and_inputs(self):
        s = run.read_script(script_file({
            "options": {"vice_mapper_start": "RETROK_F7"},
            "inputs": [[1300, "start", 6], [1500, "right+b", 2]],
            "note": "F7 starts the game"}))
        self.assertEqual(s["options"], {"vice_mapper_start": "RETROK_F7"})
        self.assertEqual(s["inputs"], [[1300, "start", 6], [1500, "right+b", 2]])
        self.assertEqual(s["note"], "F7 starts the game")

    def test_no_script(self):
        self.assertIsNone(run.read_script(None))
        self.assertEqual(run.held(None), {})

    def test_held_frames(self):
        pressed = run.held({"inputs": [[10, "x", 3], [11, "b", 1]]})
        self.assertEqual(sorted(pressed), [10, 11, 12])
        self.assertEqual(pressed[11], frozenset({"x", "b"}))
        self.assertNotIn(13, pressed)

    def test_bad_scripts_fail(self):
        for bad in ({"inputs": [[0, "x", 1]]}, {"inputs": [[5, "x", 0]]}, {"inputs": [[5, "fire", 1]]},
                    {"inputs": [["5", "x", 1]]}, {"inputs": [[5, "x"]]}, {"options": {"k": 1}},
                    {"press": []}, []):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                run.read_script(script_file(bad))

    def test_every_pad_button_has_a_name(self):
        self.assertEqual(sorted(core.BUTTONS.values()), list(range(16)))


if __name__ == "__main__":
    unittest.main()
