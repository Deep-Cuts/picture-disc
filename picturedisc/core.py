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
import os
import re
import tempfile
import threading
import time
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
ENV_SET_KEYBOARD_CALLBACK = 12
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
ENV_SET_DISK_CONTROL_INTERFACE = 13
ENV_GET_DISK_CONTROL_INTERFACE_VERSION = 57
ENV_SET_DISK_CONTROL_EXT_INTERFACE = 58

PIXEL_0RGB1555, PIXEL_XRGB8888, PIXEL_RGB565 = 0, 1, 2
PIXEL_FORMATS = {PIXEL_0RGB1555: "0RGB1555", PIXEL_XRGB8888: "XRGB8888", PIXEL_RGB565: "RGB565"}

MEMORY_SYSTEM_RAM = 2
DEVICE_JOYPAD = 1
DEVICE_MOUSE = 2
DEVICE_KEYBOARD = 3
JOYPAD_MASK = 256
DEVICE_TYPE_SHIFT = 8
BUTTONS = {"b": 0, "y": 1, "select": 2, "start": 3, "up": 4, "down": 5, "left": 6,
           "right": 7, "a": 8, "x": 9, "l": 10, "r": 11, "l2": 12, "r2": 13, "l3": 14, "r3": 15}
# Keyboard keys by name, for computers (libretro's RETROK codes): a letter or digit is
# its own ASCII code; the rest by name.
KEYS = {**{c: ord(c) for c in "abcdefghijklmnopqrstuvwxyz0123456789"},
        "return": 13, "space": 32, "comma": 44, "escape": 27, "backspace": 8, "up": 273, "down": 274,
        "right": 275, "left": 276, **{f"f{n}": 281 + n for n in range(1, 9)},
        "shift": 304, "ctrl": 306}   # the left ones: a Spectrum's Caps Shift and Symbol Shift in Fuse
# The mouse's buttons (libretro's RETRO_DEVICE_ID_MOUSE_*); its moves are names of their own
# (control).
MOUSE = {"click": 2, "rclick": 3}
MOUSE_X, MOUSE_Y = 0, 1
MOVE_MOST = 4096   # the most a mouse move name may move in one frame
# A disk swap is held like a button: "d:2" takes the disk out and picks the second image
# (from 1, as sides are counted) while held, and puts it in on the first frame it isn't
# (Core.run). Not a libretro device: the core is never asked for it.
DEVICE_DISK = 0x100
DISKS_MOST = 99


def control(name: str) -> tuple[int, int, int]:
    """What a held name stands for: (port, device, id). A RetroPad button is pad 1's
    ("b"); "2:b" is pad 2's; "k:s" is the keyboard's S key (KEYS); "m:click" and
    "m:rclick" the mouse's left and right buttons. "m:x12" and "m:y-8" move the mouse
    that far each frame they are held (`moves`), and stand for its X or Y axis. "d:2"
    swaps in the second disk image (DEVICE_DISK). KeyError when the name is none of
    these."""
    if name.startswith("k:"):
        return 0, DEVICE_KEYBOARD, KEYS[name[2:]]
    if name.startswith("m:"):
        if name[2:] in MOUSE:
            return 0, DEVICE_MOUSE, MOUSE[name[2:]]
        return 0, DEVICE_MOUSE, MOUSE_X if move(name)[0] else MOUSE_Y
    if name.startswith("2:"):
        return 1, DEVICE_JOYPAD, BUTTONS[name[2:]]
    if name.startswith("d:"):
        if not re.fullmatch(r"[1-9]\d?", name[2:]):
            raise KeyError(name)
        return 0, DEVICE_DISK, int(name[2:])
    return 0, DEVICE_JOYPAD, BUTTONS[name]


def move(name: str) -> tuple[int, int]:
    """How far a mouse move name ("m:x12", "m:y-8") moves the mouse in a frame: (dx, dy).
    KeyError for anything else, or a move past MOVE_MOST."""
    axis, _, amount = name[2:3], None, name[3:]
    if not name.startswith("m:") or axis not in ("x", "y") or not re.fullmatch(r"-?[1-9]\d*", amount) \
            or abs(int(amount)) > MOVE_MOST:
        raise KeyError(name)
    return (int(amount), 0) if axis == "x" else (0, int(amount))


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
KeyboardEventFn = CFUNCTYPE(None, c_bool, c_uint, ctypes.c_uint32, ctypes.c_uint16)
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


TimeFn = CFUNCTYPE(ctypes.c_int64, c_void_p)

