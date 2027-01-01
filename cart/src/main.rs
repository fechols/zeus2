use anyhow::{Context, Result, bail};
mod film;
use std::path::Path;

const USAGE: &str = "usage: zeus-cart new [--lang c|cpp|rust|js] <dir>  start a game
       zeus-cart build <dir> [--debug]         build Rust with optional symbols, or pack JS
       zeus-cart dev <dir> [-- options]        run and reload a Rust or JavaScript project
       zeus-cart pack <dir> -o <game.zcart> [--level N] [--jobs N]
           Zstd level 1-22 (default 1), up to N workers (default all physical cores)
       zeus-cart film <source> -o <movie.mkv> [--audio LANG=FILE]... [--subtitles LANG=FILE]... [--copy-video]
       zeus-cart vector <art.svg> -o <art.zvg> compile an SVG drawing for the vector device
       zeus-cart validate <game.zcart>        check a cartridge as the console will
       zeus-cart --version";
const MAIN: &str = include_str!("starter.c");
/// A folder to start a game in: its source, and what is packed.
fn new(dir: &Path, lang: &str) -> Result<()> {
    anyhow::ensure!(matches!(lang, "c" | "cpp" | "rust" | "js"), "{USAGE}");
    let sdk = if lang == "rust" {
        // Beside the packer, or two folders up in the SDK download, where
        // each platform's packer has a folder of its own under bin/.
        let exe = std::env::current_exe()?;
        let folder = exe.parent().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sdk/rust");
        let root = [folder.join("sdk/rust"), folder.join("../../sdk/rust")]
            .into_iter()
            .find(|p| p.is_dir())
            .unwrap_or(source);
        Some(
            std::env::var_os("ZEUS_SDK")
                .map(|p| Path::new(&p).join("rust"))
                .unwrap_or(root)
                .canonicalize()?,
        )
    } else {
        None
    };
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let id: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase();
    anyhow::ensure!(
        !id.is_empty() && id.len() <= 116,
        "use 1 to 116 ASCII letters or digits in the game's folder name"
    );
    anyhow::ensure!(!dir.exists(), "{} is there already", dir.display());
    std::fs::create_dir_all(dir.join("game"))?;
    std::fs::write(dir.join(".gitignore"), "/.zeus/\n/game/main.wasm\n")?;
    if lang=="js" {
        std::fs::write(dir.join("game/main.js"), include_str!("starter.js"))?;
        let manifest=serde_json::json!({"version":3,"kind":"js","entry":"main.js","age":0,"id":format!("org.example.{id}"),"title":name});
        std::fs::write(dir.join("game/manifest.json"),serde_json::to_string_pretty(&manifest)?)?;
        std::fs::write(dir.join("zeus.d.ts"),include_str!("../../sdk/js/zeus.d.ts"))?;
        println!("Run zeus-cart dev {}",dir.display());
        return Ok(());
    }
    let entry = match lang {
        "cpp" => "main.cpp",
        "rust" => "src/lib.rs",
        _ => "main.c",
    };
    if let Some(sdk) = sdk {
        std::fs::create_dir(dir.join("src"))?;
        std::fs::create_dir(dir.join(".cargo"))?;
        let sdk = sdk.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
        std::fs::write(
            dir.join("Cargo.toml"),
            format!(
                r#"[package]
name = "game_{id}"
version = "0.1.0"
edition = "2024"

[lib]
name = "game"
crate-type = ["cdylib"]

[dependencies]
zeus = {{ path = {sdk:?} }}

[workspace]
"#
            ),
        )?;
        std::fs::write(dir.join(".cargo/wasm64.sh"),include_str!("rust64.sh").replace("@SDK@", &sdk))?;
        std::fs::write(dir.join(".cargo/config.toml"), include_str!("game-config.toml"))?;
        std::fs::write(dir.join(".gitignore"), "/target/\n/.zeus/\n/game/main.wasm\n")?;
        std::fs::write(dir.join(entry), include_str!("starter.rs"))?;
    } else {
        std::fs::write(
            dir.join(entry),
            if lang == "cpp" {
                include_str!("starter.cpp")
            } else {
                MAIN
            },
        )?;
    }
    let manifest = format!(
        "{{\n  \"version\": 3,\n  \"id\": \"org.example.{id}\",\n  \"title\": {},\n  \"age\": 0,\n  \"entry\": \"main.wasm\"\n}}\n",
        serde_json::to_string(name)?
    );
    let manifest = if std::env::var("ZEUS_TARGET").as_deref()==Ok("wasm64"){
        manifest.replace("\"version\": 3,", "\"version\": 3,\n  \"kind\": \"wasm64\",")
    }else{manifest};
    std::fs::write(dir.join("game/manifest.json"), manifest)?;
    let d = dir.display();
    if lang == "rust" {
        println!("Created {d}. Run zeus-cart dev \"{d}\" or zeus-cart build \"{d}\".");
        return Ok(());
    }
    println!(
        "{d}/{entry} and {d}/game/manifest.json are written. To build, play and reload on every save, from the Zeus 2 checkout in a POSIX shell:\n  sh sdk/dev.sh \"{d}\"\nOr by hand:\n  sh sdk/build.sh -o \"{d}/game/main.wasm\" \"{d}/{entry}\"\n  zeus-cart pack \"{d}/game\" -o {id}.zcart\n  zeus2 {id}.zcart"
    );
    Ok(())
}

