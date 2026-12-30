use std::process::Command;

fn main() {
    // Use the desktop artwork even in the standalone, diskless greeter.
    let source = "../packages/a5os-desktop/icons/cursors.py";
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed=build-cursors.py");
    let status = Command::new("/usr/bin/python3")
        .args(["-I", "build-cursors.py", source])
        .status()
        .expect("run the A5OS pointer renderer");
    assert!(status.success(), "failed to render sign-in pointers");
}
