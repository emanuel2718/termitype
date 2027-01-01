fn main() {
    if let Err(err) = termitype::start() {
        eprintln!("termitype: {err}");
        std::process::exit(1)
    }
}
