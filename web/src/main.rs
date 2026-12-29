mod comparison;
mod features;
mod icons;
mod page;
mod preview;
mod release;
mod styles;

use std::io;
use std::path::Path;
use std::{env, fs};

use axum::Router;
use tower_http::services::ServeDir;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn build(root: &Path, dist: &Path, sites: bool) -> io::Result<()> {
    let source = release::source_dir(root, VERSION);
    let downloads = dist.join("downloads");
    release::prepare(&source, &downloads, sites)?;
    let files = page::Downloads::read(&downloads, sites)?;

    let assets = dist.join("assets");
    fs::create_dir_all(&assets)?;
    for entry in fs::read_dir(root.join("assets"))? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), assets.join(entry.file_name()))?;
        }
    }

    fs::write(dist.join("style.css"), styles::stylesheet())?;
    fs::write(dist.join("index.html"), page::render(&files).into_string())?;
    println!("Hotovo: {}", dist.join("index.html").display());
    Ok(())
}

fn export_sites(root: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir(destination)?;
    build(root, &destination.join("dist"), true)?;
    let hosting = root.join(".openai/hosting.json");
    if hosting.try_exists()? {
        fs::create_dir(destination.join(".openai"))?;
        fs::copy(hosting, destination.join(".openai/hosting.json"))?;
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let root = Path::new(ROOT);
    let dist = root.join("dist");
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd] if cmd == "build" => return build(root, &dist, false),
        [cmd, dir] if cmd == "sites" => return export_sites(root, Path::new(dir)),
        [] => {}
        [cmd] if cmd == "serve" => {}
        _ => {
            return Err(io::Error::other(
                "Použití: bitwave-web [serve | build | sites <nová složka>]",
            ));
        }
    }

    build(root, &dist, false)?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:4188").await?;
    let app = Router::new().fallback_service(ServeDir::new(dist));
    println!("http://{}/  (ukončení přes Ctrl+C)", listener.local_addr()?);
    axum::serve(listener, app).await
}
