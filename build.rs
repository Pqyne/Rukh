fn main() {
    #[cfg(target_os = "windows")]
    {
        let icon_path = std::path::Path::new("assets/rukh.ico");
        if icon_path.exists() {
            println!("cargo:rerun-if-changed=assets/rukh.ico");
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/rukh.ico");
            let _ = res.compile();
        }
    }
}