fn pack_args<'a>(args: &[&'a str]) -> Result<(&'a str, &'a str, zeus_cart::PackOptions)> {
    let (mut dir, mut out) = (None, None);
    let mut options = zeus_cart::PackOptions::default();
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        match arg {
            "-o" if out.is_none() => out = Some(args.next().context(USAGE)?),
            "--level" => options.level = args.next().context(USAGE)?.parse().context("invalid --level")?,
            "--jobs" => options.jobs = args.next().context(USAGE)?.parse().context("invalid --jobs")?,
            path if dir.is_none() && !path.starts_with('-') => dir = Some(path),
            _ => bail!(USAGE),
        }
    }
    Ok((dir.context(USAGE)?, out.context(USAGE)?, options))
}

/// An SVG drawing compiled to the triangles the console draws: the same
/// compiler the console runs on SVG a game makes while it plays.
fn vector(svg: &Path, out: &Path) -> Result<()> {
    let source = std::fs::read(svg).with_context(|| format!("cannot read {}", svg.display()))?;
    let mesh = zeus_vector::compile(&source).map_err(|e| anyhow::anyhow!("{}: {e}", svg.display()))?;
    let file = mesh.to_file().map_err(anyhow::Error::msg)?;
    std::fs::write(out, &file).with_context(|| format!("cannot write {}", out.display()))?;
    println!("{}  {} triangles, {} parts, {} bytes", out.display(), mesh.indices.len() / 3, mesh.parts.len(), file.len());
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (file, m) = match args[..] {
        ["pack", ref args @ ..] => {
            let (dir, out, options) = pack_args(args)?;
            (out, zeus_cart::pack_with_options(Path::new(dir), Path::new(out), options)?)
        }
        ["new", dir] => return new(Path::new(dir), "c"),
        ["new", "--lang", lang, dir] | ["new", dir, "--lang", lang] => return new(Path::new(dir), lang),
        ["film", ref args @ ..] => return film::run(args),
        ["vector", svg, "-o", out] | ["vector", "-o", out, svg] => return vector(Path::new(svg), Path::new(out)),
        ["build", dir] => return build(Path::new(dir), false),
        ["build", dir, "--debug"] => return build(Path::new(dir), true),
        ["dev", dir] => return dev(Path::new(dir), &[]),
        ["dev", dir, "--", ref options @ ..] => return dev(Path::new(dir), options),
        ["--help" | "-h" | "help"] => {
            println!("{USAGE}");
            return Ok(());
        }
        ["--version" | "-V"] => {
            println!("zeus-cart {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        ["validate", cart] => (cart, zeus_cart::validate(Path::new(cart))?),
        _ => bail!(USAGE),
    };
    println!("{}  {}  {file}", m.id, m.title);
    Ok(())
}

#[test]
fn pack_defaults_and_overrides() -> Result<()> {
    let (dir, out, defaults) = pack_args(&["game", "-o", "game.zcart"])?;
    assert_eq!((dir, out), ("game", "game.zcart"));
    assert_eq!(defaults.level, 1);
    assert!(defaults.jobs >= 1);
    let (_, _, options) = pack_args(&["--level", "7", "-o", "game.zcart", "game", "--jobs", "1"])?;
    assert_eq!((options.level, options.jobs), (7, 1));
    assert!(pack_args(&["game", "-o", "game.zcart", "--jobs"]).is_err());
    assert!(pack_args(&["game", "-o", "game.zcart", "--unknown"]).is_err());
    Ok(())
}

fn build(dir: &Path, debug: bool) -> Result<()> {
    let manifest: zeus_cart::Manifest = serde_json::from_slice(&std::fs::read(dir.join("game/manifest.json"))?)?;
    if manifest.kind == zeus_cart::Kind::Js {
        anyhow::ensure!(!debug, "JavaScript includes source already, launch with --inspect");
        std::fs::create_dir_all(dir.join(".zeus"))?;
        zeus_cart::pack(&dir.join("game"), &dir.join(".zeus/game.zcart"))?;
        return Ok(());
    }
    build_rust(dir, manifest.kind == zeus_cart::Kind::Wasm64, debug)?;
    if debug {
        let file = dir.join("game/main.wasm");
        let wasm = std::fs::read(&file)?;
        let symbols = dir.join(".zeus/game.debug.wasm");
        std::fs::create_dir_all(dir.join(".zeus"))?;
        let mut stripped = Vec::new();
        let mut previous = 0;
        let mut info = false;
        let mut code = false;
        for section in wasmparser::Parser::new(0).parse_all(&wasm) {
            let section = section?;
            if matches!(section, wasmparser::Payload::CodeSectionStart { .. }) {
                code = true;
            }
            if let Some((_, range)) = section.as_section() {
                let end = usize::try_from(range.end)?;
                if let wasmparser::Payload::CustomSection(s) = &section
                    && s.name().starts_with(".debug_")
                {
                    anyhow::ensure!(code, "DWARF precedes code, unable to preserve file offsets");
                    info |= s.name() == ".debug_info";
                    if previous == 0 {
                        stripped.extend_from_slice(&wasm[..8]);
                    }
                } else {
                    stripped.extend_from_slice(&wasm[previous..end]);
                }
                previous = end;
            }
        }
        anyhow::ensure!(info, "Rust emitted no DWARF");
        std::fs::write(&symbols, wasm)?;
        std::fs::write(file, stripped)?;
        zeus_cart::pack(&dir.join("game"), &dir.join(".zeus/game.zcart"))?;
        println!("Symbols in {}", symbols.display());
    }
    Ok(())
}

fn build_rust(dir: &Path, wide: bool, debug: bool) -> Result<()> {
    let mut command = std::process::Command::new(if wide { "bash" } else { "cargo" });
    if debug {
        command
            .env("CARGO_PROFILE_RELEASE_DEBUG", "2")
            .env("CARGO_PROFILE_RELEASE_STRIP", "none")
            .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "0");
    }
    if wide {
        let status = command.arg(".cargo/wasm64.sh").current_dir(dir).status()?;
        anyhow::ensure!(
            status.success(),
            "Rust wasm64 build failed. Run tools/setup-rust64.sh in Linux or WSL"
        );
        return Ok(());
    }
    let status = command
        .current_dir(dir)
        .args(["build", "--release", "--target-dir", "target"])
        .status()?;
    anyhow::ensure!(
        status.success(),
        "Cargo failed. Install the target with rustup target add wasm32-wasip1-threads"
    );
    std::fs::copy(
        dir.join("target/wasm32-wasip1-threads/release/game.wasm"),
        dir.join("game/main.wasm"),
    )?;
    Ok(())
}

fn dev(dir: &Path, options: &[&str]) -> Result<()> {
    use std::{process::Command, time::Duration};
    let dir = dir.canonicalize()?;
    let out = dir.join(".zeus");
    std::fs::create_dir_all(&out)?;
    let cart = out.join("game.zcart");
    let rebuild = || -> Result<()> {
        let manifest:zeus_cart::Manifest=serde_json::from_slice(&std::fs::read(dir.join("game/manifest.json"))?)?;
        if manifest.kind!=zeus_cart::Kind::Js {build_rust(&dir,manifest.kind==zeus_cart::Kind::Wasm64,false)?;}
        zeus_cart::pack_with_manifest(&dir.join("game"), &cart)?;
        Ok(())
    };
    let snapshot = || {
        walkdir::WalkDir::new(&dir)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| !matches!(e.file_name().to_str(), Some(".git" | "target" | ".zeus")))
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file() && e.file_name() != "main.wasm")
            .map(|e| (e.path().to_owned(), e.metadata().ok().and_then(|m| m.modified().ok())))
            .collect::<Vec<_>>()
    };
    rebuild()?;
    // The player beside the packer, or else the one on PATH: the SDK
    // download has no player in it.
    let name = format!("zeus2{}", std::env::consts::EXE_SUFFIX);
    let bin = std::env::current_exe()?.with_file_name(&name);
    let mut player = Command::new(if bin.is_file() { bin } else { name.into() })
        .arg(&cart)
        .args(["--watch", "--dev-saves", "--data"])
        .arg(out.join("data"))
        .args(options)
        .spawn()?;
    let mut prev = snapshot();
    loop {
        if let Some(status) = player.try_wait()? {
            anyhow::ensure!(status.success(), "Zeus exited with {status}");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
        let next = snapshot();
        if next != prev {
            prev = next;
            if let Err(e) = rebuild() {
                eprintln!("Build failed, keeping the previous cartridge. {e:#}")
            }
        }
    }
}
