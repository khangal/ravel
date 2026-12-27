use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let code = ravel::run(
        std::env::args_os(),
        ravel::Env::from_process,
        &mut io::stdin().lock(),
        // Unlocked, so the hook's watchdog can still report a timeout.
        &mut io::stdout(),
        &mut io::stderr(),
    );
    ExitCode::from(code)
}
