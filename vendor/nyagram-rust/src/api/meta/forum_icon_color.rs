/// Предустановленные цвета иконок темы форума Telegram закодированы как целые числа RGB.
#[derive(Debug, Clone, Copy)]
#[repr(i64)]
pub enum ForumIconColor {
    /// Синий (`0x6FB9F0`).
    Blue = 0x6FB9F0,
    /// Желтый (`0xFFD67E`).
    Yellow = 0xFFD67E,
    /// Фиолетовый (`0xCB86DB`).
    Violet = 0xCB86DB,
    /// Зеленый (`0x8EEE98`).
    Green = 0x8EEE98,
    /// Роза (`0xFF93B2`).
    Rose = 0xFF93B2,
    /// Красный (`0xFB6F5F`).
    Red = 0xFB6F5F,
}
impl From<ForumIconColor> for i64 {
    fn from(color: ForumIconColor) -> Self {
        color as i64
    }
}
