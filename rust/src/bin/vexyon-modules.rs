fn main() {
    let mut args = vexyon_tools::util::args();
    args.drain(..args.len().min(1));
    std::process::exit(vexyon_tools::modules::main(args));
}
