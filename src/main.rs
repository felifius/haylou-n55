// haylou-n55.exe: abre a janela, sem console. Para a linha de comando use n55.exe.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() && args[0] != "gui" {
        std::process::exit(haylou_n55::cli::run(args));
    }
    if let Err(e) = haylou_n55::gui::run() {
        eprintln!("Erro ao abrir a janela: {e}");
    }
}
