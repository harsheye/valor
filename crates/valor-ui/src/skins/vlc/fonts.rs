use egui::{Context, FontData, FontDefinitions, FontFamily, FontId};

pub const FAMILY_INTER_LIGHT: &str = "VlcInterLight";
pub const FAMILY_INTER_REGULAR: &str = "VlcInterRegular";
pub const FAMILY_INTER_MEDIUM: &str = "VlcInterMedium";
pub const FAMILY_INTER_SEMI_BOLD: &str = "VlcInterSemiBold";
pub const FAMILY_INTER_BOLD: &str = "VlcInterBold";
pub const FAMILY_DM_MONO: &str = "VlcDMMonoRegular";

pub fn inter_light(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_INTER_LIGHT.into()))
}

pub fn inter_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_INTER_REGULAR.into()))
}

pub fn inter_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_INTER_MEDIUM.into()))
}

pub fn inter_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_INTER_SEMI_BOLD.into()))
}

pub fn inter_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_INTER_BOLD.into()))
}

pub fn dm_mono_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_DM_MONO.into()))
}

/// Register bundled static Inter (Light/Regular/Medium/SemiBold/Bold) and
/// DM Mono (Regular) weights into an existing `FontDefinitions` without
/// clobbering other app font families.
pub fn register_into(defs: &mut FontDefinitions) {
    let entries: &[(&str, &[u8])] = &[
        (
            FAMILY_INTER_LIGHT,
            include_bytes!("../../../assets/fonts/Inter-Light.ttf"),
        ),
        (
            FAMILY_INTER_REGULAR,
            include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
        ),
        (
            FAMILY_INTER_MEDIUM,
            include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
        ),
        (
            FAMILY_INTER_SEMI_BOLD,
            include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
        ),
        (
            FAMILY_INTER_BOLD,
            include_bytes!("../../../assets/fonts/Inter-Bold.ttf"),
        ),
        (
            FAMILY_DM_MONO,
            include_bytes!("../../../assets/fonts/DMMono-Regular.ttf"),
        ),
    ];

    let base_fallback: Vec<String> = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    for &(family, bytes) in entries {
        defs.font_data
            .entry(family.to_owned())
            .or_insert_with(|| FontData::from_static(bytes).into());
        let mut chain = Vec::with_capacity(1 + base_fallback.len());
        chain.push(family.to_owned());
        chain.extend(base_fallback.iter().cloned());
        defs.families.insert(FontFamily::Name(family.into()), chain);
    }
}

/// Install VLC design fonts on the given egui context (idempotent).
/// Ensures `cnx_theme` fonts remain intact as well.
pub fn install_vlc_fonts(ctx: &Context) {
    let flag_id = egui::Id::unique("vlc_fonts_installed_v1");
    if ctx.data(|d| d.get_temp::<bool>(flag_id)).unwrap_or(false) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(flag_id, true));

    // Delegate through `install_cnx_fonts` first if not yet run so both sets
    // of font families share a single `FontDefinitions` update.
    crate::cnx_theme::install_cnx_fonts(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlc_font_families_register_cleanly() {
        let mut defs = FontDefinitions::default();
        register_into(&mut defs);
        for name in [
            FAMILY_INTER_LIGHT,
            FAMILY_INTER_REGULAR,
            FAMILY_INTER_MEDIUM,
            FAMILY_INTER_SEMI_BOLD,
            FAMILY_INTER_BOLD,
            FAMILY_DM_MONO,
        ] {
            assert!(defs.font_data.contains_key(name), "missing font data {name}");
            assert!(
                defs.families.contains_key(&FontFamily::Name(name.into())),
                "missing font family {name}"
            );
        }
    }
}
