//! Bakes the assets into the binary and packs larger text files individually.
//!
//! Parsing happens here, once, instead of on every start of the app. It also means that a broken
//! theme or word list fails the build and not the user.

use std::{
    error::Error,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

#[allow(dead_code)]
#[path = "src/common/art.rs"]
mod art;
#[path = "src/common/colorscheme.rs"]
mod colorscheme;
#[allow(dead_code)]
#[path = "src/common/quote.rs"]
mod quote;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/common/art.rs");
    println!("cargo:rerun-if-changed=src/common/colorscheme.rs");
    println!("cargo:rerun-if-changed=assets/themes");
    println!("cargo:rerun-if-changed=assets/languages");
    println!("cargo:rerun-if-changed=src/common/quote.rs");
    println!("cargo:rerun-if-changed=assets/ascii");
    println!("cargo:rerun-if-changed=assets/quotes");

    let mut code = String::new();
    bake_themes(&mut code)?;
    bake_languages(&mut code)?;
    bake_ascii(&mut code)?;
    bake_quotes(&mut code)?;

    let out_dir = PathBuf::from(std::env::var("OUT_DIR")?);
    fs::write(out_dir.join("assets.rs"), code)?;
    Ok(())
}

/// Returns the name and content of all files in the directory, sorted by name ignoring case.
fn read_assets(kind: &str, extension: &str) -> Result<Vec<(String, String)>> {
    let mut assets = Vec::new();
    for entry in fs::read_dir(Path::new("assets").join(kind))? {
        let path = entry?.path();
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        if !path.is_file() || file_name.starts_with('.') {
            continue;
        }
        if let Some(name) = file_name.strip_suffix(extension) {
            // A Windows checkout may use CRLF. Quote separators and the text
            // embedded in the executable should be the same on every platform.
            let content = fs::read_to_string(&path)?.replace("\r\n", "\n");
            assets.push((name.to_string(), content));
        }
    }
    assets.sort_by_cached_key(|(name, _)| (name.to_lowercase(), name.clone()));
    Ok(assets)
}

/// All names in one string and all colors in one array: a table of slices would need to be
/// relocated on startup, which costs time and memory that is not shared.
fn bake_themes(code: &mut String) -> Result<()> {
    let mut names = Vec::new();
    let mut colors = Vec::new();
    for (name, scheme) in read_assets("themes", "")? {
        colors.push(colorscheme::parse(&scheme).map_err(|err| format!("theme {name}: {err}"))?);
        names.push(name);
    }
    let count = colorscheme::COLOR_COUNT;
    writeln!(code, "static THEME_NAMES: &str = {:?};", names.join("\n"))?;
    writeln!(
        code,
        "static THEME_COLORS: [[[u8; 3]; {count}]; {}] = {colors:?};",
        colors.len()
    )?;
    Ok(())
}

/// Every language becomes a list of words, one per line.
fn bake_languages(code: &mut String) -> Result<()> {
    let mut languages = read_assets("languages", ".json")?;
    for (name, content) in &mut languages {
        let language: serde_json::Value =
            serde_json::from_str(content).map_err(|err| format!("language {name}: {err}"))?;
        let words: Vec<&str> = language["words"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|word| word.as_str())
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .collect();
        if words.is_empty() || words.iter().any(|word| word.contains('\n')) {
            return Err(format!("language {name}: not a list of words").into());
        }
        *content = words.join("\n");
    }
    bake_text(code, "LANGUAGES", languages)
}

fn bake_quotes(code: &mut String) -> Result<()> {
    let mut files = read_assets("quotes", ".txt")?;
    for (name, quotes) in &mut files {
        quotes.truncate(quotes.trim_end().len());
        quote::check(quotes).map_err(|err| format!("quotes {name}: {err}"))?;
    }
    bake_text(code, "QUOTES", files)
}

fn bake_ascii(code: &mut String) -> Result<()> {
    let files = read_assets("ascii", ".txt")?;
    for (name, text) in &files {
        art::Picture::parse(text).map_err(|err| format!("ascii art {name}: {err}"))?;
    }
    bake_text(code, "ASCII_ARTS", files)
}

/// Pack files independently. When this saves less than half a KiB, leave the text
/// ready to use without allocating a second copy. This includes the default word list.
fn bake_text(code: &mut String, table: &str, files: Vec<(String, String)>) -> Result<()> {
    writeln!(code, "static {table}: [(&str, Text); {}] = [", files.len())?;
    for (name, text) in files {
        let bytes = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 9);
        if text.len().saturating_sub(bytes.len()) < 512 {
            writeln!(code, "({name:?}, Text::Plain({text:?})),")?;
        } else {
            let size = text.len();
            writeln!(
                code,
                "({name:?}, Text::packed(b\"{}\", {size})),",
                bytes.escape_ascii()
            )?;
        }
    }
    writeln!(code, "];")?;
    Ok(())
}
