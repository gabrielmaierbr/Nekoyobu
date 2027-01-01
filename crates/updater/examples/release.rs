//! Prepara um lançamento. Ver `tools/release.ps1`.
//!
//! ```text
//! release key <chave>                          cria a chave, se ainda não existir
//! release sign <chave> <versão> <pasta> <programa do Windows> <AppImage> <servidor do Windows> \
//!     <servidor do Linux> <pasta .app do Mac> <outros arquivos>…    `-` no lugar do que ainda falta
//! release android <chave> <neko.json> <apk>     junta o app de Android a uma descrição já feita
//! release docker <pacote> <compose.yml> <outros arquivos>…
//! ```

use std::error::Error;
use std::fs;
use std::path::Path;

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use nekoyobu_updater::{Contents, KEY, Manifest, Release, System, hex, pack};

/// O que vai com o servidor, além do programa.
const KIT: &str = "apps/server/docker";
/// E com o programa do Mac.
const MAC_KIT: &str = "apps/desktop/mac";
/// E com o do Windows: quem toca a rádio. Vem de `tools/aeri.py`.
const AERI: &str = "dist/aeri/Aeri";

/// A primeira que sabe instalar um pacote com o nome de hoje.
const FROM: &str = "0.20.0";

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["key", key] => {
            if !Path::new(key).exists() {
                let pair = Ed25519KeyPair::generate()?;
                fs::write(key, pair.to_pkcs8v1()?.as_ref())?;
            }
            println!("{}", hex(open(key)?.public_key().as_ref()));
        }
        ["android", key, news, apk] => {
            let pair = open(key)?;
            let mut manifest: Manifest = serde_json::from_slice(&fs::read(news)?)?;
            manifest.android = Some(Contents::of(Path::new(apk))?);
            let text = serde_json::to_vec_pretty(&manifest)?;
            fs::write(format!("{news}.sig"), pair.sign(&text))?;
            fs::write(news, text)?;
            println!("{} com o app de Android", manifest.version);
        }
        ["docker", package, compose, ref others @ ..] => {
            let others: Vec<_> = others.iter().map(Path::new).collect();
            pack(
                &System::Server.folder(&brand::NOW),
                Path::new(compose),
                &others,
                Path::new(package),
            )?;
            println!("{package}");
        }
        [
            "sign",
            key,
            version,
            folder,
            windows,
            linux,
            server,
            linux_server,
            mac,
            ref others @ ..,
        ] => {
            let pair = open(key)?;
            if hex(pair.public_key().as_ref()) != KEY.trim() {
                return Err("esta não é a chave que os programas já distribuídos aceitam".into());
            }
            let folder = Path::new(folder);
            let others: Vec<_> = others.iter().map(Path::new).collect();
            let build = |system: System,
                         program: &str|
             -> Result<_, Box<dyn Error + Send + Sync>> {
                let (program, package) =
                    (Path::new(program), folder.join(system.package(&brand::NOW, version)));
                let name = system.program(&brand::NOW);
                if system != System::Mac && program.file_name() != Some(name.as_ref()) {
                    return Err(format!("o programa precisa se chamar {name}").into());
                }
                let kit: &[&str] = match system {
                    System::Server => &["LEIA-ME.txt", "atualizar.bat"],
                    System::LinuxServer => &[
                        "LEIA-ME.txt",
                        "instalar.sh",
                        "atualizar.sh",
                        "update.sh",
                        "actualizar.sh",
                    ],
                    // A primeira abertura no Mac precisa de uns passos.
                    System::Mac => &["LEIA-ME.txt"],
                    System::Windows | System::Linux => &[],
                };
                let from = if system == System::Mac { MAC_KIT } else { KIT };
                let mut kit: Vec<_> = kit.iter().map(|name| Path::new(from).join(name)).collect();
                if system == System::Windows {
                    let options = fs::read_to_string("apps/desktop/Cargo.toml")?;
                    let is_wanted = options.contains("default = [\"aeri\"]");
                    let has_it = Path::new(AERI).join("ytm-rs.exe").is_file();
                    if is_wanted != has_it {
                        return Err("o Aeri não confere: rode python tools/aeri.py".into());
                    }
                    if is_wanted {
                        kit.push(AERI.into());
                    }
                }
                let mut others = others.clone();
                others.extend(kit.iter().map(std::path::PathBuf::as_path));
                // O que já saiu antes continua o mesmo arquivo: refeito, teria outra data dentro.
                if !package.exists() {
                    pack(&system.folder(&brand::NOW), program, &others, &package)?;
                }
                println!("{}", package.display());
                let program = match system {
                    System::Mac => &program.join("Contents").join("MacOS").join(brand::NOW.name),
                    _ => program,
                };
                Ok(Release::of(program, &package)?)
            };
            let (windows, server) =
                (build(System::Windows, windows)?, build(System::Server, server)?);
            // Sem um, `-`: o lançamento sai sem ele, que pode vir depois, com a mesma versão.
            let some = |system, program: &str| {
                (program != "-").then(|| build(system, program)).transpose()
            };
            let linux = some(System::Linux, linux)?;
            let linux_server = some(System::LinuxServer, linux_server)?;
            let mac = some(System::Mac, mac)?;
            let manifest = Manifest {
                from: Some(FROM.to_owned()),
                mac,
                ..Manifest::new(version, windows, linux, Some(server), linux_server)
            };
            let text = serde_json::to_vec_pretty(&manifest)?;
            let name = brand::NOW.manifest;
            fs::write(folder.join(format!("{name}.sig")), pair.sign(&text))?;
            fs::write(folder.join(name), text)?;
        }
        _ => {
            return Err("uso: release key <chave> | \
                 sign <chave> <versão> <pasta> <programa do Windows> <AppImage> <servidor> <servidor do Linux> <Nekoyobu.app ou -> <outros>… | \
                 docker <pacote> <compose.yml> <outros>…"
                .into());
        }
    }
    Ok(())
}

fn open(key: &str) -> Result<Ed25519KeyPair, Box<dyn Error + Send + Sync>> {
    Ok(Ed25519KeyPair::from_pkcs8(&fs::read(key)?)?)
}
