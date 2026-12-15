"""A libretro core driven through ctypes: no window, no audio, one pad.

A libretro core is a shared library with a fixed C API (libretro.h, MIT):
the frontend sets callbacks, loads the game and calls `retro_run()` once per
frame, and the core hands each frame to the video callback in the pixel
format it chose. This module redeclares the few structures it needs and
includes nothing.

Load a core only in a child process made for it (run.py): a core keeps
global state, may crash, and can't be unloaded cleanly.
"""

from __future__ import annotations

import ctypes
import hashlib
from ctypes import (CFUNCTYPE, POINTER, Structure, c_bool, c_char_p, c_double,
                    c_float, c_int16, c_size_t, c_uint, c_void_p)
from dataclasses import dataclass
from pathlib import Path

# -- libretro.h --------------------------------------------------------------

API_VERSION = 1

EXPERIMENTAL = 0x10000
ENV_GET_CAN_DUPE = 3
ENV_SET_PERFORMANCE_LEVEL = 8
ENV_GET_SYSTEM_DIRECTORY = 9
ENV_SET_PIXEL_FORMAT = 10
ENV_SET_INPUT_DESCRIPTORS = 11
ENV_GET_VARIABLE = 15
ENV_SET_VARIABLES = 16
ENV_GET_VARIABLE_UPDATE = 17
ENV_SET_SUPPORT_NO_GAME = 18
ENV_GET_INPUT_DEVICE_CAPABILITIES = 24
ENV_GET_SAVE_DIRECTORY = 31
ENV_SET_SYSTEM_AV_INFO = 32
ENV_SET_CONTROLLER_INFO = 35
ENV_SET_GEOMETRY = 37
ENV_SET_SERIALIZATION_QUIRKS = 44
ENV_GET_CORE_OPTIONS_VERSION = 52
ENV_GET_LOG_INTERFACE = 27
ENV_GET_PERF_INTERFACE = 28
ENV_GET_CORE_ASSETS_DIRECTORY = 30

PIXEL_0RGB1555, PIXEL_XRGB8888, PIXEL_RGB565 = 0, 1, 2
PIXEL_FORMATS = {PIXEL_0RGB1555: "0RGB1555", PIXEL_XRGB8888: "XRGB8888", PIXEL_RGB565: "RGB565"}

DEVICE_JOYPAD = 1
JOYPAD_MASK = 256
BUTTONS = {"b": 0, "y": 1, "select": 2, "start": 3, "up": 4, "down": 5, "left": 6,
           "right": 7, "a": 8, "x": 9, "l": 10, "r": 11, "l2": 12, "r2": 13, "l3": 14, "r3": 15}


class SystemInfo(Structure):
    _fields_ = [("library_name", c_char_p), ("library_version", c_char_p),
                ("valid_extensions", c_char_p), ("need_fullpath", c_bool),
                ("block_extract", c_bool)]


class GameGeometry(Structure):
    _fields_ = [("base_width", c_uint), ("base_height", c_uint), ("max_width", c_uint),
                ("max_height", c_uint), ("aspect_ratio", c_float)]


class SystemTiming(Structure):
    _fields_ = [("fps", c_double), ("sample_rate", c_double)]


class SystemAvInfo(Structure):
    _fields_ = [("geometry", GameGeometry), ("timing", SystemTiming)]


class GameInfo(Structure):
    _fields_ = [("path", c_char_p), ("data", c_void_p), ("size", c_size_t), ("meta", c_char_p)]


class Variable(Structure):
    _fields_ = [("key", c_char_p), ("value", c_char_p)]


EnvironmentFn = CFUNCTYPE(c_bool, c_uint, c_void_p)
VideoRefreshFn = CFUNCTYPE(None, c_void_p, c_uint, c_uint, c_size_t)
AudioSampleFn = CFUNCTYPE(None, c_int16, c_int16)
AudioSampleBatchFn = CFUNCTYPE(c_size_t, c_void_p, c_size_t)
InputPollFn = CFUNCTYPE(None)
InputStateFn = CFUNCTYPE(c_int16, c_uint, c_uint, c_uint, c_uint)
# The log callback is printf-like; reading only its first two arguments is safe
# on x86-64 and arm64, and the runner keeps no core logs anyway.
LogFn = CFUNCTYPE(None, c_uint, c_char_p)
PerfTimeFn = CFUNCTYPE(ctypes.c_int64)
PerfCountFn = CFUNCTYPE(ctypes.c_uint64)
PerfCounterFn = CFUNCTYPE(None, c_void_p)
PerfLogFn = CFUNCTYPE(None)


