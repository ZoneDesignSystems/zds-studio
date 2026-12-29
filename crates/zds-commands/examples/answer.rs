//! Answers commands from standard input, one on each line as a name, a tab and
//! JSON. The test of the web version (app/tests/web.ts) compares the answers.

use std::io::{BufRead, Write, stdin, stdout};

fn main() {
    let demos = std::env::args().nth(1).expect("the folder with the demos");
    let app = zds_commands::App::new(demos.into());
    for line in stdin().lock().lines() {
        let line = line.expect("text");
        let (name, arguments) = line.split_once('\t').expect("a tab");
        let begun = std::time::Instant::now();
        let answer = zds_commands::call(&app, name, serde_json::from_str(arguments).expect("JSON"));
        let answer = answer.unwrap_or_else(|problem| format!("!{problem}"));
        eprintln!("desktop {name} {} ms", begun.elapsed().as_millis());
        writeln!(stdout(), "{answer}").expect("output");
    }
}
