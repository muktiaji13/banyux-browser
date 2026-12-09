// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    println!("cargo:rustc-link-arg=-Wl,--as-needed");
}
