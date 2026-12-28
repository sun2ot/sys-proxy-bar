#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrayStatus {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Error,
}

impl TrayStatus {
    pub fn from_route(system: bool, tun: bool, failed: bool) -> Self {
        if failed {
            return Self::Error;
        }
        if system || tun {
            return Self::Connected;
        }
        Self::Disconnected
    }

    pub fn argb(self) -> &'static [u8; 32 * 32 * 4] {
        match self {
            Self::Disconnected => include_bytes!("../assets/icons/tray-disconnected.argb"),
            Self::Connecting => include_bytes!("../assets/icons/tray-connecting.argb"),
            Self::Connected => include_bytes!("../assets/icons/tray-connected.argb"),
            Self::Error => include_bytes!("../assets/icons/tray-error.argb"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "未连接",
            Self::Connecting => "正在连接",
            Self::Connected => "已连接",
            Self::Error => "连接异常",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supplied_status_art_has_distinct_transparent_pixels() {
        use std::collections::HashSet;
        let mut variants = HashSet::new();
        for status in [
            TrayStatus::Disconnected,
            TrayStatus::Connecting,
            TrayStatus::Connected,
            TrayStatus::Error,
        ] {
            let pixels = status.argb();
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[0] == 0));
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[0] == 255));
            assert!(variants.insert(pixels));
        }
        assert_eq!(
            TrayStatus::from_route(false, false, false),
            TrayStatus::Disconnected
        );
        assert_eq!(
            TrayStatus::from_route(true, false, false),
            TrayStatus::Connected
        );
        assert_eq!(
            TrayStatus::from_route(false, true, false),
            TrayStatus::Connected
        );
        assert_eq!(
            TrayStatus::from_route(true, true, false),
            TrayStatus::Connected
        );
        assert_eq!(
            TrayStatus::from_route(false, false, true),
            TrayStatus::Error
        );
    }
}
