use anyhow::{Result, bail};
use std::path::Path;

const USAGE: &str = "usage: zeus-cart new <dir>                     start a game: a folder with main.c and game/manifest.json
       zeus-cart pack <dir> -o <game.zcart>   check the folder and write it as one cartridge
       zeus-cart validate <game.zcart>        check a cartridge as the console will
       zeus-cart --version";
const MAIN: &str = include_str!("starter.c");
/// A folder to start a game in: its source, and what is packed.
fn new(dir: &Path) -> Result<()> {
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let id: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    anyhow::ensure!(!id.is_empty() && id.len() <= 116, "use 1 to 116 ASCII letters or digits in the game's folder name");
    anyhow::ensure!(!dir.exists(), "{} is there already", dir.display());
    std::fs::create_dir_all(dir.join("game"))?;
    std::fs::write(dir.join(".gitignore"), "/.zeus/\n/game/main.wasm\n")?;
    std::fs::write(dir.join("main.c"), MAIN)?;
    let manifest = format!(
        "{{\n  \"version\": 3,\n  \"id\": \"org.example.{id}\",\n  \"title\": {},\n  \"age\": 0,\n  \"entry\": \"main.wasm\"\n}}\n",
        serde_json::to_string(name)?
    );
    std::fs::write(dir.join("game/manifest.json"), manifest)?;
    let d = dir.display();
    println!("{d}/main.c and {d}/game/manifest.json are written. To build, play and reload on every save, from the Zeus 2 checkout in a POSIX shell:\n  sh sdk/dev.sh \"{d}\"\nOr by hand:\n  sh sdk/build.sh -o \"{d}/game/main.wasm\" \"{d}/main.c\"\n  zeus-cart pack \"{d}/game\" -o {id}.zcart\n  zeus2 {id}.zcart");
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (file, m) = match args[..] {
        ["pack", dir, "-o", out] | ["pack", "-o", out, dir] => {
            (out, zeus_cart::pack_with_manifest(Path::new(dir), Path::new(out))?)
        }
        ["new", dir] => return new(Path::new(dir)),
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
