// O xatlas (terceiros/xatlas, MIT, commit f700c779 de github.com/jpcy/xatlas) e a ponte em C para ele.
fn main() {
    println!("cargo:rerun-if-changed=terceiros/xatlas");
    println!("cargo:rerun-if-changed=src/ponte.cpp");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("terceiros/xatlas")
        .files(["terceiros/xatlas/xatlas.cpp", "src/ponte.cpp"])
        .define("NDEBUG", None)
        .opt_level(3)
        .warnings(false)
        .compile("xatlas");
}
