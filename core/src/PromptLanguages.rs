//! Compare language selections by tag casing while keeping all other fields exact.
use serde_json::Value;

pub fn folded(kind: &str, body: &Value) -> (Value, bool) {
    let mut copy = body.clone();
    let mut present = false;
    fn slot(value: Option<&mut Value>, present: &mut bool) {
        if let Some(v) = value.and_then(|v| v.get_mut("language")) {
            *present = true;
            if let Some(tag) = v.as_str() {
                *v = tag.to_ascii_lowercase().into();
            }
        }
    }
    fn recipe(body: &mut Value, present: &mut bool) {
        if let Some(slots) = body.get_mut("prompts").and_then(Value::as_object_mut) {
            for v in slots.values_mut() {
                slot(v.get_mut("reference"), present);
            }
        }
    }
    match kind {
        "prompts" => {
            if let Some(v) = copy.get_mut("variants").and_then(Value::as_object_mut) {
                present = true;
                let lower: serde_json::Map<_, _> = v
                    .iter()
                    .map(|(k, b)| (k.to_ascii_lowercase(), b.clone()))
                    .collect();
                if lower.len() == v.len() {
                    *v = lower;
                }
            }
        }
        "recipes" => recipe(&mut copy, &mut present),
        "agents" => {
            for field in ["/prompt/reference", "/sourceMemoryPrompt/reference"] {
                slot(copy.pointer_mut(field), &mut present);
            }
        }
        "bindings" => slot(
            copy.pointer_mut("/recipe/candidateSelection/prompt"),
            &mut present,
        ),
        "recipeFamilies" => {
            if let Some(root) = copy.get_mut("root") {
                recipe(root, &mut present);
            }
            if let Some(branches) = copy.get_mut("branches").and_then(Value::as_object_mut) {
                for branch in branches.values_mut() {
                    recipe(branch, &mut present);
                }
            }
        }
        _ => {}
    }
    (copy, present)
}
