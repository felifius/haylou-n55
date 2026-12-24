// haylou-n55.exe: fica na bandeja, mostra o popup ao conectar e o painel no atalho.
// Para a linha de comando use n55.exe.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let background = args.iter().any(|a| a == "--background");
    let cli: Vec<String> = args
        .iter()
        .filter(|a| *a != "--background" && !a.starts_with("haylou-n55:"))
        .cloned()
        .collect();
    if !cli.is_empty() {
        std::process::exit(haylou_n55::cli::run(cli));
    }
    if haylou_n55::sys::already_running() {
        if !background {
            let _ = haylou_n55::bridge::send("abrir"); // clicou no atalho com o app já na bandeja
        }
        return;
    }
    haylou_n55::sys::first_run_autostart();
    haylou_n55::sys::register_url_protocol();
    if let Err(e) = haylou_n55::app::run(background) {
        eprintln!("Erro ao abrir: {e}");
    }
}
