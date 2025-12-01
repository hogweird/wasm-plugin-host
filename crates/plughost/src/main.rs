fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: plughost <plugin.toml> <in> <out>");
        std::process::exit(2);
    }
    println!("would run {} on {} -> {}", args[1], args[2], args[3]);
}
