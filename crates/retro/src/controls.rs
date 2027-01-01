//! Names for what a script or a picker holds: pad buttons, keys, the mouse and disk swaps.

pub const DEVICE_JOYPAD: u32 = 1;
pub const DEVICE_MOUSE: u32 = 2;
pub const DEVICE_KEYBOARD: u32 = 3;
pub const DEVICE_LIGHTGUN: u32 = 4;
pub const DEVICE_ANALOG: u32 = 5;
/// A disk swap is held like a button: "d:2" takes the disk out and picks the second
/// image (from 1, as sides are counted) while held, and puts it in on the first frame
/// it isn't (Core::run). Not a libretro device: the core is never asked for it.
pub const DEVICE_DISK: u32 = 0x100;
/// A modifier for key events ("mod:ctrl"), which the core is never asked for; its id is
/// libretro's RETROKMOD bit.
pub const DEVICE_MODIFIER: u32 = 0x101;

pub const JOYPAD_MASK: u32 = 256;
pub const MOUSE_X: u32 = 0;
pub const MOUSE_Y: u32 = 1;
pub const GUN_TRIGGER: u32 = 2;
pub const GUN_X: u32 = 13;
pub const GUN_Y: u32 = 14;
pub const GUN_AWAY: u32 = 15;
/// The most a mouse move name may move in one frame.
pub const MOVE_MOST: i32 = 4096;

/// RetroPad buttons by name (libretro's RETRO_DEVICE_ID_JOYPAD_*).
pub const BUTTONS: [(&str, u32); 16] = [
    ("b", 0),
    ("y", 1),
    ("select", 2),
    ("start", 3),
    ("up", 4),
    ("down", 5),
    ("left", 6),
    ("right", 7),
    ("a", 8),
    ("x", 9),
    ("l", 10),
    ("r", 11),
    ("l2", 12),
    ("r2", 13),
    ("l3", 14),
    ("r3", 15),
];

/// Keyboard keys by name that aren't a letter or digit (a letter or digit is its own
/// ASCII code), as libretro's RETROK codes: the left shift and control are a Spectrum's
/// Caps Shift and Symbol Shift in Fuse.
pub const KEYS: [(&str, u32); 53] = [
    ("return", 13),
    ("space", 32),
    ("comma", 44),
    // Characters a US keyboard shifts for, which AppleWin takes by their own code.
    ("asterisk", 42),
    ("plus", 43),
    ("colon", 58),
    ("question", 63),
    ("leftbracket", 91),
    ("rightbracket", 93),
    ("caret", 94),
    ("backquote", 96),
    ("tilde", 126),
    ("escape", 27),
    ("backspace", 8),
    ("up", 273),
    ("down", 274),
    ("right", 275),
    ("left", 276),
    ("f1", 282),
    ("f2", 283),
    ("f3", 284),
    ("f4", 285),
    ("f5", 286),
    ("f6", 287),
    ("f7", 288),
    ("f8", 289),
    ("f9", 290),
    ("f10", 291),
    ("tab", 9),
    ("quote", 39),
    ("minus", 45),
    ("period", 46),
    ("slash", 47),
    ("semicolon", 59),
    ("equals", 61),
    ("backslash", 92),
    ("delete", 127),
    ("capslock", 301),
    ("insert", 277),
    ("home", 278),
    ("end", 279),
    ("pageup", 280),
    ("pagedown", 281),
    // The number pad, where MAME keeps a SAM's F0 to F9.
    ("kp0", 256),
    ("kp1", 257),
    ("kp2", 258),
    ("kp3", 259),
    ("kp4", 260),
    ("kp5", 261),
    ("kp6", 262),
    ("kp7", 263),
    ("kp8", 264),
    ("kp9", 265),
];
const SHIFTS: [(&str, u32); 4] = [("shift", 304), ("rshift", 303), ("ctrl", 306), ("alt", 308)];

/// The analog sticks' directions, in the order of a stick Control's id: the left stick's
/// four, then the right's.
pub const STICKS: [&str; 8] = ["ls:up", "ls:down", "ls:left", "ls:right", "rs:up", "rs:down", "rs:left", "rs:right"];

/// What a held name stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Control {
    pub port: u32,
    pub device: u32,
    pub id: u32,
}

fn button(name: &str) -> Option<u32> {
    BUTTONS.iter().find(|(n, _)| *n == name).map(|(_, id)| *id)
}

fn key(name: &str) -> Option<u32> {
    let b = name.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) {
        return Some(b[0] as u32);
    }
    KEYS.iter().chain(SHIFTS.iter()).find(|(n, _)| *n == name).map(|(_, id)| *id)
}

