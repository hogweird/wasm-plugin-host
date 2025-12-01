mod manifest;

use manifest::Manifest;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: plughost <plugin.toml> <in> <out>");
        std::process::exit(2);
    }
    let src = std::fs::read_to_string(&args[1]).expect("read manifest");
    let m = Manifest::parse(&src).expect("bad manifest");
    println!("{m:#?}");
}
