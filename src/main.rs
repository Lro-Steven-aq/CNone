use clap::Parser;
use cnone::ui::Args;

fn main() {
    let args = Args::parse();
    if let Err(error) = args.compile() {
        eprintln!("cnone: {error}");
        std::process::exit(1);
    }
}
