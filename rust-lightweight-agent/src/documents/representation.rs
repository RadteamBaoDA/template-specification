//! Immutable sample of a successful tool observation. Index is stable across review partitions.
#[derive(serde::Serialize)]
pub(crate) struct Sample<'a> {
    pub id: usize,
    pub origin: &'a str,
    pub excerpt: &'a str,
    pub truncated: bool,
}
impl<'a> Sample<'a> {
    pub fn new(id: usize, origin: &'a str, body: &'a str) -> Self {
        let excerpt = &body[..body.floor_char_boundary(1800)];
        Self {
            id,
            origin,
            excerpt,
            truncated: excerpt.len() != body.len(),
        }
    }
}