# retro_disk_control_callback and its extended form: how a core with several disk images
# (a game's sides, from an .m3u) lets the frontend take one out and put another in.
SetEjectFn = CFUNCTYPE(c_bool, c_bool)
GetEjectFn = CFUNCTYPE(c_bool)
GetIndexFn = CFUNCTYPE(c_uint)
SetIndexFn = CFUNCTYPE(c_bool, c_uint)
CountFn = CFUNCTYPE(c_uint)
ReplaceFn = CFUNCTYPE(c_bool, c_uint, c_void_p)
AddFn = CFUNCTYPE(c_bool)
InitialFn = CFUNCTYPE(c_bool, c_uint, c_char_p)
NameFn = CFUNCTYPE(c_bool, c_uint, c_void_p, c_size_t)


class DiskControl(Structure):
    _fields_ = [("set_eject_state", SetEjectFn), ("get_eject_state", GetEjectFn),
                ("get_image_index", GetIndexFn), ("set_image_index", SetIndexFn),
                ("get_num_images", CountFn), ("replace_image_index", ReplaceFn),
                ("add_image_index", AddFn)]


class DiskControlExt(Structure):
    _fields_ = DiskControl._fields_ + [("set_initial_image", InitialFn), ("get_image_path", NameFn),
                                       ("get_image_label", NameFn)]


class Disks:
    """A core's disk control (libretro's disk control interface, plain or extended), as
    the core handed it over: which image is in, how many there are, and a swap. The
    callbacks are the core's own; a copy of the table is kept, since the core may hand
    over one on its stack."""

    def __init__(self, table: DiskControl | DiskControlExt):
        self.table = type(table).from_buffer_copy(table)
        self.out = False   # whether the frontend has the disk out (swap)

    def count(self) -> int:
        return int(self.table.get_num_images())

    def index(self) -> int:
        """The image in the drive, or that will go in, from 0."""
        return int(self.table.get_image_index())

    def label(self, index: int) -> str:
        """The core's name for an image (the extended table's label, else its path's file
        name), or "" when it has none."""
        buf = ctypes.create_string_buffer(512)
        for name in ("get_image_label", "get_image_path"):
            fn = getattr(self.table, name, None)
            if fn and fn(index, ctypes.addressof(buf), len(buf)) and buf.value:
                return Path(buf.value.decode(errors="replace")).name
        return ""

    def eject(self, index: int) -> bool:
        """Take the disk out and pick image `index` (from 0) to go in next. False when
        there is no such image or the core refused."""
        if not 0 <= index < self.count():
            return False
        if not self.out:
            if not self.table.set_eject_state(True):
                return False
            self.out = True
        return bool(self.table.set_image_index(index))

    def insert(self) -> bool:
        """Put the picked image in."""
        if not self.out:
            return True
        self.out = False
        return bool(self.table.set_eject_state(False))

# -- the core's clock ------------------------------------------------------------
#
# DOSBox Pure reads the machine's real-time clock (the CMOS, ports 70h and 71h, and INT 1Ah
# functions 2 and 4 through them) from the host's: libc's time() and localtime() on every
# read, writes ignored. A game that seeds from it (or names a temporary file by it) runs
# another way on every run, and nothing inside the machine can set it. So the runner puts
# its own time() in the core's table of imported functions (its GOT): seconds from a fixed
# moment, counted in frames run (Core.clock), and gmtime() for localtime(), so the host's
# time zone stays out too.

ELF_SLOTS = {62: (6, 7), 183: (1025, 1026)}   # x86-64, arm64: GLOB_DAT and JUMP_SLOT relocations


def got_slots(path: str | Path, names: tuple[str, ...]) -> dict[str, int]:
    """Where a shared library's GOT holds the address of each of these imported functions:
    name -> offset from the library's load address. Read from its ELF file (64-bit, little
    endian, x86-64 or arm64); empty for anything else."""
    import struct
    try:
        data = Path(path).read_bytes()
    except OSError:
        return {}
    if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1 or len(data) < 64:
        return {}
    machine = struct.unpack_from("<H", data, 18)[0]
    if machine not in ELF_SLOTS:
        return {}
    shoff, = struct.unpack_from("<Q", data, 40)
    shentsize, shnum = struct.unpack_from("<HH", data, 58)
    sections = [struct.unpack_from("<IIQQQQIIQQ", data, shoff + i * shentsize) for i in range(shnum)]
    out = {}
    for _, kind, _, _, offset, size, link, _, _, entsize in sections:
        if kind != 4 or not entsize:   # SHT_RELA
            continue
        _, _, _, _, symoff, _, strlink, _, _, syment = sections[link]   # its symbols (.dynsym)
        stroff = sections[strlink][4]
        for at in range(offset, offset + size, entsize):
            where, info, _ = struct.unpack_from("<QQq", data, at)
            if info & 0xFFFFFFFF not in ELF_SLOTS[machine] or not info >> 32:
                continue
            name_at = stroff + struct.unpack_from("<I", data, symoff + (info >> 32) * syment)[0]
            name = data[name_at:data.index(b"\0", name_at)].decode("latin-1")
            if name in names:
                out[name] = where
    return out


