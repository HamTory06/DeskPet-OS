//! Export the installed OS tool schema and localized inventory, without any user profile.
use serde_json::{json, Map, Value};

fn main() {
    let mut languages = Map::new();
    for tag in deskpet_system::LANGUAGES {
        languages.insert(
            tag.to_owned(),
            json!({"catalog":deskpet_system::catalog(tag),"tools":deskpet_system::tools(tag)}),
        );
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&Value::Object(languages)).unwrap()
    );
}
