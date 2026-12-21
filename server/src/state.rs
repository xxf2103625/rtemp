use std::sync::Arc;

use crate::config::Config;
use crate::repo::UserStore;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub users: Arc<UserStore>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        Self {
            config: Arc::new(config),
            users: Arc::new(UserStore::seed()),
        }
    }
}