def load_address(handle: int) -> int | None:
    """Where the dynamic linker put a library opened with this handle (its link map's
    l_addr), or None."""
    for lib in (None, "libdl.so.2"):
        try:
            dlinfo = ctypes.CDLL(lib).dlinfo
        except (OSError, AttributeError):
            continue
        dlinfo.argtypes, dlinfo.restype = [c_void_p, ctypes.c_int, c_void_p], ctypes.c_int
        link_map = c_void_p()
        if dlinfo(handle, 2, ctypes.byref(link_map)) == 0 and link_map.value:   # RTLD_DI_LINKMAP
            return ctypes.c_size_t.from_address(link_map.value).value
    return None


def _point(address: int, target: int) -> None:
    """Write a function's address into a GOT slot, making its page writable first (a
    library linked with full RELRO has it read-only by now)."""
    libc = ctypes.CDLL(None, use_errno=True)
    libc.mprotect.argtypes, libc.mprotect.restype = [c_void_p, c_size_t, ctypes.c_int], ctypes.c_int
    page = os.sysconf("SC_PAGE_SIZE")
    start = address & ~(page - 1)
    if libc.mprotect(start, address + 8 - start, 3) != 0:   # PROT_READ | PROT_WRITE
        raise OSError(ctypes.get_errno(), "mprotect refused the GOT")
    c_void_p.from_address(address).value = target


REVIVE_EVERY = 10   # frames between tries at a state after a reset (Core.restore)
QUIET = 0.002       # seconds of no CPU that say a core's own thread is done (Core._quiet)
QUIET_MOST = 1.0    # the longest Core._quiet waits


def _runnable(task: str) -> bool:
    """Whether a thread of this process is running or waiting to run (/proc's R)."""
    try:
        with open(f"/proc/self/task/{task}/stat") as f:
            return f.read().rsplit(")", 1)[1].split()[0] == "R"
    except (OSError, IndexError):
        return False


SPILL = 1 << 20   # a state this big or bigger is kept on disk, not in memory (Spill)


class Spill:
    """Big states kept in an unnamed temporary file instead of memory. A line keeps a state
    a second, and a DOS game that fills its 16 MB saves states of up to 11 MB: Liquid War's
    90 s walk kept 87 of them, 675 MB, and its child ran out of memory under the 768 MB cap
    (2026-12-16). A state under SPILL stays as it is. `keep` gives the state or a stand-in
    for it, which Core.restore takes as it takes the bytes; the file goes with the process."""

    def __init__(self, folder: str | Path | None = None):
        self.folder = folder
        self.file = None

    def keep(self, state: bytes):
        if len(state) < SPILL:
            return state
        if self.file is None:
            self.file = tempfile.TemporaryFile(prefix="picture-disc-states-", dir=self.folder)
        self.file.seek(0, os.SEEK_END)
        at = self.file.tell()
        self.file.write(state)
        return Spilled(self.file, at, len(state))


