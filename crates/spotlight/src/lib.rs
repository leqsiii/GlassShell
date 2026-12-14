pub mod calc;
pub mod overlay;

pub use calc::eval_math_expression;
pub use overlay::{
    destroy_spotlight, set_spotlight_memory_budget, show_spotlight, show_spotlight_themed,
    SpotlightOutcome,
};
