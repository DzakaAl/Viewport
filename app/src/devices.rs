//! Device preset schema and the built-in library (data lives in `devices/*.json`).

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Iphone,
    AndroidPhone,
    Ipad,
    AndroidTablet,
    LaptopSmall,
    LaptopStandard,
    LaptopLarge,
    LaptopHidpi,
    Chromebook,
    Desktop,
    DesktopQhd,
    DesktopUltrawide,
    #[serde(rename = "desktop-4k5k")]
    Desktop4k5k,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Verification {
    Verified,
    Estimated,
    #[default]
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Device,
    #[default]
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePreset {
    pub id: String,
    #[serde(default)]
    pub kind: Kind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    pub category: Category,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_year: Option<u16>,
    /// CSS pixels in the default orientation. Never physical pixels.
    pub viewport: Size,
    pub dpr: f64,
    /// Physical screen pixels, kept separate from the CSS viewport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<Size>,
    #[serde(default)]
    pub default_orientation: Orientation,
    #[serde(default)]
    pub touch: bool,
    #[serde(default)]
    pub mobile: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default)]
    pub verification: Verification,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

impl DevicePreset {
    /// CSS viewport for the requested orientation.
    pub fn viewport_for(&self, o: Orientation) -> Size {
        let Size { width, height } = self.viewport;
        let portrait = Size {
            width: width.min(height),
            height: width.max(height),
        };
        let landscape = Size {
            width: portrait.height,
            height: portrait.width,
        };
        if width == height {
            return self.viewport;
        }
        match o {
            Orientation::Portrait => portrait,
            Orientation::Landscape => landscape,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("id and name are required".into());
        }
        let ok = |v: u32| (200..=8192).contains(&v);
        if !ok(self.viewport.width) || !ok(self.viewport.height) {
            return Err(format!(
                "viewport must be between 200 and 8192 CSS px (got {}x{})",
                self.viewport.width, self.viewport.height
            ));
        }
        if !(0.5..=5.0).contains(&self.dpr) {
            return Err(format!("dpr must be between 0.5 and 5 (got {})", self.dpr));
        }
        Ok(())
    }
}

const SOURCES: &[&str] = &[
    include_str!("../../devices/apple.json"),
    include_str!("../../devices/android.json"),
    include_str!("../../devices/tablets.json"),
    include_str!("../../devices/laptops.json"),
    include_str!("../../devices/desktops.json"),
];

/// Built-in presets, parsed once.
pub fn builtin() -> &'static [DevicePreset] {
    static ALL: OnceLock<Vec<DevicePreset>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        for src in SOURCES {
            let list: Vec<DevicePreset> = serde_json::from_str(src).expect("invalid built-in device JSON");
            all.extend(list);
        }
        all
    })
}

pub fn find_builtin(id: &str) -> Option<DevicePreset> {
    builtin().iter().find(|d| d.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn builtin_presets_are_valid_and_unique() {
        let mut ids = HashSet::new();
        for d in builtin() {
            d.validate().unwrap_or_else(|e| panic!("{}: {e}", d.id));
            assert!(ids.insert(d.id.clone()), "duplicate id {}", d.id);
            if let (Some(screen), Kind::Device) = (d.screen, d.kind) {
                let w = (d.viewport.width.min(d.viewport.height) as f64 * d.dpr).round() as i64;
                let sw = screen.width.min(screen.height) as i64;
                assert!(
                    (w - sw).abs() <= 4 || d.verification != Verification::Verified,
                    "{}: verified preset has screen {} != viewport*dpr {}",
                    d.id,
                    sw,
                    w
                );
            }
        }
        assert!(builtin().len() >= 20);
    }

    #[test]
    fn orientation_swaps_dimensions() {
        let d = builtin().iter().find(|d| d.mobile).unwrap();
        let p = d.viewport_for(Orientation::Portrait);
        let l = d.viewport_for(Orientation::Landscape);
        assert!(p.height > p.width);
        assert_eq!((p.width, p.height), (l.height, l.width));
    }
}
