//! Casing's theme reads the system's fonts on Windows and macOS. Linux has no single place nor name for them: the first
//! family found here is used, else egui's own.

/// Regular and semibold of each family, the closest to Segoe UI first.
#[cfg(target_os = "linux")]
const FAMILIES: [[&str; 2]; 5] = [
    ["/usr/share/fonts/opentype/inter/Inter-Regular.otf", "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf"],
    ["/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf"],
    ["/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/noto/NotoSans-SemiBold.ttf"],
    ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"],
    ["/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf", "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf"],
];

/// Call it after `ui::theme::apply`.
#[cfg(target_os = "linux")]
pub fn add_system_fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    use egui::{FontData, FontFamily};
    let found = FAMILIES.iter().find_map(|[regular, semibold]| Some((std::fs::read(regular).ok()?, std::fs::read(semibold).ok()?)));
    let Some((regular, semibold)) = found else { return };
    let first_of = |family| vec![InsertFontFamily { family, priority: FontPriority::Highest }];
    ctx.add_font(FontInsert::new("system", FontData::from_owned(regular), first_of(FontFamily::Proportional)));
    ctx.add_font(FontInsert::new("system-semibold", FontData::from_owned(semibold), first_of(FontFamily::Name("semibold".into()))));
}

#[cfg(not(target_os = "linux"))]
pub fn add_system_fonts(_ctx: &egui::Context) {}
