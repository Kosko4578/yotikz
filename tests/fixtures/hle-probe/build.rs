fn main() {
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:yotikz-probe-delayed.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
