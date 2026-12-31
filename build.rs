//! Puts the icon and version details into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Employee Scheduler")
            .set("FileDescription", "Employee Scheduler")
            .compile()
            .expect("the Windows SDK resource compiler is installed");
    }
}
