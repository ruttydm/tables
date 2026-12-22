use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        #[cfg(unix)]
        if args.first().is_some_and(|a| a == "mcp") {
            tables::serve_mcp();
            return ExitCode::SUCCESS;
        }
        if let Some(status) = tables::command(&args) {
            return status.into();
        }
    }
    tables::start();
    ExitCode::SUCCESS
}
