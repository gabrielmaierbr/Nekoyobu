//! Liga o FFmpeg e a libass, que `tools/film.py` deixa em `dist/film`. Sem eles, o programa sai do mesmo
//! jeito e toca só o que o Windows abre.

use std::path::Path;

/// As do vcpkg podem ter o nome com ou sem `lib`.
const PARTS: [&str; 11] = [
    "avformat",
    "avcodec",
    "swscale",
    "swresample",
    "avutil",
    "ass",
    "dav1d",
    "harfbuzz",
    "freetype",
    "fribidi",
    "z",
];
const SYSTEM: [&str; 9] =
    ["bcrypt", "user32", "gdi32", "ole32", "advapi32", "dwrite", "strmiids", "mfuuid", "shell32"];

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_film)");
    println!("cargo::rerun-if-changed=src/film.c");
    println!("cargo::rerun-if-env-changed=NEKO_FILM");
    let root = std::env::var("NEKO_FILM")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/film/windows").into());
    let root = Path::new(&root);
    println!("cargo::rerun-if-changed={}", root.join("versao.txt").display());
    let is_windows = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|it| it == "msvc");
    if !is_windows || !root.join("lib").is_dir() {
        return;
    }
    println!("cargo::rustc-cfg=has_film");
    cc::Build::new()
        .file("src/film.c")
        .include(root.join("include"))
        .static_crt(true)
        .opt_level(2)
        .flag("/std:c17")
        .flag("/utf-8")
        .warnings(false)
        .compile("nekoyobu_film");
    println!("cargo::rustc-link-search=native={}", root.join("lib").display());
    let found: Vec<String> = std::fs::read_dir(root.join("lib"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|it| it.file_name().to_str().map(str::to_owned))
        .collect();
    let bare = |name: &str| {
        let name = name.strip_suffix(".lib").or_else(|| name.strip_suffix(".a")).unwrap_or(name);
        name.strip_prefix("lib").unwrap_or(name).to_owned()
    };
    for part in PARTS.iter().chain(&["png16", "zlib", "zs", "brotlidec", "brotlicommon", "bz2"]) {
        if let Some(file) = found.iter().find(|it| bare(it) == *part) {
            println!("cargo::rustc-link-lib=static:+verbatim={file}");
        }
    }
    for part in SYSTEM {
        println!("cargo::rustc-link-lib={part}");
    }
}
