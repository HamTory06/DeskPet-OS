//! One reproducible CPU-only run. Invoke alternately with the Qt reference.
fn main() -> Result<(), String> {
    println!("{}", deskpet_panel::benchmark_idle_face()?);
    Ok(())
}
