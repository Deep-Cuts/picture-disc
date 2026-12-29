//! Keys a dump needs held while it boots.

use super::Script;
use crate::systems::System;

/// The key an MSX disk's name says to hold while it boots (TOSEC's "Hold Control During
/// Boot": with the second drive off, the game has the memory it needs).
pub(super) fn boot_hold(system: &System, name: &str) -> Option<&'static str> {
    if !system.id.starts_with("msx") {
        return None;
    }
    let name = name.to_ascii_lowercase();
    [("hold control during boot", "k:ctrl"), ("hold left shift during boot", "k:shift")]
        .into_iter()
        .find(|(said, _)| name.contains(said))
        .map(|(_, key)| key)
}

pub(super) fn only_holds_boot(s: &Script) -> bool {
    s.options.contains_key(retro::BOOT_HOLD) && s.inputs.is_empty() && s.title.is_none() && s.snaps.is_none() && !s.beside
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_msx_name_says_which_key_boots_it() {
        let hold = |id, name| super::boot_hold(crate::systems::get(id).expect("system"), name);
        assert_eq!(hold("msx", "Enemy (EU - Hold Control During Boot).dsk"), Some("k:ctrl"));
        assert_eq!(hold("msx2", "Game (NL - Hold Left Shift During Boot).rom"), Some("k:shift"));
        assert_eq!(hold("msx", "Enemy (EU).dsk"), None);
        assert_eq!(hold("zx", "Enemy (Hold Control During Boot).dsk"), None);
    }
}
