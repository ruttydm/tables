//! The spreadsheet itself: values, formulas, and edits. Nothing here knows about the UI.

pub mod date;
pub mod delimited;
pub mod eval;
pub mod filter;
pub mod functions;
pub mod fx;
pub mod locale;
pub mod look;
pub mod money;
pub mod parse;
pub mod refs;
pub mod schema;
pub mod sheet;
pub mod tailwind;
pub mod value;

#[cfg(test)]
mod tests;

pub use eval::World;
pub use look::Look;
pub use money::Cur;
pub use refs::{Pos, Rect, Splice, col_name};
pub use sheet::{Calc, Cell, HAlign, On, Sheet, Style, Tint};
pub use value::{Format, Value};
