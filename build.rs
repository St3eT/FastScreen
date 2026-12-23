fn main() {
    println!("cargo:rerun-if-changed=assets");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon_with_id("assets/fastscreen.ico", "1")
        .set_icon_with_id("assets/recording.ico", "2")
        .set("ProductName", "FastScreen")
        .set("FileDescription", "FastScreen")
        .compile()
        .expect("the Windows resource compiler is available");
}
