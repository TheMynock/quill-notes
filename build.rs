fn main() {
    println!("cargo:rerun-if-changed=assets/quill-notes.ico");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/quill-notes.ico");
        res.set("FileDescription", "Quill Notes");
        res.set("ProductName", "Quill Notes");
        res.set("OriginalFilename", "QuillNotes.exe");
        if let Err(err) = res.compile() {
            panic!("Could not embed the Windows icon: {err}");
        }
    }
}
