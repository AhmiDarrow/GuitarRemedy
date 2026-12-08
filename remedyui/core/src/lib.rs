//! GuitarRemedy's own logic, kept apart from the interface so it builds and tests quickly on
//! every platform: ported from the shipped TypeScript (`src/lib`, `src/data`, `src/store`)
//! and checked against it by the parity tests in `core/tests`, whose fixtures are made by
//! running the shipped code itself (`remedyui/tools/gen-*.ts`).

pub mod app_store;
pub mod audio_to_midi;
pub mod basic_pitch;
pub mod breakdown;
pub mod data;
pub mod guitarpro;
pub mod js;
pub mod lesson_store;
pub mod listen;
pub mod metronome;
pub mod midi;
mod msg;
pub mod musicxml;
mod persist;
pub mod practice_plan;
pub mod practice_store;
pub mod score;
pub mod stop;
pub mod synth_plan;
pub mod tab_edit;
pub mod tab_phrase;
pub mod tab_score;
pub mod theory;
pub mod tuner;
pub mod user_tabs;
pub mod user_tabs_store;
pub mod wiki_markdown;

pub use msg::Msg;
