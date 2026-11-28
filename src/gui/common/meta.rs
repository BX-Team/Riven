use std::time::Duration;

use riven_sources::Cache;

pub fn game_meta() -> riven_sources::GameMeta {
    let meta = riven_sources::GameMeta::new(riven_sources::client());
    match riven_sync::data_dir() {
        Some(dir) => meta.with_cache(Cache::new(
            dir.join("cache").join("api"),
            Duration::from_secs(3600),
        )),
        None => meta,
    }
}
