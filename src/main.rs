fn main() {
    if let Err(err) = termitype::start() {
        eprintln!("Something went wrong starting termitype: {err}");
        std::process::exit(1)
    }
}
