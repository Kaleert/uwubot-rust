mod session_manager;
/// Черты хранения сеансов и типы сеансов с сохранением.
pub mod spi;
/// Хранилище сессий в памяти и дополнительные постоянные хранилища.
pub mod store;
pub use session_manager::{Session, SessionKey, SessionManager, SessionScope};
pub use spi::{SessionSnapshot, SessionStore, StoredSession};
pub use store::{InMemorySessionStore, MemorySessions};
/// Пошаговое состояние разговора.
pub mod wizard;
pub use wizard::{Wizard, WizardState};
