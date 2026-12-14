//! The skate code mod's own logic, kept apart from the engine API so it can be
//! tested natively: the board's motion ([`ride`]), trick input from the stick
//! ([`gesture`]), the tricks themselves ([`trick`]) and the rider's body on the board
//! ([`pose`]).
//!
//! Everything here is NVForever's own design and tuning [design]. No other skate
//! mod's code, data or constants are used (the skate plan on NVForever #7302).

pub mod body;
pub mod gesture;
pub mod grind;
pub mod loose;
pub mod pose;
pub mod quat;
pub mod ride;
pub mod rider;
pub mod trick;
pub mod vec;