/// What a held name stands for: a RetroPad button is pad 1's ("b"); "2:b" is pad 2's;
/// "k:s" the keyboard's S key; "mod:ctrl" and "mod:shift" mark the keys pressed with them
/// as pressed with Ctrl or Shift (AppleWin reads these from the key event alone; "k:ctrl"
/// stays a key of its own, so that takes made before don't change); "m:click" and "m:rclick" the mouse's buttons; "m:x12" and
/// "m:y-8" move the mouse that far each frame they are held, and stand for its X or Y
/// axis; "g:120,80" aims the light gun in port 1 at that pixel of the picture and "g:fire"
/// pulls its trigger; "d:2" swaps in the second disk image; "ls:up" and "rs:left" push pad
/// 1's left or right analog stick all the way. None when the name is none of these.
pub fn control(name: &str) -> Option<Control> {
    let c = |port, device, id| Some(Control { port, device, id });
    if let Some(k) = name.strip_prefix("k:") {
        return c(0, DEVICE_KEYBOARD, key(k)?);
    }
    if let Some(id) = STICKS.iter().position(|s| *s == name) {
        return c(0, DEVICE_ANALOG, id as u32);
    }
    if let Some(m) = name.strip_prefix("m:") {
        return match m {
            "click" => c(0, DEVICE_MOUSE, 2),
            "rclick" => c(0, DEVICE_MOUSE, 3),
            _ => {
                let (dx, _) = moves(name)?;
                c(0, DEVICE_MOUSE, if dx != 0 { MOUSE_X } else { MOUSE_Y })
            }
        };
    }
    if let Some(g) = name.strip_prefix("g:") {
        let id = if g == "fire" { GUN_TRIGGER } else { aim(name).map(|_| GUN_X)? };
        return c(1, DEVICE_LIGHTGUN, id);
    }
    if let Some(b) = name.strip_prefix("2:") {
        return c(1, DEVICE_JOYPAD, button(b)?);
    }
    if let Some(m) = name.strip_prefix("mod:") {
        return c(
            0,
            DEVICE_MODIFIER,
            match m {
                "shift" => 1,
                "ctrl" => 2,
                _ => return None,
            },
        );
    }
    if let Some(d) = name.strip_prefix("d:") {
        let b = d.as_bytes();
        let ok = matches!(b.len(), 1 | 2) && (b'1'..=b'9').contains(&b[0]) && b[1..].iter().all(u8::is_ascii_digit);
        return if ok { c(0, DEVICE_DISK, d.parse().ok()?) } else { None };
    }
    c(0, DEVICE_JOYPAD, button(name)?)
}

/// How far a mouse move name ("m:x12", "m:y-8") moves the mouse in a frame: (dx, dy).
/// None for anything else, or a move past MOVE_MOST.
pub fn moves(name: &str) -> Option<(i32, i32)> {
    let rest = name.strip_prefix("m:")?;
    let axis = rest.get(..1)?;
    let amount = &rest[1..];
    let digits = amount.strip_prefix('-').unwrap_or(amount);
    let b = digits.as_bytes();
    if !(axis == "x" || axis == "y") || b.is_empty() || !(b'1'..=b'9').contains(&b[0]) || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n: i64 = amount.parse().ok()?;
    if n.abs() > MOVE_MOST as i64 {
        return None;
    }
    Some(if axis == "x" { (n as i32, 0) } else { (0, n as i32) })
}

/// The pixel of the picture a light gun name ("g:120,80") aims at. None for anything else.
pub fn aim(name: &str) -> Option<(u32, u32)> {
    let (x, y) = name.strip_prefix("g:")?.split_once(',')?;
    let number = |s: &str| (s.len() <= 4 && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok());
    Some((number(x)??, number(y)??))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(control("b"), Some(Control { port: 0, device: DEVICE_JOYPAD, id: 0 }));
        assert_eq!(control("2:start"), Some(Control { port: 1, device: DEVICE_JOYPAD, id: 3 }));
        assert_eq!(control("k:s").map(|c| c.id), Some(b's' as u32));
        assert_eq!(control("k:f1").map(|c| c.id), Some(282));
        assert_eq!(control("k:shift").map(|c| c.id), Some(304));
        assert_eq!(control("k:rshift").map(|c| c.id), Some(303));
        assert_eq!(control("k:plus").map(|c| c.id), Some(43));
        assert_eq!(control("mod:ctrl").map(|c| (c.device, c.id)), Some((DEVICE_MODIFIER, 2)));
        assert_eq!(control("k:leftbracket").map(|c| c.id), Some(91));
        assert_eq!(control("k:caret").map(|c| c.id), Some(94));
        assert_eq!(control("k:backquote").map(|c| c.id), Some(96));
        assert_eq!(control("k:tilde").map(|c| c.id), Some(126));
        assert_eq!(control("m:click").map(|c| c.id), Some(2));
        assert_eq!(control("m:x12").map(|c| c.id), Some(MOUSE_X));
        assert_eq!(control("m:y-8").map(|c| c.id), Some(MOUSE_Y));
        assert_eq!(control("d:2"), Some(Control { port: 0, device: DEVICE_DISK, id: 2 }));
        for bad in [
            "d:0", "d:x", "d:", "d:100", "k:nope", "m:wheel", "k:F1", "m:x0", "m:x4097", "m:z1", "q", "2:k", "k:", "m:x-0", "m:x01", "g:",
            "g:5", "g:-1,5", "g:1,2,3", "g:up",
        ] {
            assert_eq!(control(bad), None, "{bad}");
        }
        assert_eq!(control("g:fire"), Some(Control { port: 1, device: DEVICE_LIGHTGUN, id: GUN_TRIGGER }));
        assert_eq!((control("g:120,80").map(|c| c.id), aim("g:120,80")), (Some(GUN_X), Some((120, 80))));
        assert_eq!(moves("m:x-4096"), Some((-4096, 0)));
        assert_eq!((moves("m:x12"), moves("m:y-8")), (Some((12, 0)), Some((0, -8))));
        assert_eq!(control("m:rclick").map(|c| (c.device, c.id)), Some((DEVICE_MOUSE, 3)));
        for bad in ["m:x", "m:x0", "m:z3", "m:x1.5", "m:x99999", "k:x3"] {
            assert_eq!(moves(bad), None, "{bad}");
        }
    }
}
