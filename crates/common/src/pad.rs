//! INPUT: per-game input route and logical controller names.
//! OUTPUT: a single destination shared by the platform and engine adapters.
//! POS: common input policy. Do not infer touch support from the device model.
#![forbid(unsafe_code)]
use crate::host_api::HostApiV0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Native,
    Off,
    Tck,
    Touch,
}

pub const BUTTONS: [&str; 15] = [
    "a", "b", "x", "y", "select", "guide", "start", "l3", "r3", "l1", "r1", "up", "down", "left",
    "right",
];

impl Route {
    pub fn read(host: &HostApiV0) -> Self {
        let mode = host.config_string(c"input.mode", 32);
        let controller = host.config_bool(c"input.controller", true);
        // Auto uses the title's declared capabilities. Loading a touch library
        // alone cannot establish that it owns the active gameplay controls.
        let hint = if mode.as_deref() == Some("auto") && !controller {
            host.config_string(c"input.adapter", 32)
        } else {
            None
        };
        Self::resolve(mode.as_deref(), controller, hint.as_deref())
    }
    fn resolve(mode: Option<&str>, native: bool, hint: Option<&str>) -> Self {
        match if mode == Some("auto") { hint } else { mode } {
            Some("tck") => Self::Tck,
            Some("touch") => Self::Touch,
            Some("native") => Self::Native,
            _ if native => Self::Native,
            _ => Self::Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Route::*;
    #[test]
    fn opt_in_routes_preserve_legacy_and_prefer_native() {
        assert_eq!(Native, super::Route::resolve(None, true, None));
        assert_eq!(Off, super::Route::resolve(None, false, None));
        assert_eq!(Tck, super::Route::resolve(Some("tck"), true, None));
        assert_eq!(
            Touch,
            super::Route::resolve(Some("auto"), false, Some("touch"))
        );
        assert_eq!(Native, super::Route::resolve(Some("native"), false, None));
        assert_eq!(Off, super::Route::resolve(Some("bad"), false, None));
    }
}
