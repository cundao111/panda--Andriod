#[cfg(any(target_os = "linux", target_os = "android"))]
mod service;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub use service::run_native;
#[cfg(target_os = "android")]
mod android;
#[cfg(any(test, target_os = "android", target_os = "linux"))]
mod fps;
#[cfg(any(test, target_os = "android", target_os = "linux"))]
mod output;
