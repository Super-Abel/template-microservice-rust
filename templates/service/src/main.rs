//! The binary: read argv, hand over to the composition, turn a refusal into an exit code.

use infrastructure::settings::Settings;
use svc_template::composition;

#[tokio::main]
async fn main() {
    let settings = Settings::from_env();
    composition::init_tracing(&settings);
    let command = std::env::args().nth(1).unwrap_or_default();
    let result = if command == "migrate" {
        composition::migrate(&settings).await
    } else {
        composition::boot(settings).await
    };
    if let Err(reason) = result {
        eprintln!("refuse de demarrer: {reason}");
        std::process::exit(1);
    }
}
