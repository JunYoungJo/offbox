//! Puts the icon and the version information into `offbox.exe`.
//!
//! Only a Windows program file holds them, so for any other target this does nothing.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/offbox.ico");
    // The target, not the PC that builds: a build script is compiled for the PC that builds.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // The product name, the file description and the version come from the package. Windows
    // shows the file description as the name of the program, so it is the package name.
    let mut resource = winresource::WindowsResource::new();
    resource.set_language(0x0409).set_icon("assets/offbox.ico");
    // This needs a resource compiler: rc.exe of the Windows SDK, windres, or llvm-rc when the
    // build runs on another system. Without one the program is built without its icon, because a
    // missing icon is no reason to fail an install. The test in tests/resources_windows.rs fails
    // if the icon is missing.
    if let Err(error) = resource.compile_for("offbox") {
        println!(
            "cargo:warning=offbox.exe is built without its icon and version information. Compiling them needs a resource compiler (rc.exe of the Windows SDK, windres or llvm-rc), and that failed: {error}"
        );
    }
}
