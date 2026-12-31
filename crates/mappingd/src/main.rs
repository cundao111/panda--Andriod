#[cfg(any(target_os = "linux", target_os = "android"))]
fn main() -> std::io::Result<()> {
    let uid = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| std::io::Error::other("expected application uid"))?;
    mappingd::run_native(uid)
}
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn main() {
    eprintln!(
        "Real input devices require Linux or Android. Use cargo test --workspace for host replay."
    )
}
