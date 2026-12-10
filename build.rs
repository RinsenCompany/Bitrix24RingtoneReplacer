fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        if std::path::Path::new("icon.ico").exists() {
            res.set_icon("icon.ico");
        }
        res.set("ProductName", "Bitrix24 Ringtone Replacer");
        res.set(
            "FileDescription",
            "Bitrix24 Desktop custom call ringtone replacer",
        );
        res.set("CompanyName", "RinsenCompany (Open Source)");
        res.set(
            "LegalCopyright",
            "Copyright (c) 2026 RinsenCompany (MIT License)",
        );
        res.set("OriginalFilename", "Bitrix24RingtoneReplacer.exe");
        res.set("InternalName", "Bitrix24RingtoneReplacer");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Failed to compile Windows resources: {err}");
        }
    }
}
