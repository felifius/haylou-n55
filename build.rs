// Coloca a logo no haylou-n55.exe (ícone no Explorer e na barra de tarefas).
fn main() {
    println!("cargo:rerun-if-changed=assets/haylou-n55.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/haylou-n55.ico");
        res.set("FileDescription", "Haylou N55");
        res.set("ProductName", "Haylou N55");
        if let Err(e) = res.compile() {
            println!("cargo:warning=ícone não aplicado: {e}");
        }
    }
}
