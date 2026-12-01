use super::WebhookConfig;
use crate::{api::Update, *};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::StatusCode,
    routing::post,
    Router,
};
use futures_util::FutureExt;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex},
    time::Instant,
};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

#[derive(Default)]
/// Учитывает принятые и недавно обработанные обновления для устранения повторов.
struct Deliveries {
    /// Идентификаторы обновлений, обработка которых ещё выполняется.
    active: HashSet<i64>,
    /// Время успешной обработки каждого сохранённого обновления.
    completed: HashMap<i64, Instant>,
    /// Очередь завершённых обновлений в порядке обработки для удаления старейших.
    order: VecDeque<(i64, Instant)>,
}
impl Deliveries {
    /// Удаляет записи с истёкшим сроком жизни и сокращает кэш до заданной ёмкости.
    ///
    /// # Параметры
    ///
    /// - `config` — настройки пути, секрета и ограничений webhook.
    fn prune(&mut self, config: &WebhookConfig) {
        let now = Instant::now();
        while self.order.front().is_some_and(|(_, time)| {
            now.duration_since(*time) >= config.cache_ttl
                || self.completed.len() > config.cache_capacity
        }) {
            if let Some((id, _)) = self.order.pop_front() {
                self.completed.remove(&id);
            }
        }
    }
}
/// Хранит конфигурацию и общее состояние обработчиков webhook.
struct WebhookState {
    /// Диспетчер, которому передаются принятые обновления.
    dispatcher: Dispatcher,
    /// Путь, секрет и ограничения входящих HTTP-запросов.
    config: WebhookConfig,
    /// Семафор, ограничивающий число обновлений, обрабатываемых одновременно.
    slots: Arc<Semaphore>,
    /// Синхронизированный учёт активных и завершённых обновлений.
    deliveries: Mutex<Deliveries>,
}
/// Учитывает обработку одного обновления до выхода из HTTP-обработчика.
struct Delivery {
    /// Общее состояние webhook для учёта доставки при освобождении объекта.
    state: Arc<WebhookState>,
    /// Идентификатор обновления Telegram.
    id: i64,
    /// Указывает, завершилась ли обработка и следует ли запомнить идентификатор.
    complete: bool,
}
impl Drop for Delivery {
    fn drop(&mut self) {
        let mut deliveries = self
            .state
            .deliveries
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        deliveries.active.remove(&self.id);
        if self.complete {
            let now = Instant::now();
            deliveries.completed.insert(self.id, now);
            deliveries.order.push_back((self.id, now));
            deliveries.prune(&self.state.config);
        }
    }
}
/// Проверяет конфигурацию и создаёт маршрут axum для POST-запросов Telegram.
///
/// # Параметры
///
/// - `dispatcher` — диспетчер для обработки обновлений Telegram.
/// - `config` — настройки пути, секрета и ограничений webhook.
/// - `concurrency` — максимальное число одновременно выполняемых операций.
///
/// # Возвращаемое значение
///
/// Маршрутизатор axum с обработчиком POST-запросов Telegram.
pub(super) fn router(
    dispatcher: Dispatcher,
    config: WebhookConfig,
    concurrency: usize,
) -> Result<Router> {
    config.validate()?;
    let path = config.path.clone();
    let state = Arc::new(WebhookState {
        dispatcher,
        config,
        slots: Arc::new(Semaphore::new(concurrency)),
        deliveries: Mutex::default(),
    });
    Ok(Router::new().route(&path, post(receive)).with_state(state))
}
/// Проверяет HTTP-запрос, устраняет повторы и передаёт обновление диспетчеру.
///
/// # Параметры
///
/// - `state` — общее состояние webhook, переданное маршрутизатором.
/// - `request` — входящий HTTP POST-запрос Telegram.
///
/// # Возвращаемое значение
///
/// HTTP-статус обработки обновления. Повтор уже обработанного обновления возвращает `200 OK`.
async fn receive(state: State<Arc<WebhookState>>, request: Request) -> StatusCode {
    let State(state) = state;
    let mut secrets = request
        .headers()
        .get_all("x-telegram-bot-api-secret-token")
        .iter();
    let Some(secret) = secrets.next() else {
        return StatusCode::UNAUTHORIZED;
    };
    if secrets.next().is_some()
        || !bool::from(state.config.secret.as_bytes().ct_eq(secret.as_bytes()))
    {
        return StatusCode::UNAUTHORIZED;
    }
    let Ok(_permit) = state.slots.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let body = match to_bytes(request.into_body(), state.config.max_body_bytes).await {
        Ok(body) => body,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE,
    };
    let update: Update = match serde_json::from_slice(&body) {
        Ok(update) => update,
        Err(_) => return StatusCode::BAD_REQUEST,
    };
    {
        let mut deliveries = state.deliveries.lock().unwrap_or_else(|e| e.into_inner());
        deliveries.prune(&state.config);
        if deliveries.completed.contains_key(&update.update_id) {
            return StatusCode::OK;
        }
        if !deliveries.active.insert(update.update_id) {
            return StatusCode::SERVICE_UNAVAILABLE;
        }
    }
    // Drop removes in-flight entries even if the request is cancelled or the handler panics.
    let mut delivery = Delivery {
        state: state.clone(),
        id: update.update_id,
        complete: false,
    };
    let result = AssertUnwindSafe(state.dispatcher.dispatch_with_feedback(update))
        .catch_unwind()
        .await;
    match result {
        Ok(Ok(_)) => {
            delivery.complete = true;
            StatusCode::OK
        }
        Ok(Err(
            Error::Argument(_)
            | Error::PermissionDenied(_)
            | Error::LevelDenied
            | Error::RateLimited,
        )) => {
            delivery.complete = true;
            StatusCode::OK
        }
        Ok(Err(error)) => {
            tracing::error!(%error, "webhook handler failed");
            StatusCode::INTERNAL_SERVER_ERROR
        }
        Err(_) => {
            tracing::error!("webhook handler panicked");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}
