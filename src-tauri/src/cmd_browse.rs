//! "Browse servers": the Cfx.re list, downloaded at most every 10 minutes and searched here, so the UI only gets
//! the page it shows.

use crate::state::Shared;
use chrono::{DateTime, Utc};
use fclient_core::browse::{self, ListedServer, Page, Query};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tauri::State;

const CACHE_FOR: Duration = Duration::from_secs(10 * 60);

type Cached = Option<(Instant, DateTime<Utc>, Arc<Vec<ListedServer>>)>;

/// The last download. The lock is held while downloading, so concurrent calls share one download.
static LIST: LazyLock<tokio::sync::Mutex<Cached>> = LazyLock::new(|| tokio::sync::Mutex::new(None));

#[tauri::command]
pub async fn browse_servers(shared: State<'_, Shared>, query: Query, refresh: bool) -> Result<Page, String> {
    let (list, fetched_at) = {
        let mut cache = LIST.lock().await;
        let fresh = cache.as_ref().is_some_and(|(at, _, _)| at.elapsed() < CACHE_FOR);
        if refresh || !fresh {
            match browse::fetch(&shared.http).await {
                Ok(list) => *cache = Some((Instant::now(), Utc::now(), Arc::new(list))),
                Err(e) if cache.is_some() => log::warn!("Server list refresh failed, keeping the older list: {e}"),
                Err(e) => return Err(e),
            }
        }
        let (_, at, list) = cache.as_ref().expect("list was just loaded");
        (list.clone(), *at)
    };
    Ok(browse::query(&list, &query, fetched_at))
}
