//! Grid Studio launcher.
//!
//! Starts the loopback server, opens the authenticated URL in the default
//! browser and serves until the process is terminated. The Studio is the
//! product; this binary accepts no operator commands.

use grid_model::demo;
use grid_studio::ServerConfig;

fn main() {
    let network = match demo::studio_demo() {
        Ok(network) => network,
        Err(error) => {
            eprintln!("Grid could not build the demo network: {error}");
            std::process::exit(1);
        }
    };
    let port = std::env::var("GRID_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(0);
    let open_browser = std::env::var("GRID_NO_OPEN")
        .map(|v| v != "1")
        .unwrap_or(true);
    let config = ServerConfig {
        port,
        open_browser,
        token: None,
    };
    match grid_studio::server::start(network, config) {
        Ok(handle) => {
            println!("Grid Studio: {}", handle.url());
            handle.wait();
        }
        Err(error) => {
            eprintln!("Grid Studio failed to start: {error}");
            std::process::exit(1);
        }
    }
}
