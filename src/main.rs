use philinux::contract as c;
use std::io::{self, Read};
fn main() {
    if let Err(err) = invoke() {
        eprintln!("{err}");
        std::process::exit(2);
    }
}
fn invoke() -> Result<(), Box<dyn std::error::Error>> {
    let v: Vec<_> = std::env::args().skip(1).collect();
    match v.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["doctor"] | ["doctor", "--json"] => println!("{}", c::doctor()),
        ["plan"] | ["exec"] => {
            let mut bytes = Vec::new();
            io::stdin().take(65_537).read_to_end(&mut bytes)?;
            let request = c::handle(&bytes)?;
            let plan = c::plan(&request, "none")?;
            if v[0] == "plan" {
                println!("{}", serde_json::to_string(&plan)?);
            } else {
                println!("{}", serde_json::to_string(&c::refusal(&plan)?)?);
            }
        }
        _ => return Err("usage: philinux doctor [--json] | plan | exec (JSON on stdin)".into()),
    }
    Ok(())
}
