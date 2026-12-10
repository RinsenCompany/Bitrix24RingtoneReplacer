fn main() {
    #[cfg(windows)]
    {
        if std::path::Path::new("icon.ico").exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("icon.ico");
            if let Err(err) = res.compile() {
                println!("cargo:warning=Failed to compile Windows icon resource: {err}");
            }
        }
    }
}
