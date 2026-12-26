//! Görüntüleyiciler. Öncelikler QuickLook'unkiler: Resim 0, Video −3, Arşiv −5, Metin −5,
//! Bilgi kartı en son. Eşit öncelikte kayıt sırası geçerli (arşiv metinden önce).

pub mod archive;
/// (not in `all`: made for two files, see `LookManager::compare`)
pub mod compare;
pub(crate) mod code_syntax;
pub mod csv;
pub mod document;
pub mod email;
pub mod font;
pub mod hex;
pub mod image;
pub mod info;
pub mod markdown;
/// The mpv player (Windows: mpv draws into a child window). Not in `all` yet - the transport row is still being
/// finished, and until then the program's own video viewer opens films.
#[cfg(target_os = "windows")]
pub mod mpv_player;
pub mod pdf;
pub mod rd_video;
pub mod text;
mod text_select;
pub mod video;
pub mod zoom;

use super::viewer::Viewer;

pub fn all() -> Vec<Box<dyn Viewer>> {
    vec![
        Box::new(image::ImageViewer::default()),
        // (the mpv player takes films when libmpv is beside the program; the program's own player keeps music and
        // stays the fallback, so a machine without the DLL loses nothing)
        #[cfg(target_os = "windows")]
        Box::new(mpv_player::MpvPlayerViewer::default()),
        Box::new(video::VideoViewer::default()),
        Box::new(pdf::PdfViewer::default()),
        // (before the archive viewer: a docx is a zip, and equal priorities go in this order)
        Box::new(document::DocumentViewer::default()),
        Box::new(archive::ArchiveViewer::default()),
        Box::new(markdown::MarkdownViewer::default()),
        Box::new(csv::CsvViewer::default()),
        Box::new(email::EmailViewer::default()),
        Box::new(font::FontViewer::default()),
        Box::new(hex::HexViewer::default()),
        Box::new(text::TextViewer::default()),
    ]
}

pub(crate) fn file_name(p: &std::path::Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned());
    crate::rtl::display_text(&name)
}
