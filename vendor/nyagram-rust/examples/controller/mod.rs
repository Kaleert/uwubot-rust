#[cfg(feature = "fsm")]
mod registration;
mod user_controller;
mod user_id;
mod user_service;
use nyagram::prelude::*;
use std::sync::Arc;

pub fn application(bot: Bot, admin_id: Option<i64>) -> Nyagram {
    let service = Arc::new(user_service::UserService::new(admin_id));
    let permissions = service.clone();
    let levels = service.clone();
    Nyagram::new(bot)
        .controller(user_controller::UserController { users: service })
        .permission_checker(move |ctx, permission| {
            let service = permissions.clone();
            async move { Ok(service.has_permission(ctx.user_id()?, &permission)) }
        })
        .level_provider(move |ctx| {
            let service = levels.clone();
            async move { Ok(service.level(ctx.user_id()?)) }
        })
}
