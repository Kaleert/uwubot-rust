mod callback_pattern_parser;
pub(crate) use callback_pattern_parser::{match_callback, patterns_overlap};
pub use callback_pattern_parser::{validate_pattern, CompiledCallbackPattern};
