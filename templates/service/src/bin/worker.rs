//! The outbox relay: the only process allowed to talk to the broker. A request inserts a
//! row and answers; this binary moves it, so a broker outage delays events instead of
//! failing writes.

use infrastructure::settings::Settings;
use svc_template::composition;

#[tokio::main]
async fn main() {
    let settings = Settings::from_env();
    composition::init_tracing(&settings);
    let store = match settings
        .validates_runtime()
        .and_then(|()| composition::outbox(&settings))
    {
        Ok(store) => store,
        Err(reason) => {
            eprintln!("relais refuse: {reason}");
            std::process::exit(1);
        }
    };
    tracing::info!(exchange = kit_messaging::EXCHANGE, "relais en ecoute");
    composition::relay_forever(&*store, &*composition::publisher(&settings)).await;
}
