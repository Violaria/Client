//! Compare language selections by tag casing while keeping all other fields exact.
use serde_json::Value;

pub fn Folded(Kind: &str, Body: &Value) -> (Value, bool) {
    let mut Copy = Body.clone();
    let mut Present = false;
    fn Slot(Value: Option<&mut Value>, Present: &mut bool) {
        if let Some(V) = Value.and_then(|V| V.get_mut("Language")) {
            *Present = true;
            if let Some(Tag) = V.as_str() {
                *V = Tag.to_ascii_lowercase().into();
            }
        }
    }
    fn Recipe(Body: &mut Value, Present: &mut bool) {
        if let Some(Slots) = Body.get_mut("Prompts").and_then(Value::as_object_mut) {
            for V in Slots.values_mut() {
                Slot(V.get_mut("Reference"), Present);
            }
        }
    }
    match Kind {
        "Prompts" => {
            if let Some(V) = Copy.get_mut("Variants").and_then(Value::as_object_mut) {
                Present = true;
                let Lower: serde_json::Map<_, _> = V
                    .iter()
                    .map(|(K, B)| (K.to_ascii_lowercase(), B.clone()))
                    .collect();
                if Lower.len() == V.len() {
                    *V = Lower;
                }
            }
        }
        "Recipes" => Recipe(&mut Copy, &mut Present),
        "Agents" => {
            for Field in ["/Prompt/Reference", "/SourceMemoryPrompt/Reference"] {
                Slot(Copy.pointer_mut(Field), &mut Present);
            }
        }
        "Bindings" => Slot(
            Copy.pointer_mut("/Recipe/CandidateSelection/Prompt"),
            &mut Present,
        ),
        "RecipeFamilies" => {
            if let Some(Root) = Copy.get_mut("Root") {
                Recipe(Root, &mut Present);
            }
            if let Some(Branches) = Copy.get_mut("Branches").and_then(Value::as_object_mut) {
                for Branch in Branches.values_mut() {
                    Recipe(Branch, &mut Present);
                }
            }
        }
        _ => {}
    }
    (Copy, Present)
}
