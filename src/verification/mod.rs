pub mod aeneas;
pub mod optimizer;
pub mod translation;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lean {
    Generator,
    Direct,
    Aeneas,
}
pub mod automatic;
pub mod contracts;
mod equivalence;
pub mod invariants;
pub mod kani;
pub mod lean;
pub mod schedules;
