use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let code = ravel::run(
        std::env::args_os(),
        ravel::Env::from_process,
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    );
    ExitCode::from(code)
}
