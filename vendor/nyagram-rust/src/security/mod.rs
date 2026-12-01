/// Интеграция поставщиков на уровне внутреннего доступа.
pub mod spi;
use crate::{meta::PermissionFn, Context, Error, Result};
use spi::LevelFn;

/// Инклюзивные уровни доступа, разрешенные для обработчика.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelRequirement {
    /// Самый низкий разрешенный уровень доступа.
    pub min: i32,
    /// Самый высокий разрешенный уровень доступа.
    pub max: i32,
}

#[derive(Clone, Default)]
/// Объединяет правила проверки прав и определения уровня доступа.
pub(crate) struct AccessPolicy {
    /// Проверяет необходимость и наличие разрешения для обработчика.
    pub permission: Option<PermissionFn>,
    /// Определяет уровень доступа из контекста пользователя.
    pub level: Option<LevelFn>,
}
impl AccessPolicy {
    /// Проверяет доступ к обработчику с учётом настроенной политики.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    /// - `permissions` — имена требуемых разрешений.
    /// - `level` — необязательный диапазон допустимых уровней доступа.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если доступны все требуемые разрешения и соблюдён диапазон уровней.
    pub async fn check(
        &self,
        ctx: &Context,
        permissions: &[String],
        level: Option<LevelRequirement>,
    ) -> Result<()> {
        for permission in permissions {
            let checker = self
                .permission
                .as_ref()
                .ok_or_else(|| Error::PermissionDenied(permission.clone()))?;
            if !checker(ctx.clone(), permission.clone()).await? {
                return Err(Error::PermissionDenied(permission.clone()));
            }
        }
        if let Some(required) = level {
            let provider = self.level.as_ref().ok_or(Error::LevelDenied)?;
            let actual = provider(ctx.clone()).await?;
            if actual < required.min || actual > required.max {
                return Err(Error::LevelDenied);
            }
        }
        Ok(())
    }
}

/// Сущность, разделяющая ведро с токенами команд. Ограничения пользователей применяются в чатах.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RateLimitScope {
    #[default]
    /// Одно ведро на пользователя через чаты.
    User,
    /// Одно ведро, которым делятся все пользователи в чате.
    Chat,
    /// Одно ведро на пользователя и пару чатов.
    UserInChat,
    /// Одно ведро делится между пользователями и чатами.
    Global,
}

/// Политика обратной связи после отказа разрешения или проверки уровня доступа.
#[derive(Debug, Clone, Copy, Default)]
pub enum AccessDeniedAction {
    /// Подавляет отзывы пользователей и предупреждающие журналы.
    Silent,
    #[default]
    /// Отправляет пользователю уведомление об отказе.
    Notify,
    /// Логирует предупреждение без отправки обратной связи пользователя.
    LogWarning,
    /// Зарегистрируйте предупреждение и отправьте уведомление об отказе. Фактический запрет требует
    /// обработки обратной связи на заказ.
    Ban,
}
