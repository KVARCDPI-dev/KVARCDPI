//! Устаревший модуль. Логика нарезки ClientHello переехала в [`crate::flow`],
//! настройки стратегии — в [`crate::config`]. Модуль оставлен только для
//! совместимости со старыми ссылками в коде и не подключён в `lib.rs`.

pub use crate::config::Strategy;
pub use crate::flow::{split_ranges, HelloAccum};
