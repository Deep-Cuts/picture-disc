"""Hand-written scripts; no core is loaded."""

import json
import tempfile
import unittest

from fakecore import FakeCore

from picturedisc import core, frames, run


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


class StateCheckTest(unittest.TestCase):
    """The save-state check replays what the run held after the state was saved."""

    def run_to(self, fake, pressed, last):
        for f in range(1, last + 1):
            fake.run(1, pressed.get(f, frozenset()))
        fr = fake.frame
        return frames.take_id(fr.width, fr.height, frames.to_rgb(fr))

    def test_a_press_inside_the_window_is_held_again(self):
        check_at = 100
        # Space leaves the made-up game's intro, inside check_at + 1 .. check_at + 60.
        pressed = run.held({"inputs": [[check_at + 20, "x", 6]]})
        fake = FakeCore()
        self.run_to(fake, pressed, check_at)
        state = fake.save()
        for f in range(check_at + 1, check_at + run.STATE_CHECK + 1):
            fake.run(1, pressed.get(f, frozenset()))
        self.assertEqual(fake.s["scene"], "title")
        fr = fake.frame
        real = frames.take_id(fr.width, fr.height, frames.to_rgb(fr))
        self.assertEqual(run.state_repeats(fake, state, pressed, check_at), real)
        # With nothing held the replay stays on the intro: the false "doesn't repeat".
        self.assertNotEqual(run.state_repeats(fake, state, {}, check_at), real)


if __name__ == "__main__":
    unittest.main()
