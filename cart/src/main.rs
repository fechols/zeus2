use anyhow::{Result, bail};
use std::path::Path;

const USAGE: &str = "usage: zeus-cart new <dir>\n       zeus-cart pack <dir> -o <game.zcart>\n       zeus-cart validate <game.zcart>";
const MAIN: &str = r#"#include <stdio.h>
#include <web.h>

static void frame(double milliseconds) {
    (void)milliseconds;
    /* Draw here, then ask for the frame after this one. */
    requestAnimationFrame(frame);
}

int main(void) {
    printf("hello\n");
    requestAnimationFrame(frame);
    return 0; /* main sets up and returns: the console calls `frame` */
}
"#;
/// A folder to start a game in: its source, and what is packed.
fn new(dir: &Path) -> Result<()> {
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let id: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    anyhow::ensure!(!id.is_empty(), "the folder's name gives the game its: letters or digits, please");
    anyhow::ensure!(!dir.exists(), "{} is there already", dir.display());
    std::fs::create_dir_all(dir.join("game"))?;
    std::fs::write(dir.join("main.c"), MAIN)?;
    let manifest = format!(
        "{{\n  \"version\": 2,\n  \"id\": \"org.example.{id}\",\n  \"title\": {},\n  \"age\": 0,\n  \"entry\": \"main.wasm\"\n}}\n",
        serde_json::to_string(name)?
    );
    std::fs::write(dir.join("game/manifest.json"), manifest)?;
    let d = dir.display();
    println!("{d}/main.c and {d}/game/manifest.json are written. To build, pack and play:\n  sdk/build.sh -o \"{d}/game/main.wasm\" \"{d}/main.c\"\n  zeus-cart pack \"{d}/game\" -o {id}.zcart\n  zeus2 {id}.zcart");
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let file = match args[..] {
        ["pack", dir, "-o", out] | ["pack", "-o", out, dir] => {
            zeus_cart::pack(Path::new(dir), Path::new(out))?;
            out
        }
        ["new", dir] => return new(Path::new(dir)),
        ["validate", cart] => cart,
        _ => bail!(USAGE),
    };
    let m = zeus_cart::validate(Path::new(file))?;
    println!("{}  {}  {file}", m.id, m.title);
    Ok(())
}