class Spilled:
    """A state in a Spill's file: its length is the state's, and bytes() reads it back."""
    __slots__ = ("file", "at", "size")

    def __init__(self, file, at: int, size: int):
        self.file, self.at, self.size = file, at, size

    def __len__(self) -> int:
        return self.size

    def __bytes__(self) -> bytes:
        self.file.seek(self.at)
        data = self.file.read(self.size)
        if len(data) != self.size:
            raise CoreError("a state kept on disk came back short")
        return data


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

    `pads` are the ports pad 1's buttons answer on (Fuse reads a cursor
    joystick on port 0 and a Kempston on port 1), and `wiring` names what is
    held whenever a pad button is (keys a Spectrum game may read for Right,
    such as k:p and k:d). `devices` plugs a port in as another kind of
    controller when the game is loaded (port -> libretro device id: DOSBox
    Pure's DOS joystick on port 1, for a game that needs one).
    """

    revive = 0      # frames to run after a reset when a state won't restore (restore)
    # Restore each state as soon as it is saved: DOSBox Pure runs on from a restored state
    # differently than from where it saved one (SaysWho's logo, 36 frames on), the same
    # every time, so the line runs on as every later restore of it will. And save, restore
    # or send a key only once its thread has finished its frame (_quiet).
    reload = False
    disks: Disks | None = None   # the core's disk control, when it gives one
    clock: int | None = None   # the pinned clock's moment at power on, once pinned (_pin)
    clock_rate = 60.0          # frames to a second of the pinned clock: run.boot sets the core's own rate

    def __init__(self, path: str | Path, directory: str | Path, options: dict[str, str] | None = None,
                 pads: tuple[int, ...] = (0,), wiring: dict[str, tuple[str, ...]] | None = None,
                 clock: int | None = None, devices: dict[int, int] | None = None):
        """`clock`, seconds since 1970, pins the clock the core reads from the host (time()
        and localtime()) to that moment at power on, running on with the frames run. It
        holds when `self.clock` is set; a core that doesn't import time() keeps the host's."""
        self.path = Path(path)
        self.pinned = dict(options or {})
        self.pads = tuple(pads)
        self.wiring = {b: tuple(names) for b, names in (wiring or {}).items()}
        self.devices = dict(devices or {})
        self.moved = (0, 0)   # how far the mouse moves this frame (move)
        self.held = False   # whether the last frame run held anything
        self.variables: dict[str, list[str]] = {}   # key -> values the core offers
        self.format = PIXEL_0RGB1555
        self.frame: Frame | None = None
        self.pressed: set[tuple[int, int, int]] = set()
        self._keyboard = None              # the core's key event callback, when it gives one
        self._down: set[int] = set()       # keys the core was last told are down
        self._second = False               # whether pad 2 is plugged in
        self.refused: set[int] = set()
        self.quirks = 0
        self.frames = 0
        self._directory = ctypes.create_string_buffer(str(directory).encode())
        self._values: dict[str, ctypes.Array] = {}
        self._game: GameInfo | None = None
        self._rom = None
        self._line = 0                  # frames run on this line: a state keeps its count
        self._now = 0                   # what the pinned time() answers
        try:
            self.lib = ctypes.CDLL(str(self.path))
        except OSError as e:
            raise CoreError(f"can't load core: {e}") from e
        if clock is not None:
            self._pin(clock)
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

    def _pin(self, moment: int) -> None:
        """Point the core's time() at the pinned clock and its localtime() at gmtime()
        (the module's notes). Nothing changes when the core imports no time() or its
        GOT can't be found."""
        slots = got_slots(self.path, ("time", "localtime"))
        base = load_address(self.lib._handle)
        if "time" not in slots or base is None or ctypes.sizeof(c_void_p) != 8:
            return
        self._time = TimeFn(self._seconds)   # kept alive while the core may call it
        _point(base + slots["time"], ctypes.cast(self._time, c_void_p).value)
        if "localtime" in slots:
            _point(base + slots["localtime"], ctypes.cast(ctypes.CDLL(None).gmtime, c_void_p).value)
        self.clock = self._now = moment

    def _seconds(self, out: int | None) -> int:
        """The core's time(): the pinned clock, which `_tick` moves on."""
        now = self._now
        if out:
            ctypes.c_int64.from_address(out).value = now
        return now

    def _tick(self, line: int) -> None:
        """The pinned clock before frame `line` of the line runs: whole seconds of frames
        at `clock_rate`. It moves only between frames, and only once the core's own thread
        has finished the last one (_quiet), so every run reads the same time on the
        same frame."""
        self._line = line
        now = self.clock + int((line - 1) / self.clock_rate)
        if now != self._now:
            if self.reload:
                self._quiet()
            self._now = now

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
            "retro_reset": ([], None),
            "retro_serialize_size": ([], c_size_t),
            "retro_serialize": ([c_void_p, c_size_t], c_bool),
            "retro_unserialize": ([c_void_p, c_size_t], c_bool),
            "retro_get_memory_data": ([c_uint], c_void_p),
            "retro_get_memory_size": ([c_uint], c_size_t),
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
            ctypes.cast(data, POINTER(ctypes.c_uint64))[0] = 1 << DEVICE_JOYPAD | 1 << DEVICE_MOUSE
        elif cmd == ENV_SET_KEYBOARD_CALLBACK:
            # A computer's core takes typed keys as events (VICE polls only its hotkeys).
            fn = ctypes.cast(data, POINTER(c_void_p))[0]
            self._keyboard = KeyboardEventFn(fn) if fn else None
        elif cmd == ENV_GET_DISK_CONTROL_INTERFACE_VERSION:
            ctypes.cast(data, POINTER(c_uint))[0] = 1   # the extended table, with labels
        elif cmd in (ENV_SET_DISK_CONTROL_INTERFACE, ENV_SET_DISK_CONTROL_EXT_INTERFACE):
            kind = DiskControlExt if cmd == ENV_SET_DISK_CONTROL_EXT_INTERFACE else DiskControl
            self.disks = Disks(ctypes.cast(data, POINTER(kind))[0]) if data else None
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
        device &= 0xFF
        if device == DEVICE_KEYBOARD:   # Fuse reads its keyboard on port 2
            return 1 if (0, device, id_) in self.pressed else 0
        if device == DEVICE_JOYPAD and id_ == JOYPAD_MASK:
            return sum(1 << b for p, d, b in self.pressed if p == port and d == DEVICE_JOYPAD)
        if device == DEVICE_MOUSE and id_ in (MOUSE_X, MOUSE_Y):
            return self.moved[id_] if port == 0 else 0
        return 1 if (port, device, id_) in self.pressed else 0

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
        self._game = GameInfo()
        self._game.path = str(fullpath or name).encode()
        if not self.need_fullpath:   # a core that reads the file gets no copy in memory
            self._rom = ctypes.create_string_buffer(rom, len(rom))
            self._game.data = ctypes.cast(self._rom, c_void_p)
            self._game.size = len(rom)
        if not self.lib.retro_load_game(ctypes.byref(self._game)):
            raise CoreError("core refused the game")
        self.lib.retro_set_controller_port_device(0, DEVICE_JOYPAD)
        for port, device in sorted(self.devices.items()):
            self.lib.retro_set_controller_port_device(port, device)
            self._second = self._second or port == 1

    def av_info(self) -> dict:
        av = SystemAvInfo()
        self.lib.retro_get_system_av_info(ctypes.byref(av))
        g = av.geometry
        return {"width": g.base_width, "height": g.base_height, "max_width": g.max_width,
                "max_height": g.max_height, "aspect": round(g.aspect_ratio, 4), "fps": av.timing.fps}

    def run(self, frames: int = 1, pressed: set[str] | frozenset[str] = frozenset()) -> None:
        """Run `frames` frames holding `pressed` (names `control` knows), and what the
        wiring holds with them. Pad 1's buttons answer on the ports in `pads`; a mouse
        move name moves the mouse that far on each of the frames; a disk swap ("d:2")
        holds the disk out (_swap)."""
        names = {n for b in pressed for n in (b, *self.wiring.get(b, ()))}
        self.pressed = {control(n) for n in names}
        self._swap()
        steps = [move(n) for n in names if n[:3] in ("m:x", "m:y")]
        moved = (max(-32768, min(32767, sum(x for x, _ in steps))), max(-32768, min(32767, sum(y for _, y in steps))))
        if not self._second and any(p == 1 for p, _, _ in self.pressed):
            # Pad 2 is plugged in the first time it's used, so a run that never uses it
            # goes as it always did.
            self.lib.retro_set_controller_port_device(1, DEVICE_JOYPAD)
            self._second = True
        if self.pads != (0,):
            self.pressed = {(q, d, i) for p, d, i in self.pressed
                            for q in (self.pads if (p, d) == (0, DEVICE_JOYPAD) else (p,))}
        self.held = bool(frames and self.pressed)
        if self.reload and (moved != self.moved or self._buttons() != self._last_buttons):
            # The core reads the pad and the mouse at the frame's start, and its thread may
            # still be running the last frame: let it finish first (_quiet).
            self._quiet()
        self.moved = moved
        self._last_buttons = self._buttons()
        if self._keyboard:
            keys = {i for p, d, i in self.pressed if d == DEVICE_KEYBOARD}
            if self.reload and keys != self._down:
                # DOSBox Pure's thread takes key events as it runs: let it finish its
                # frame first, so they land at the next frame's start (_quiet).
                self._quiet()
            for k in sorted(self._down - keys):
                self._keyboard(False, k, 0, 0)
            for k in sorted(keys - self._down):
                self._keyboard(True, k, k if k < 128 else 0, 0)
            self._down = keys
        for _ in range(frames):
            if self.clock is not None:
                self._tick(self._line + 1)
            self.lib.retro_run()
        self.pressed = set()
        self.moved = (0, 0)

    _last_buttons: frozenset = frozenset()

    def _swap(self) -> None:
        """A disk swap held ("d:2", control): the disk is out, the image named picked, for
        as long as it is held, and goes in on the first frame it isn't. A name past the
        images there are, or a core with no disk control, swaps nothing. Taken out of
        `pressed`, since the core is never asked for it."""
        want = [i for p, d, i in self.pressed if d == DEVICE_DISK]
        self.pressed = {c for c in self.pressed if c[1] != DEVICE_DISK}
        if self.disks is None:
            return
        if want:
            if self.disks.out and self.disks.index() == want[0] - 1:
                return
            self.disks.eject(want[0] - 1)
        elif self.disks.out:
            self.disks.insert()

    def _buttons(self) -> frozenset:
        """The pad and mouse buttons held now (not the keys, which go as events)."""
        return frozenset(c for c in self.pressed if c[1] != DEVICE_KEYBOARD)

    def ram(self) -> bytes | None:
        """A copy of the machine's main memory (libretro's SYSTEM_RAM), or None when the
        core doesn't share it."""
        size, data = self.lib.retro_get_memory_size(MEMORY_SYSTEM_RAM), self.lib.retro_get_memory_data(MEMORY_SYSTEM_RAM)
        return ctypes.string_at(data, size) if size and data else None

    def save(self) -> bytes:
        if self.reload:
            self._quiet()
        size = self.lib.retro_serialize_size()
        if not size:
            raise CoreError("core has no save states")
        buf = ctypes.create_string_buffer(size)
        if not self.lib.retro_serialize(buf, size):
            raise CoreError("core couldn't save a state")
        if self.reload and not self.lib.retro_unserialize(buf, size):
            raise CoreError("core couldn't restore the state it saved")
        if self.clock is not None:   # the pinned clock goes back with the state (restore)
            return buf.raw + self._line.to_bytes(8, "little")
        return buf.raw

    def _quiet(self) -> None:
        """Wait until the core's own threads are asleep (at most QUIET_MOST seconds): DOSBox
        Pure emulates a frame on its own thread after retro_run returns, and a state saved
        while it runs is saved wherever the thread was, which changes with the host's load,
        and so does every frame run from it. Read from /proc (Linux): a thread runnable,
        though not running, is still mid-frame. Elsewhere, until the process spends no CPU
        for QUIET seconds."""
        end = time.monotonic() + QUIET_MOST
        me = str(threading.get_native_id())
        try:
            tasks = [t for t in os.listdir("/proc/self/task") if t != me]
        except OSError:
            tasks = None
        while time.monotonic() < end:
            if tasks is not None:
                if not any(_runnable(t) for t in tasks):
                    return
                time.sleep(QUIET / 4)
                continue
            cpu = time.process_time()
            time.sleep(QUIET)
            if time.process_time() - cpu < QUIET / 10:
                return

    def restore(self, state: bytes | Spilled) -> None:
        """Go back to a saved state (its bytes, or a Spill's stand-in for them). When the
        last frame run held anything, one frame with nothing held is run first: a core may
        keep what is held outside its state (Fuse's keyboard matrix and joystick, which it
        changes only when the frontend's answer does), so a key down then would stay down
        after the restore, and the frames run from the state would not be the ones run
        from it before (GLAZX, 2026-12-15).

        With `revive`, a state that won't restore is tried again after a reset, every
        REVIVE_EVERY frames of the `revive` run from it: DOSBox Pure restores only while a
        program runs, so once a game quits to the DOS prompt nothing restores until the
        machine is started again and the game with it. The state restored is the whole
        machine, so where the reset got to doesn't matter."""
        if self.held:
            self.run(1)
        state = bytes(state)
        line = None
        if self.clock is not None:   # save() put the line's frame count after the core's state
            state, line = state[:-8], int.from_bytes(state[-8:], "little")
        buf = ctypes.create_string_buffer(state, len(state))
        if self.reload:
            self._quiet()
        restored = self.lib.retro_unserialize(buf, len(state))
        if not restored and self.revive:
            self.lib.retro_reset()
            for f in range(1, self.revive + 1):
                self.run(1)
                if f % REVIVE_EVERY == 0 and self.lib.retro_unserialize(buf, len(state)):
                    restored = True
                    break
        if not restored:
            raise CoreError("core couldn't restore a state")
        if line is not None:
            self._line = line
            self._now = self.clock + int(max(0, line - 1) / self.clock_rate)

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
