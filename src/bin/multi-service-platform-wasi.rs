use choreofix::{imp, shell};

#[path = "../tasks/multi_service_platform/mod.rs"]
mod platform;

#[hibana_runtime::main]
async fn main() -> shell::ShellResult<()> {
    let path = std::env::args().nth(1).ok_or_else(|| {
        shell::ShellError::message("usage: multi-service-platform-wasi GUEST.wasm")
    })?;
    let programs = platform::Programs::new();
    if path == "--projection" {
        println!("{}", programs.observation());
        return Ok(());
    }
    platform::run_stdio(&programs, &std::fs::read(path)?).await
}
