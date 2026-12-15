use neverlight_mail_core::search::SearchOrder;

use super::{App, BgResult, Lane, Phase};

impl App {
    pub(super) fn spawn_search(&mut self) {
        let query = self.search_query.clone();
        let account_id = self.active_account_id();
        let lane_epoch = self.start_lane(Lane::Search);
        self.phase = Phase::Searching;
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        let handle = tokio::spawn(async move {
            let result = cache
                .search(account_id, query, SearchOrder::Newest)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::SearchResults { lane_epoch, result });
        });
        self.register_lane_task(Lane::Search, handle);
    }

    pub(super) fn exit_search(&mut self) {
        self.search_active = false;
        self.search_query.clear();
        // Reload current folder (the rows are search hits, not its threads)
        self.threads.clear();
        self.close_conversation();
        self.spawn_load_threads();
    }
}
