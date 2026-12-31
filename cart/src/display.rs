//! The dimensions offered to a cartridge and the filter for its final picture.
use super::Manifest;
use serde::{Deserialize, Serialize};

/// Values match ZeusScaling in web.h. Zero restores the manifest choice.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[repr(u8)]
#[serde(rename_all = "lowercase")]
pub enum Scaling {
    Integer = 1,
    Point,
    #[default]
    Bilinear,
    Bicubic,
    Fsr1,
}

impl Scaling {
    pub fn from_code(value: u32) -> Option<Self> {
        use Scaling::*;
        [Integer, Point, Bilinear, Bicubic, Fsr1]
            .into_iter()
            .find(|&s| s as u32 == value)
    }

    pub(super) fn from_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::IntoDeserializer;
        Self::deserialize(String::deserialize(d)?.into_deserializer())
    }

    pub(super) fn is_default(&self) -> bool {
        *self == Self::Bilinear
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AspectRatio(u32, u32);

impl Default for AspectRatio {
    fn default() -> Self {
        Self(16, 9)
    }
}

impl From<AspectRatio> for String {
    fn from(a: AspectRatio) -> Self {
        format!("{}:{}", a.0, a.1)
    }
}

impl TryFrom<String> for AspectRatio {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        const ERROR: &str = "aspect ratio must be a ratio from 16:9 through 32:9";
        let (w, h) = value.split_once(':').ok_or(ERROR)?;
        let part = |s: &str| {
            s.parse::<u32>()
                .ok()
                .filter(|&n| n > 0 && s.bytes().all(|b| b.is_ascii_digit()))
                .ok_or(ERROR)
        };
        let (w, h) = (part(w)?, part(h)?);
        if !(16 * u64::from(h)..=32 * u64::from(h)).contains(&(9 * u64::from(w))) {
            return Err(ERROR);
        }
        Ok(Self(w, h))
    }
}

impl AspectRatio {
    // A missing preference is valid, but an explicit null is not a ratio.
    pub(super) fn optional<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Self>, D::Error> {
        Self::deserialize(d).map(Some)
    }
}

pub(super) fn sharpness() -> f32 {
    0.5
}
pub(super) fn default_sharpness(value: &f32) -> bool {
    *value == sharpness()
}

impl Manifest {
    /// A fixed aspect is independent of the drawable, including on a
    /// narrower screen. Otherwise follow the display up to the declared cap.
    pub fn picture_size(&self, preset_height: u32, output: (u32, u32)) -> (u32, u32) {
        let h = self.render_height.unwrap_or(preset_height);
        if let Some(AspectRatio(a, b)) = self.aspect_ratio {
            let width = (u64::from(h) * u64::from(a) + u64::from(b) / 2) / u64::from(b);
            return (width as u32, h);
        }
        let (w, y) = (u64::from(output.0), u64::from(output.1));
        let (w, y) = if y == 0 || w * 9 < y * 16 {
            (16, 9)
        } else {
            (w, y)
        };
        let AspectRatio(a, b) = self.max_aspect_ratio.unwrap_or_default();
        let limit = u64::from(h) * u64::from(a) / u64::from(b);
        let width = (u64::from(h) * w + y / 2) / y;
        (width.min(limit) as u32, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn manifest(extra: Value) -> anyhow::Result<Manifest> {
        let mut game = json!({"version":3,"id":"demo","entry":"game.wasm","age":0,"title":"Demo"});
        game.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let m: Manifest = serde_json::from_value(game)?;
        m.check()?;
        Ok(m)
    }

    #[test]
    fn dimensions_and_defaults() {
        let old = manifest(json!({})).unwrap();
        assert_eq!(old.picture_size(720, (5120, 1440)), (1280, 720));
        let encoded = serde_json::to_value(old).unwrap();
        for key in ["scaling", "aspectRatio", "maxAspectRatio", "renderHeight", "fsrSharpness"] {
            assert!(encoded.get(key).is_none());
        }
        let wide = manifest(json!({"maxAspectRatio":"32:9"})).unwrap();
        for (output, w) in [
            ((0, 0), 1280),
            ((1024, 768), 1280),
            ((3440, 1440), 1720),
            ((3840, 1600), 1728),
            ((2560, 1080), 1707),
            ((5120, 1440), 2560),
            ((u32::MAX, 1), 2560),
        ] {
            assert_eq!(wide.picture_size(720, output), (w, 720));
        }
        assert_eq!(wide.picture_size(2160, (7680, 2160)), (7680, 2160));
        let retro =
            manifest(json!({"maxAspectRatio":"43:18","renderHeight":360,"scaling":"integer"}))
                .unwrap();
        assert_eq!(retro.picture_size(1080, (5120, 1440)), (860, 360));
        assert_eq!(retro.scaling, Scaling::Integer);
        assert_eq!(
            serde_json::to_value(retro).unwrap()["maxAspectRatio"],
            "43:18"
        );
    }

    #[test]
    fn fixed_picture_ignores_display_and_survives_packing() {
        for (aspect, width) in [("16:9", 1280), ("43:18", 1720), ("64:27", 1707), ("32:9", 2560)] {
            let game = manifest(json!({"aspectRatio":aspect, "renderHeight":720})).unwrap();
            let encoded = serde_json::to_value(&game).unwrap();
            assert_eq!(encoded["aspectRatio"], aspect);
            assert!(encoded.get("maxAspectRatio").is_none());
            let game: Manifest = serde_json::from_value(encoded).unwrap();
            for output in [(0, 0), (1920, 1080), (3440, 1440), (5120, 1440)] {
                assert_eq!(game.picture_size(360, output), (width, 720));
            }
        }
    }

    #[test]
    fn display_contract() {
        for (i, name) in ["integer", "point", "bilinear", "bicubic", "fsr1"]
            .into_iter()
            .enumerate()
        {
            let m = manifest(json!({"scaling":name,"fsrSharpness":0.75})).unwrap();
            assert_eq!(Some(m.scaling), Scaling::from_code(i as u32 + 1));
            assert_eq!(m.fsr_sharpness, 0.75);
        }
        for invalid in [
            json!({"renderHeight":0}),
            json!({"renderHeight":2161}),
            json!({"aspectRatio":"32:9", "maxAspectRatio":"16:9"}),
            json!({"aspectRatio":"1:0"}),
            json!({"aspectRatio":null}),
            json!({"maxAspectRatio":null}),
            json!({"maxAspectRatio":"1:0"}),
            json!({"maxAspectRatio":"4:3"}),
            json!({"maxAspectRatio":"33:9"}),
            json!({"maxAspectRatio":3}),
            json!({"fsrSharpness":1.1}),
            json!({"fsrSharpness":-0.01}),
            json!({"scaling":"linear"}),
            json!({"scaling":{"point":null}}),
        ] {
            assert!(manifest(invalid).is_err());
        }
    }
}
