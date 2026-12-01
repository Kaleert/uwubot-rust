use crate::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
/// Упорное название сцены и активный шаг для разговора.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WizardState {
    /// Название активной сцены.
    pub scene: String,
    /// Число, идентифицирующее активный шаг.
    pub step: u32,
}
impl WizardState {
    /// Создает государство для сцены и шага.
    ///
    /// # Параметры
    ///
    /// - `scene` — идентификатор сцены диалога.
    /// - `step` — индекс шага в списке обработчиков, начиная с нуля.
    ///
    /// # Возвращаемое значение
    ///
    /// Состояние диалога с указанной сценой и индексом шага.
    pub fn new(scene: impl Into<String>, step: u32) -> Self {
        Self {
            scene: scene.into(),
            step,
        }
    }
}
/// Управляет порядком шага и жизненным циклом сеанса названной сцены.
#[derive(Clone)]
pub struct Wizard {
    /// Идентификатор сцены, к которой относятся шаги диалога.
    scene: Arc<str>,
    /// Обработчики шагов в порядке их выполнения.
    steps: Arc<[u32]>,
}
impl Wizard {
    /// Создает сцену с отдельными шагами, упорядоченными по номеру.
    ///
    /// # Параметры
    ///
    /// - `scene` — идентификатор сцены диалога.
    /// - `steps` — обработчики шагов в порядке прохождения диалога.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый диалог с зарегистрированными шагами.
    pub fn new(scene: impl Into<String>, mut steps: Vec<u32>) -> Result<Self> {
        let scene = scene.into();
        if scene.is_empty() || steps.is_empty() {
            return Err(Error::Registration(
                "wizard needs a scene name and steps".into(),
            ));
        }
        steps.sort_unstable();
        if steps.windows(2).any(|p| p[0] == p[1]) {
            return Err(Error::Registration("duplicate wizard step".into()));
        }
        Ok(Self {
            scene: scene.into(),
            steps: steps.into(),
        })
    }
    /// Перейдите к первому шагу и сохраните существующие данные сеанса.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после обновления состояния диалога и выполнения требуемого шага.
    pub async fn start(&self, ctx: &Context) -> Result<()> {
        self.go_to(ctx, self.steps[0]).await
    }
    /// Начните с первого шага со свежих данных, соответствующих стартовой сессии Java. `start` и
    /// `go_to` сохраняют существующие данные сеанса.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после обновления состояния диалога и выполнения требуемого шага.
    pub async fn restart(&self, ctx: &Context) -> Result<()> {
        ctx.session::<WizardState>()?
            .start(WizardState::new(self.scene.to_string(), self.steps[0]))
            .await
    }
    /// Перейдите к зарегистрированному шагу и сохраните существующие данные сеанса.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    /// - `step` — индекс шага в списке обработчиков, начиная с нуля.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после обновления состояния диалога и выполнения требуемого шага.
    pub async fn go_to(&self, ctx: &Context, step: u32) -> Result<()> {
        if !self.steps.contains(&step) {
            return Err(Error::Session("unknown wizard step".into()));
        }
        ctx.session::<WizardState>()?
            .set_state(WizardState::new(self.scene.to_string(), step))
            .await
    }
    /// Продвижение к следующему шагу или очистка сессии после последнего шага.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после обновления состояния диалога и выполнения требуемого шага.
    pub async fn next(&self, ctx: &Context) -> Result<()> {
        ctx.session::<WizardState>()?
            .transaction(|data| {
                let state: WizardState = serde_json::from_value(
                    data.state
                        .clone()
                        .ok_or(Error::MissingContext("wizard state"))?,
                )
                .map_err(|e| Error::Session(e.to_string()))?;
                if state.scene != self.scene.as_ref() {
                    return Err(Error::Session("another wizard is active".into()));
                }
                let index = self
                    .steps
                    .iter()
                    .position(|step| *step == state.step)
                    .ok_or_else(|| Error::Session("unknown wizard step".into()))?;
                if let Some(step) = self.steps.get(index + 1) {
                    data.state = Some(
                        serde_json::to_value(WizardState::new(self.scene.to_string(), *step))
                            .map_err(|e| Error::Session(e.to_string()))?,
                    );
                } else {
                    data.state = None;
                    data.data.clear();
                }
                Ok(())
            })
            .await
    }
    /// Очистка состояния и данных для текущей сессии.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после обновления состояния диалога и выполнения требуемого шага.
    pub async fn finish(&self, ctx: &Context) -> Result<()> {
        ctx.session::<WizardState>()?.clear().await
    }
}
