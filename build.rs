fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon.ico");
        resource.set("FileDescription", "Just File Explorer");
        resource.set("ProductName", "Just File Explorer");
        resource.set("InternalName", "just-file-explorer");
        resource.set("OriginalFilename", "just-file-explorer.exe");
        resource.set("FileVersion", "0.0.1");
        resource.set("ProductVersion", "0.0.1");
        resource.set("CompanyName", "DanShiriNi");
        resource.set("LegalCopyright", "Copyright (C) 2026 DanShiriNi");

        resource
            .compile()
            .expect("failed to embed Windows executable resources");
    }
}
