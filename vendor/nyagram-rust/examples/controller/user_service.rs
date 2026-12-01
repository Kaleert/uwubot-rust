use std::sync::atomic::{AtomicU64, Ordering};

pub struct UserService {
    visits: AtomicU64,
    admin_id: Option<i64>,
}
impl UserService {
    pub fn new(admin_id: Option<i64>) -> Self {
        Self {
            visits: AtomicU64::new(0),
            admin_id,
        }
    }
    pub fn record_visit(&self) -> u64 {
        self.visits.fetch_add(1, Ordering::Relaxed) + 1
    }
    pub fn has_permission(&self, user_id: i64, permission: &str) -> bool {
        permission == "demo.admin" && self.admin_id == Some(user_id)
    }
    pub fn level(&self, user_id: i64) -> i32 {
        if self.admin_id == Some(user_id) {
            10
        } else {
            0
        }
    }
}
