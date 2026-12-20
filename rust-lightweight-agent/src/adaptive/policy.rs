//! Visibility and guidance only. Never grant additional permissions.
use super::{Plan, ToolRegistry, response};

pub(super) fn avoid_calculator(matches: &impl Fn(&str) -> bool) -> bool {
    [
        "without tools",
        "without calculator",
        "without a calculator",
        "no tools",
        "do not use any tools",
        "không dùng tool",
        "không sử dụng tool",
        "do not use tools",
        "do not use the calculator",
        "do not use calculator",
        "do not use a calculator",
        "no calculator",
        "không dùng công cụ",
        "không sử dụng công cụ",
        "không dùng máy tính",
        "không sử dụng máy tính",
        "không dùng calculator",
        "không sử dụng calculator",
    ]
    .iter()
    .any(|s| matches(s))
}

impl Plan {
    pub(super) fn configure_tools(
        &mut self,
        input: &str,
        registry: &ToolRegistry,
        avoid_calculator: bool,
        matches: &impl Fn(&str) -> bool,
    ) {
        let family = self.family.as_str();
        let arithmetic = matches!(family, "professional" | "code" | "office")
            && self.analysis.capabilities.iter().any(|n| n == "calculator")
            && registry.has_tool("calculator")
            && !self.defer.iter().any(|n| n == "calculator")
            && !avoid_calculator;
        if arithmetic && family == "professional" {
            self.guidance.push_str(r#" When the request needs arithmetic, after reading the source you MUST use the calculator tool for each operation BEFORE giving a final answer. Use one tool call at a time. Pass op, a and b. Example for subtraction: {"op": "subtract", "a": "5", "b": "7"}. Carry the signed result into the next operation."#);
        } else {
            self.arithmetic_hint = arithmetic;
        }
        // An inline calculation needs no workspace exploration. Keep custom workflows,
        // explicit file requests and required tools on the normal discovery path.
        self.inline_number = self.contract == response::Contract::Integer
            && (self.inline_evidence
                || (family == "code" && matches("def") && matches("return") && matches("compute")))
            && self.artifacts.is_empty()
            && self.required.is_empty()
            && registry.selected_names().iter().any(|n| n == "calculator")
            && !self.defer.iter().any(|n| n == "calculator")
            && !avoid_calculator
            && !["file", "read", "write", "open", "đọc", "tệp", "mở"]
                .iter()
                .any(|s| matches(s));
        if self.inline_number {
            if family == "code" {
                self.verified_integer = response::inline_integer_call(input);
            }
            self.defer = registry
                .selected_names()
                .into_iter()
                .filter(|n| n != "calculator" && n != "tool_search")
                .collect();
        }
    }
}
