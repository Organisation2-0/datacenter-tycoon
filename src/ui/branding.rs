//! Logo „DcT“ im Spiel (Hauptmenü). Das Bild liegt als rohe RGBA-Daten (256×256) im Programm,
//! erzeugt von `tools/make_logo.py`; so braucht das Spiel keinen Bild-Decoder und keine Dateien.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

const LOGO_RGBA: &[u8] = include_bytes!("../../assets/branding/dct-logo-256.rgba");

#[derive(Resource)]
pub struct Branding {
    pub logo: Handle<Image>,
}

pub struct BrandingPlugin;

impl Plugin for BrandingPlugin {
    fn build(&self, app: &mut App) {
        // Sofort anlegen (nicht erst beim Start): Das Hauptmenü wird schon beim Betreten des
        // Anfangszustands gebaut.
        let image = Image::new(
            Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
            TextureDimension::D2,
            LOGO_RGBA.to_vec(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        let logo = app.world_mut().resource_mut::<Assets<Image>>().add(image);
        app.insert_resource(Branding { logo });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn logo_data_has_the_expected_size() {
        assert_eq!(super::LOGO_RGBA.len(), 256 * 256 * 4);
    }
}
