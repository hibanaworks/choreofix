use choreofix::{imp, shell};
#[path = "../tasks/flexible_manufacturing/mod.rs"]
mod flexible_manufacturing;

#[hibana_runtime::main]
async fn main() -> shell::ShellResult<()> {
    let path = std::env::args().nth(1).ok_or_else(|| {
        shell::ShellError::message("usage: flexible-manufacturing-wasi GUEST.wasm | --projection")
    })?;
    flexible_manufacturing::run(&path).await
}