class PerfCallback(Structure):
    """retro_perf_callback. VICE calls it without checking that it was given one,
    so the runner hands over a set that measures nothing (frames must not depend on time)."""
    _fields_ = [("get_time_usec", PerfTimeFn), ("get_cpu_features", PerfCountFn),
                ("get_perf_counter", PerfCountFn), ("perf_register", PerfCounterFn),
                ("perf_start", PerfCounterFn), ("perf_stop", PerfCounterFn), ("perf_log", PerfLogFn)]


class CoreError(Exception):
    """The core could not be loaded, or refused the game or a state."""


@dataclass
class Frame:
    """One video frame as the core handed it over: raw bytes in its pixel format."""
    width: int
    height: int
    pitch: int
    format: int
    data: bytes


def parse_variable(value: str) -> tuple[str, list[str]]:
    """'Description; first|second|third' -> ('Description', [values]); the first is the default."""
    desc, _, values = value.partition("; ")
    return desc, values.split("|") if values else []


class Core:
    """One libretro core with one game loaded.

    `options` pins core options by key; anything not pinned gets the core's
    default (the first value it lists). `directory` is the core's system and
    save directory: give it an empty temporary folder.
    """

    def __init__(self, path: str | Path, directory: str | Path, options: dict[str, str] | None = None):
        self.path = Path(path)
        self.pinned = dict(options or {})
        self.variables: dict[str, list[str]] = {}   # key -> values the core offers
        self.format = PIXEL_0RGB1555
        self.frame: Frame | None = None
        self.pressed: set[int] = set()
        self.refused: set[int] = set()
        self.quirks = 0
        self.frames = 0
        self._directory = ctypes.create_string_buffer(str(directory).encode())
        self._values: dict[str, ctypes.Array] = {}
        self._game: GameInfo | None = None
        self._rom = None
        try:
            self.lib = ctypes.CDLL(str(self.path))
        except OSError as e:
            raise CoreError(f"can't load core: {e}") from e
        self._declare()
        if self.lib.retro_api_version() != API_VERSION:
            raise CoreError(f"core speaks libretro API {self.lib.retro_api_version()}")
        # Keep every callback object alive as long as the core may call it.
        self._cb = (EnvironmentFn(self._environment), VideoRefreshFn(self._video),
                    AudioSampleFn(lambda l, r: None), AudioSampleBatchFn(lambda data, n: n),
                    InputPollFn(lambda: None), InputStateFn(self._input))
        self._log = LogFn(lambda level, fmt: None)
        self._perf = (PerfTimeFn(lambda: 0), PerfCountFn(lambda: 0), PerfCountFn(lambda: 0),
                      PerfCounterFn(lambda c: None), PerfCounterFn(lambda c: None),
                      PerfCounterFn(lambda c: None), PerfLogFn(lambda: None))
        self.lib.retro_set_environment(self._cb[0])
        self.lib.retro_set_video_refresh(self._cb[1])
        self.lib.retro_set_audio_sample(self._cb[2])
        self.lib.retro_set_audio_sample_batch(self._cb[3])
        self.lib.retro_set_input_poll(self._cb[4])
        self.lib.retro_set_input_state(self._cb[5])
        self.lib.retro_init()
        info = SystemInfo()
        self.lib.retro_get_system_info(ctypes.byref(info))
        self.name = (info.library_name or b"").decode(errors="replace")
        self.version = (info.library_version or b"").decode(errors="replace")
        self.need_fullpath = bool(info.need_fullpath)
        self.valid_extensions = (info.valid_extensions or b"").decode(errors="replace")

    def _declare(self) -> None:
        """Declare every function's types. Without them ctypes passes a size_t as a
        32-bit int, and every fceumm state restore quietly failed (design, section 4)."""
        lib = self.lib
        sigs = {
            "retro_api_version": ([], c_uint),
            "retro_set_environment": ([EnvironmentFn], None),
            "retro_set_video_refresh": ([VideoRefreshFn], None),
            "retro_set_audio_sample": ([AudioSampleFn], None),
            "retro_set_audio_sample_batch": ([AudioSampleBatchFn], None),
            "retro_set_input_poll": ([InputPollFn], None),
            "retro_set_input_state": ([InputStateFn], None),
            "retro_init": ([], None),
            "retro_deinit": ([], None),
            "retro_get_system_info": ([POINTER(SystemInfo)], None),
            "retro_get_system_av_info": ([POINTER(SystemAvInfo)], None),
            "retro_set_controller_port_device": ([c_uint, c_uint], None),
            "retro_load_game": ([POINTER(GameInfo)], c_bool),
            "retro_unload_game": ([], None),
            "retro_run": ([], None),
            "retro_serialize_size": ([], c_size_t),
            "retro_serialize": ([c_void_p, c_size_t], c_bool),
            "retro_unserialize": ([c_void_p, c_size_t], c_bool),
        }
        for name, (args, res) in sigs.items():
            try:
                fn = getattr(lib, name)
            except AttributeError as e:
                raise CoreError(f"not a libretro core: no {name}") from e
            fn.argtypes = args
            fn.restype = res

    # -- callbacks -----------------------------------------------------------

    def _environment(self, cmd: int, data: int) -> bool:
        try:
            return self._answer(cmd, data)
        except Exception:  # an exception can't cross into C; refuse instead
            self.refused.add(cmd)
            return False

    def _answer(self, cmd: int, data: int) -> bool:
        if cmd == ENV_GET_CAN_DUPE:
            ctypes.cast(data, POINTER(c_bool))[0] = True
        elif cmd in (ENV_GET_SYSTEM_DIRECTORY, ENV_GET_SAVE_DIRECTORY, ENV_GET_CORE_ASSETS_DIRECTORY):
            ctypes.cast(data, POINTER(c_void_p))[0] = ctypes.addressof(self._directory)
        elif cmd == ENV_GET_LOG_INTERFACE:
            ctypes.cast(data, POINTER(c_void_p))[0] = ctypes.cast(self._log, c_void_p).value
        elif cmd == ENV_GET_PERF_INTERFACE:
            perf = ctypes.cast(data, POINTER(PerfCallback))[0]
            for (name, _), fn in zip(PerfCallback._fields_, self._perf):
                setattr(perf, name, fn)
        elif cmd == ENV_SET_PIXEL_FORMAT:
            fmt = ctypes.cast(data, POINTER(ctypes.c_int))[0]
            if fmt not in PIXEL_FORMATS:
                return False
            self.format = fmt
        elif cmd == ENV_GET_CORE_OPTIONS_VERSION:
            ctypes.cast(data, POINTER(c_uint))[0] = 0   # version 0: cores fall back to SET_VARIABLES
        elif cmd == ENV_SET_VARIABLES:
            v = ctypes.cast(data, POINTER(Variable))
            i = 0
            while v[i].key:
                _, values = parse_variable(v[i].value.decode(errors="replace"))
                self.variables[v[i].key.decode()] = values
                i += 1
        elif cmd == ENV_GET_VARIABLE:
            v = ctypes.cast(data, POINTER(Variable))[0]
            key = v.key.decode()
            value = self.option(key)
            if value is None:
                return False
            buf = self._values.get(key)
            if buf is None or buf.value != value.encode():
                buf = self._values[key] = ctypes.create_string_buffer(value.encode())
            ctypes.cast(data, POINTER(c_void_p))[1] = ctypes.addressof(buf)
        elif cmd == ENV_GET_VARIABLE_UPDATE:
            ctypes.cast(data, POINTER(c_bool))[0] = False
        elif cmd == ENV_GET_INPUT_DEVICE_CAPABILITIES:
            ctypes.cast(data, POINTER(ctypes.c_uint64))[0] = 1 << DEVICE_JOYPAD
        elif cmd == ENV_SET_SERIALIZATION_QUIRKS:
            self.quirks = ctypes.cast(data, POINTER(ctypes.c_uint64))[0]
        elif cmd in (ENV_SET_PERFORMANCE_LEVEL, ENV_SET_INPUT_DESCRIPTORS, ENV_SET_SUPPORT_NO_GAME,
                     ENV_SET_CONTROLLER_INFO, ENV_SET_GEOMETRY, ENV_SET_SYSTEM_AV_INFO):
            pass  # noted and ignored: the frame callback says the real size
        else:
            self.refused.add(cmd)
            return False
        return True

    def _video(self, data: int, width: int, height: int, pitch: int) -> None:
        self.frames += 1
        if data:  # NULL means the core repeats the last frame (GET_CAN_DUPE)
            self.frame = Frame(width, height, pitch, self.format, ctypes.string_at(data, pitch * height))

    def _input(self, port: int, device: int, index: int, id_: int) -> int:
        if port != 0 or (device & 0xFF) != DEVICE_JOYPAD:
            return 0
        if id_ == JOYPAD_MASK:
            return sum(1 << b for b in self.pressed)
        return 1 if id_ in self.pressed else 0

    # -- the game ------------------------------------------------------------

    def option(self, key: str) -> str | None:
        """The value in effect: pinned, else the core's default, else None."""
        values = self.variables.get(key)
        if key in self.pinned and (values is None or self.pinned[key] in values):
            return self.pinned[key]
        return values[0] if values else None

    def options(self) -> dict[str, str]:
        """Every option the core declared, with the value in effect."""
        return {k: self.option(k) for k in sorted(self.variables)}

    def load(self, rom: bytes, name: str, fullpath: str | Path | None = None) -> None:
        """Load a game from memory. A core that needs a path gets `fullpath`, which the
        caller has written the ROM to (inside the temporary folder, never the library)."""
        if self.need_fullpath and fullpath is None:
            raise CoreError("core needs the game as a file")
        self._rom = ctypes.create_string_buffer(rom, len(rom))
        self._game = GameInfo()
        self._game.path = str(fullpath or name).encode()
        if not self.need_fullpath:
            self._game.data = ctypes.cast(self._rom, c_void_p)
            self._game.size = len(rom)
        if not self.lib.retro_load_game(ctypes.byref(self._game)):
            raise CoreError("core refused the game")
        self.lib.retro_set_controller_port_device(0, DEVICE_JOYPAD)

    def av_info(self) -> dict:
        av = SystemAvInfo()
        self.lib.retro_get_system_av_info(ctypes.byref(av))
        g = av.geometry
        return {"width": g.base_width, "height": g.base_height, "max_width": g.max_width,
                "max_height": g.max_height, "aspect": round(g.aspect_ratio, 4), "fps": av.timing.fps}

    def run(self, frames: int = 1, pressed: set[str] | frozenset[str] = frozenset()) -> None:
        """Run `frames` frames holding `pressed` (RetroPad button names)."""
        self.pressed = {BUTTONS[b] for b in pressed}
        for _ in range(frames):
            self.lib.retro_run()
        self.pressed = set()

    def save(self) -> bytes:
        size = self.lib.retro_serialize_size()
        if not size:
            raise CoreError("core has no save states")
        buf = ctypes.create_string_buffer(size)
        if not self.lib.retro_serialize(buf, size):
            raise CoreError("core couldn't save a state")
        return buf.raw

    def restore(self, state: bytes) -> None:
        buf = ctypes.create_string_buffer(state, len(state))
        if not self.lib.retro_unserialize(buf, len(state)):
            raise CoreError("core couldn't restore a state")

    def close(self) -> None:
        if self._game is not None:
            self.lib.retro_unload_game()
            self._game = None
        self.lib.retro_deinit()


def sha256(path: str | Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for piece in iter(lambda: f.read(1 << 20), b""):
            h.update(piece)
    return h.hexdigest()
