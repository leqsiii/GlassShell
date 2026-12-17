pub mod calc;
pub mod overlay;

pub use calc::eval_math_expression;
pub use overlay::{
    close_spotlight_if_open, destroy_spotlight, is_spotlight_open, set_spotlight_memory_budget,
    show_spotlight, show_spotlight_themed, SpotlightOutcome,
};
