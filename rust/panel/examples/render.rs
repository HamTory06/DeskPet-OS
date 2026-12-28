//! Prints no user content. Uses only synthetic scenes.
fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let dest = std::path::PathBuf::from(args.next().ok_or("Provide a new output directory")?);
    std::fs::create_dir(&dest).map_err(|_| "Use a fresh, empty capture directory")?;
    let selected: Vec<String> = args.map(|s| s.to_string_lossy().into_owned()).collect();
    let scenes: Vec<&str> = if selected.is_empty() {
        vec![
            "welcome",
            "face",
            "dock",
            "wifi",
            "api",
            "settings",
            "privacy",
            "connections",
            "search",
            "system",
            "book",
            "editor",
            "calendar",
            "chat",
            "keyboard",
            "permissions",
            "alert",
            "housing",
            "touch",
            "listening",
            "speaking",
        ]
    } else {
        selected.iter().map(String::as_str).collect()
    };
    for scene in scenes {
        if !scene
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err("Invalid sample name".into());
        }
        let file = dest.join(format!("{scene}.png"));
        deskpet_panel::render_png(scene, &file, false)?;
        println!("{scene}");
    }
    Ok(())
}
