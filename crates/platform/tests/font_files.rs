//! Every font file in the repository must sit beside its licence file.

use std::path::{Path, PathBuf};

#[test]
fn the_licence_check_finds_a_lone_font() {
    let dir = std::env::temp_dir().join(format!("hg_font_check_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("x.ttf"), b"x").unwrap();
    assert_eq!(fonts_without_licence(&dir), vec![dir.join("x.ttf")]);
    std::fs::write(dir.join("OFL.txt"), b"licence").unwrap();
    assert!(fonts_without_licence(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_bundled_font_file_has_its_licence_beside_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lone = fonts_without_licence(&root);
    assert!(lone.is_empty(), "fonts without a licence beside them: {lone:?}");
}

/// Every `.ttf/.otf/.ttc` under `root` whose folder has no file named `OFL*` or `LICENSE*`.
/// Skips `target`, `.git` and any `build` folder.
fn fonts_without_licence(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(root, &mut out);
    out.sort();
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut fonts = Vec::new();
    let mut has_licence = false;
    for e in read.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !matches!(name.as_str(), "target" | ".git" | "build") {
                walk(&path, out);
            }
            continue;
        }
        if name.starts_with("OFL") || name.starts_with("LICENSE") {
            has_licence = true;
        }
        let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
        if matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
            fonts.push(path);
        }
    }
    if !has_licence {
        out.extend(fonts);
    }
}
