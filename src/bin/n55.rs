// n55.exe: linha de comando (console normal). Ex.: n55 status, n55 anc adaptativo
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(haylou_n55::cli::run(args));
}
