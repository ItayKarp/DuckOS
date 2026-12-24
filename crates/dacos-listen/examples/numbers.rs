//! What DACOS hears in songs, to compare with the original network:
//! `cargo run --release -p dacos-listen --example numbers <model> < songs`,
//! with a path on each line. A line comes out for each: the numbers.
use std::path::Path;

fn main() {
    let model = std::env::args().nth(1).expect("the file of weights");
    let mut listener = dacos_listen::Listener::open(Path::new(&model)).unwrap();
    for song in std::io::stdin().lines() {
        match listener.listen(Path::new(&song.unwrap()), 0.0, &|| false) {
            dacos_listen::Heard::Sound(n) => {
                let line: Vec<String> = n.iter().map(i16::to_string).collect();
                println!("{}", line.join(" "));
            }
            other => println!("! {other:?}"),
        }
    }
}
