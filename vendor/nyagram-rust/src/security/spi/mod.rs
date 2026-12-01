use crate::{BoxFuture, Context, Result};
use std::sync::Arc;

/// Тип функции для определения уровня доступа пользователя по контексту.
pub(crate) type LevelFn = Arc<dyn Fn(Context) -> BoxFuture<Result<i32>> + Send + Sync>;
