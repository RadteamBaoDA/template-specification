#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Answer,
    Readonly,
    Isolated,
}
pub(crate) mod candidate;
pub(crate) mod parallel;
pub(crate) mod promotion;
pub(crate) mod ranking;
pub(crate) mod sandbox;
pub(crate) mod workspace;
