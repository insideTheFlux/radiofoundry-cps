// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Gives the program its version as people read it. On a Windows build host, also puts the icon and the program's name into the
//! .exe. A failure there is only a warning: the program works without them.

fn main() {
    // a monthly update has a letter: 0.8.1a, which Cargo only takes as 0.8.1-a
    let version = std::env::var("CARGO_PKG_VERSION").unwrap().replace('-', "");
    println!("cargo:rustc-env=RFCPS_VERSION={version}");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/rfcps.ico");
        res.set("ProductName", "RadioFoundry CPS");
        res.set("FileDescription", "RadioFoundry CPS");
        res.set("ProductVersion", &version);
        res.set("FileVersion", &version);
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
