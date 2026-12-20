#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Point {
    label: String,
    value: String,
    unit: String,
    uncertainty: String,
}
impl Point {
    pub fn valid(&self) -> bool {
        !self.label.trim().is_empty()
            && !self.value.trim().is_empty()
            && matches!(
                self.uncertainty.as_str(),
                "printed" | "estimated" | "unclear"
            )
    }
}
